//! L1–L2 Data & Contracts extractor with cross-namespace visibility redaction, canonical
//! `enforced_by` resolution, and ghost `-Removed` schemas, columns, ports, and invariants.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::fmt::{
    render_attr_items, render_expr, render_inv_scope_summary, render_path, render_type_expr,
};
use crate::query::{is_visible_to, narrower_vis};
use crate::syntax::ast::{
    AtomicSpec, BaseType, ColAttr, CompMemberKind, Effect, InvScope, InvariantBody, Param,
    PortBodyItem, PortClause, PortDecl, SchemaDecl, SchemaMember, TableKeyKind, TopEntryKind,
    TypeExpr, Visibility,
};

use super::extract::{
    ScopeFilter, path_item_visible, render_attrs_for_viewer, sanitize_code_expr_for_viewer,
    sanitize_code_expr_for_viewer_ext,
};
use super::extract_topology::{find_attr_ref_fqn, find_attr_text, vis_label};
use super::model::{
    ColumnView, ContractsView, DiffStatus, InvariantContractView, PortContractView,
    SchemaContractView,
};

#[allow(clippy::too_many_lines)]
pub(super) fn extract_contracts(
    expanded: &Catalog,
    before_expanded: Option<&Catalog>,
    resolved: &ResolvedCatalog,
    before_resolved: Option<&ResolvedCatalog>,
    scope: &ScopeFilter,
    diff_map: &BTreeMap<String, DiffStatus>,
) -> ContractsView {
    let mut schemas = Vec::new();
    let mut ports = Vec::new();
    let mut invariants = Vec::new();

    // Index before-schemas by FQN so surviving modified schemas can ghost `-Removed` columns.
    let mut before_schemas: BTreeMap<String, (&str, &SchemaDecl)> = BTreeMap::new();
    if let Some(before_cat) = before_expanded {
        for (ns, cf) in &before_cat.files {
            for entry in &cf.file.entries {
                if let TopEntryKind::Schema(s) = &entry.kind {
                    before_schemas.insert(format!("{ns}::{}", s.name), (ns, s));
                }
            }
        }
    }

    let viewer_ns = scope.viewer_ns.as_deref();

    for (ns, cf) in &expanded.files {
        if !scope.includes_namespace(ns) {
            continue;
        }
        for entry in &cf.file.entries {
            let entry_vis = entry.vis.as_ref().unwrap_or(&Visibility::Internal);
            match &entry.kind {
                TopEntryKind::Schema(s) => {
                    let fqn = format!("{ns}::{}", s.name);
                    if !scope.includes_node(&fqn) {
                        continue;
                    }
                    let eff_viewer = scope.effective_viewer_for(ns, Some(&fqn));
                    let mut view = build_schema_contract_view(
                        ns,
                        s,
                        resolved,
                        eff_viewer,
                        scope,
                        diff_map,
                        DiffStatus::Unchanged,
                    );
                    // Append ghost `-Removed` columns from `before_expanded` for this schema.
                    if let Some((bns, bs)) = before_schemas.get(&fqn) {
                        let existing_cols: BTreeSet<String> =
                            view.columns.iter().map(|c| c.name.clone()).collect();
                        let b_res = before_resolved.unwrap_or(resolved);
                        for bm in &bs.members {
                            if let SchemaMember::Column(bcol) = bm
                                && !existing_cols.contains(&bcol.name)
                            {
                                let col_fqn = format!("{fqn}.{}", bcol.name);
                                if diff_map.get(&col_fqn) == Some(&DiffStatus::Removed) {
                                    view.columns.push(build_column_view(
                                        bns,
                                        bcol,
                                        b_res,
                                        eff_viewer,
                                        scope,
                                        DiffStatus::Removed,
                                    ));
                                }
                            }
                        }
                    }
                    schemas.push(view);
                }
                TopEntryKind::Component(c) => {
                    for mem in &c.members {
                        let CompMemberKind::Port(p) = &mem.kind else {
                            continue;
                        };
                        let fqn = format!("{ns}::{}.{}", c.name, p.name);
                        if !scope.includes_node(&fqn) {
                            continue;
                        }
                        let eff_viewer = scope.effective_viewer_for(ns, Some(&fqn));
                        let raw_vis = mem.vis.as_ref().unwrap_or(&Visibility::Internal);
                        let eff_vis = narrower_vis(entry_vis, raw_vis, ns);
                        if eff_viewer.is_some_and(|vns| !is_visible_to(&eff_vis, ns, vns)) {
                            continue;
                        }
                        let diff = diff_map.get(&fqn).copied().unwrap_or(DiffStatus::Unchanged);
                        ports.push(build_port_contract_view(
                            ns, &c.name, p, &eff_vis, resolved, eff_viewer, scope, diff,
                        ));
                    }
                }
                TopEntryKind::Invariant(inv) => {
                    let fqn = format!("{ns}::{}", inv.name);
                    if !scope.includes_node(&fqn) {
                        continue;
                    }
                    let eff_viewer = scope.effective_viewer_for(ns, Some(&fqn));
                    let enforced_by = resolve_enforced_by(ns, &inv.by, resolved, eff_viewer, scope);
                    let raw_body = match &inv.body {
                        InvariantBody::Expr(e) => render_expr(e),
                        InvariantBody::Pattern(pc) => {
                            format!("{}({})", render_path(&pc.path), render_attr_items(&pc.args))
                        }
                    };
                    let body = sanitize_invariant_body_for_render(
                        &raw_body, &inv.scope, ns, expanded, resolved, eff_viewer, scope,
                    );
                    let raw_scope = render_inv_scope_summary(&inv.scope);
                    let inv_scope =
                        sanitize_code_expr_for_viewer(&raw_scope, resolved, ns, eff_viewer, scope);
                    invariants.push(InvariantContractView {
                        fqn: fqn.clone(),
                        namespace: ns.clone(),
                        name: inv.name.clone(),
                        enforced_by,
                        scope: inv_scope,
                        body,
                        description: inv.description.clone(),
                        diff: diff_map.get(&fqn).copied().unwrap_or(DiffStatus::Unchanged),
                    });
                }
                _ => {}
            }
        }
    }

    // Add ghost `-Removed` schemas, ports, and invariants from `before_expanded`.
    if let Some(before_cat) = before_expanded {
        let b_res = before_resolved.unwrap_or(resolved);
        let existing_schemas: BTreeSet<String> = schemas.iter().map(|s| s.fqn.clone()).collect();
        let existing_ports: BTreeSet<String> = ports.iter().map(|p| p.fqn.clone()).collect();
        let existing_invs: BTreeSet<String> = invariants.iter().map(|i| i.fqn.clone()).collect();

        for (ns, cf) in &before_cat.files {
            for entry in &cf.file.entries {
                let entry_vis = entry.vis.as_ref().unwrap_or(&Visibility::Internal);
                match &entry.kind {
                    TopEntryKind::Schema(s) => {
                        let fqn = format!("{ns}::{}", s.name);
                        if !existing_schemas.contains(&fqn)
                            && diff_map.get(&fqn) == Some(&DiffStatus::Removed)
                        {
                            schemas.push(build_schema_contract_view(
                                ns,
                                s,
                                b_res,
                                viewer_ns,
                                scope,
                                diff_map,
                                DiffStatus::Removed,
                            ));
                        }
                    }
                    TopEntryKind::Component(c) => {
                        for mem in &c.members {
                            if let CompMemberKind::Port(p) = &mem.kind {
                                let fqn = format!("{ns}::{}.{}", c.name, p.name);
                                if !existing_ports.contains(&fqn)
                                    && diff_map.get(&fqn) == Some(&DiffStatus::Removed)
                                {
                                    let raw_vis = mem.vis.as_ref().unwrap_or(&Visibility::Internal);
                                    let eff_vis = narrower_vis(entry_vis, raw_vis, ns);
                                    ports.push(build_port_contract_view(
                                        ns,
                                        &c.name,
                                        p,
                                        &eff_vis,
                                        b_res,
                                        viewer_ns,
                                        scope,
                                        DiffStatus::Removed,
                                    ));
                                }
                            }
                        }
                    }
                    TopEntryKind::Invariant(inv) => {
                        let fqn = format!("{ns}::{}", inv.name);
                        if !existing_invs.contains(&fqn)
                            && diff_map.get(&fqn) == Some(&DiffStatus::Removed)
                        {
                            let raw_body = match &inv.body {
                                InvariantBody::Expr(e) => render_expr(e),
                                InvariantBody::Pattern(pc) => format!(
                                    "{}({})",
                                    render_path(&pc.path),
                                    render_attr_items(&pc.args)
                                ),
                            };
                            let eff_viewer = scope.effective_viewer_for(ns, Some(&fqn));
                            let body = sanitize_invariant_body_for_render(
                                &raw_body, &inv.scope, ns, before_cat, b_res, eff_viewer, scope,
                            );
                            let raw_scope = render_inv_scope_summary(&inv.scope);
                            let inv_scope = sanitize_code_expr_for_viewer(
                                &raw_scope, b_res, ns, eff_viewer, scope,
                            );
                            invariants.push(InvariantContractView {
                                fqn,
                                namespace: ns.clone(),
                                name: inv.name.clone(),
                                enforced_by: resolve_enforced_by(
                                    ns, &inv.by, b_res, eff_viewer, scope,
                                ),
                                scope: inv_scope,
                                body,
                                description: inv.description.clone(),
                                diff: DiffStatus::Removed,
                            });
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    schemas.sort_by(|a, b| a.fqn.cmp(&b.fqn));
    ports.sort_by(|a, b| a.fqn.cmp(&b.fqn));
    invariants.sort_by(|a, b| a.fqn.cmp(&b.fqn));

    ContractsView {
        schemas,
        ports,
        invariants,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_schema_contract_view(
    ns: &str,
    s: &SchemaDecl,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
    diff_map: &BTreeMap<String, DiffStatus>,
    override_diff: DiffStatus,
) -> SchemaContractView {
    let fqn = format!("{ns}::{}", s.name);
    let mut columns = Vec::new();
    let mut table_keys = Vec::new();
    for m in &s.members {
        match m {
            SchemaMember::TableKey {
                kind,
                columns: cols,
            } => {
                let tag = match kind {
                    TableKeyKind::Pk => "pk",
                    TableKeyKind::Uk => "uk",
                };
                table_keys.push(format!("{tag}({})", cols.join(", ")));
            }
            SchemaMember::Column(col) => {
                let col_diff = if override_diff == DiffStatus::Removed {
                    DiffStatus::Removed
                } else {
                    let col_fqn = format!("{fqn}.{}", col.name);
                    diff_map
                        .get(&col_fqn)
                        .copied()
                        .unwrap_or(DiffStatus::Unchanged)
                };
                columns.push(build_column_view(
                    ns, col, resolved, viewer_ns, scope, col_diff,
                ));
            }
        }
    }
    let partition = find_attr_text(&s.attrs, "partition");
    let datastore = s
        .datastore
        .as_ref()
        .filter(|ds| path_item_visible(resolved, ns, ds, viewer_ns, scope))
        .map(render_path);
    let owner = find_attr_ref_fqn(&s.attrs, "owner", ns, resolved).filter(|owner_fqn| {
        owner_fqn.rsplit_once("::").is_some_and(|(ons, oname)| {
            resolved
                .item_visibility(ons, oname)
                .is_some_and(|v| scope.is_vis_allowed_for(v, ons, Some(owner_fqn), viewer_ns))
        })
    });
    let diff = if override_diff == DiffStatus::Removed {
        DiffStatus::Removed
    } else {
        diff_map.get(&fqn).copied().unwrap_or(DiffStatus::Unchanged)
    };
    SchemaContractView {
        fqn,
        datastore,
        owner,
        is_global: partition.as_deref() == Some("global"),
        partition,
        description: s.description.clone(),
        columns,
        table_keys,
        diff,
    }
}

fn build_column_view(
    ns: &str,
    col: &crate::syntax::ast::ColumnDecl,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
    diff: DiffStatus,
) -> ColumnView {
    let is_pk = col.attrs.iter().any(|a| matches!(a, ColAttr::Pk));
    let is_unique = col.attrs.iter().any(|a| matches!(a, ColAttr::Uk));
    let (fk_target, fk_target_schema) = col
        .attrs
        .iter()
        .find_map(|a| {
            if let ColAttr::Fk { target, .. } = a {
                if !path_item_visible(resolved, ns, &target.path, viewer_ns, scope) {
                    return None;
                }
                let tgt = if target.fields.is_empty() {
                    render_path(&target.path)
                } else {
                    format!("{}.{}", render_path(&target.path), target.fields.join("."))
                };
                let tschema = resolved
                    .resolve_item(ns, &target.path)
                    .map(|(tns, tn)| format!("{tns}::{tn}"));
                Some((Some(tgt), tschema))
            } else {
                None
            }
        })
        .unwrap_or((None, None));
    let raw_type = render_type_expr(&col.ty);
    let type_text = sanitize_code_expr_for_viewer(&raw_type, resolved, ns, viewer_ns, scope);
    ColumnView {
        name: col.name.clone(),
        type_text,
        mermaid_type: normalize_mermaid_er_type(&col.ty),
        is_optional: is_type_optional(&col.ty),
        range_chip: extract_range_chip(&col.ty),
        is_pk,
        is_uk: is_unique,
        fk_target,
        fk_target_schema,
        diff,
    }
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
fn build_port_contract_view(
    ns: &str,
    comp_name: &str,
    p: &PortDecl,
    eff_vis: &Visibility,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
    diff: DiffStatus,
) -> PortContractView {
    let fqn = format!("{ns}::{comp_name}.{}", p.name);
    let hidden_spread_fields = collect_hidden_spread_fields(p, ns, resolved, viewer_ns, scope);
    let sanitize_type_str = |raw: String| -> String {
        sanitize_code_expr_for_viewer(&raw, resolved, ns, viewer_ns, scope)
    };
    let sanitize_expr_str = |raw: String| -> String {
        let mut s = sanitize_code_expr_for_viewer(&raw, resolved, ns, viewer_ns, scope);
        if !hidden_spread_fields.is_empty() {
            s = redact_hidden_in_fields(&s, &hidden_spread_fields, true);
        }
        s
    };

    let params = p
        .tail
        .params
        .iter()
        .map(|par| match par {
            Param::Named { name, ty } => {
                let t_str = ty.as_ref().map_or_else(
                    || "Any".to_owned(),
                    |t| sanitize_type_str(render_type_expr(t)),
                );
                let opt = ty.as_ref().is_some_and(is_type_optional);
                (name.clone(), t_str, opt)
            }
            Param::Spread { schema, fields } => {
                if path_item_visible(resolved, ns, schema, viewer_ns, scope) {
                    (
                        format!("..{}", render_path(schema)),
                        format!("[{}]", fields.join(", ")),
                        false,
                    )
                } else {
                    ("..<internal>".to_owned(), "[<internal>]".to_owned(), false)
                }
            }
        })
        .collect();
    let (ret_type, ret_optional) = p.tail.ret.as_ref().map_or_else(
        || ("Unit".to_owned(), false),
        |t| (sanitize_type_str(render_type_expr(t)), is_type_optional(t)),
    );
    let mut fails = Vec::new();
    let mut env = Vec::new();
    let mut effects = Vec::new();
    let mut atomic = None;
    let mut idempotent = None;
    for cl in &p.tail.clauses {
        match cl {
            PortClause::Fails(list) => {
                for o in list {
                    let s = o.guard.as_ref().map_or_else(
                        || format!("'{}'", o.tag),
                        |g| format!("'{}' when {}", o.tag, sanitize_expr_str(render_expr(g))),
                    );
                    fails.push(s);
                }
            }
            PortClause::Env(list) => {
                env.extend(list.iter().map(|t| format!("'{t}'")));
            }
            PortClause::Effects(list) => {
                for e in list {
                    let visible = match e {
                        Effect::Pure | Effect::Nondet => true,
                        Effect::External(pth) => {
                            resolved.resolve_item(ns, pth).is_none()
                                || path_item_visible(resolved, ns, pth, viewer_ns, scope)
                        }
                        Effect::Reads(pth)
                        | Effect::Writes(pth)
                        | Effect::Acquires(pth)
                        | Effect::Releases(pth) => {
                            path_item_visible(resolved, ns, pth, viewer_ns, scope)
                        }
                    };
                    if visible {
                        effects.push(render_effect_compact(e));
                    }
                }
            }
            PortClause::Atomic(a) => {
                let visible = match a {
                    AtomicSpec::None => true,
                    AtomicSpec::DbTxn(pth)
                    | AtomicSpec::SingleWriter(pth)
                    | AtomicSpec::Lock(pth) => {
                        path_item_visible(resolved, ns, pth, viewer_ns, scope)
                    }
                };
                if visible {
                    atomic = Some(render_atomic_compact(a));
                }
            }
            PortClause::Idempotent(attrs) => {
                let rendered = render_attrs_for_viewer(attrs, ns, resolved, viewer_ns, scope);
                if !rendered.is_empty() {
                    idempotent = Some(rendered);
                }
            }
        }
    }
    let mut description = None;
    let mut requires = Vec::new();
    let mut ok_when = Vec::new();
    let mut ensures_ok = Vec::new();
    let mut assumes = Vec::new();
    let mut obligations = Vec::new();
    if let Some(body) = &p.tail.body {
        for item in body {
            match item {
                PortBodyItem::Description(d) => description = Some(d.clone()),
                PortBodyItem::Requires(e) => requires.push(sanitize_expr_str(render_expr(e))),
                PortBodyItem::OkWhen(e) => ok_when.push(sanitize_expr_str(render_expr(e))),
                PortBodyItem::EnsuresOk(e) => ensures_ok.push(sanitize_expr_str(render_expr(e))),
                PortBodyItem::Assumes(spec) => match spec {
                    crate::syntax::ast::AssumesSpec::List(ps) => {
                        for pth in ps {
                            if path_item_visible(resolved, ns, pth, viewer_ns, scope) {
                                assumes.push(render_path(pth));
                            }
                        }
                    }
                    crate::syntax::ast::AssumesSpec::Wildcard(_) => {
                        assumes.push("*".to_owned());
                    }
                },
                PortBodyItem::CreatesOnOk(ps) => {
                    for o in ps {
                        if path_item_visible(resolved, ns, o, viewer_ns, scope) {
                            obligations.push(format!("+ok {}", render_path(o)));
                        }
                    }
                }
                PortBodyItem::CreatesOnFail(arms) => {
                    for a in arms {
                        for o in &a.obligations {
                            if path_item_visible(resolved, ns, o, viewer_ns, scope) {
                                obligations.push(format!("+fail('{}') {}", a.tag, render_path(o)));
                            }
                        }
                    }
                }
                PortBodyItem::CreatesOnEnv(arms) => {
                    for a in arms {
                        for o in &a.obligations {
                            if path_item_visible(resolved, ns, o, viewer_ns, scope) {
                                obligations.push(format!("+env('{}') {}", a.tag, render_path(o)));
                            }
                        }
                    }
                }
                PortBodyItem::DischargesOnOk(ps) => {
                    for o in ps {
                        if path_item_visible(resolved, ns, o, viewer_ns, scope) {
                            obligations.push(format!("-ok {}", render_path(o)));
                        }
                    }
                }
                PortBodyItem::DischargesOnFail(arms) => {
                    for a in arms {
                        for o in &a.obligations {
                            if path_item_visible(resolved, ns, o, viewer_ns, scope) {
                                obligations.push(format!("-fail('{}') {}", a.tag, render_path(o)));
                            }
                        }
                    }
                }
                PortBodyItem::DischargesIfActiveOnOk(ps) => {
                    for o in ps {
                        if path_item_visible(resolved, ns, o, viewer_ns, scope) {
                            obligations.push(format!("-if_active {}", render_path(o)));
                        }
                    }
                }
                PortBodyItem::TransformsOnOk { from, to } => {
                    if path_item_visible(resolved, ns, to, viewer_ns, scope) {
                        let src: Vec<String> = from
                            .iter()
                            .filter(|o| path_item_visible(resolved, ns, o, viewer_ns, scope))
                            .map(render_path)
                            .collect();
                        if !src.is_empty() {
                            obligations.push(format!("{} -> {}", src.join("|"), render_path(to)));
                        }
                    }
                }
            }
        }
    }
    PortContractView {
        fqn,
        namespace: ns.to_owned(),
        component: comp_name.to_owned(),
        name: p.name.clone(),
        visibility: vis_label(eff_vis),
        compensation_only: p.compensation,
        description,
        params,
        ret_type,
        ret_optional,
        fails,
        env,
        effects,
        atomic,
        idempotent,
        requires,
        ok_when,
        ensures_ok,
        assumes,
        obligations,
        diff,
    }
}

fn resolve_enforced_by(
    ns: &str,
    by_paths: &[crate::syntax::ast::Path],
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
) -> Vec<String> {
    by_paths
        .iter()
        .filter(|p| path_item_visible(resolved, ns, p, viewer_ns, scope))
        .map(|p| {
            resolved
                .resolve_item(ns, p)
                .map_or_else(|| render_path(p), |(cns, cn)| format!("{cns}::{cn}"))
        })
        .collect()
}

fn render_effect_compact(e: &Effect) -> String {
    match e {
        Effect::Pure => "pure".to_owned(),
        Effect::Nondet => "nondet".to_owned(),
        Effect::Reads(p) => format!("reads({})", render_path(p)),
        Effect::Writes(p) => format!("writes({})", render_path(p)),
        Effect::Acquires(p) => format!("acquires({})", render_path(p)),
        Effect::Releases(p) => format!("releases({})", render_path(p)),
        Effect::External(p) => format!("external({})", render_path(p)),
    }
}

fn render_atomic_compact(a: &AtomicSpec) -> String {
    match a {
        AtomicSpec::None => "none".to_owned(),
        AtomicSpec::DbTxn(p) => format!("db_txn({})", render_path(p)),
        AtomicSpec::SingleWriter(p) => format!("single_writer({})", render_path(p)),
        AtomicSpec::Lock(p) => format!("lock({})", render_path(p)),
    }
}

const fn is_type_optional(ty: &TypeExpr) -> bool {
    ty.optional || matches!(ty.base, BaseType::Option(_))
}

fn normalize_mermaid_er_type(ty: &TypeExpr) -> String {
    let base = match &ty.base {
        BaseType::Int(_) => "INT",
        BaseType::Text { .. } => "TEXT",
        BaseType::Bytes(_) => "BYTES",
        BaseType::Bool => "BOOL",
        BaseType::Decimal { .. } => "DECIMAL",
        BaseType::Instant(_) => "INSTANT",
        BaseType::Enum(_) => "ENUM",
        BaseType::Id(_) => "ID",
        BaseType::Row(_) => "ROW",
        BaseType::Pick { .. } => "PICK",
        BaseType::Unit => "UNIT",
        BaseType::List { .. } => "LIST",
        BaseType::Map { .. } => "MAP",
        BaseType::Option(inner) => return normalize_mermaid_er_type(inner),
        BaseType::Record(_) => "RECORD",
        BaseType::Named { .. } => "TYPE",
    };
    base.to_owned()
}

fn extract_range_chip(ty: &TypeExpr) -> Option<String> {
    match &ty.base {
        BaseType::Int(Some(r)) => Some(format!(
            "{}..{}",
            r.lo.as_deref().unwrap_or(""),
            r.hi.as_deref().unwrap_or("")
        )),
        BaseType::Text { range, unit } => {
            let u = match unit {
                crate::syntax::ast::TextUnit::Bytes => "bytes",
                crate::syntax::ast::TextUnit::Codepoints => "codepoints",
            };
            Some(format!(
                "{}..{} {u}",
                range.lo.as_deref().unwrap_or(""),
                range.hi.as_deref().unwrap_or("")
            ))
        }
        BaseType::Bytes(r) => Some(format!(
            "{}..{} B",
            r.lo.as_deref().unwrap_or(""),
            r.hi.as_deref().unwrap_or("")
        )),
        BaseType::Decimal {
            precision, scale, ..
        } => Some(format!("({precision},{scale})")),
        BaseType::Option(inner) => extract_range_chip(inner),
        _ => None,
    }
}

fn collect_hidden_spread_fields<'a>(
    p: &'a PortDecl,
    ns: &str,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
) -> BTreeSet<&'a str> {
    let mut hidden = BTreeSet::new();
    for par in &p.tail.params {
        if let Param::Spread { schema, fields } = par
            && !path_item_visible(resolved, ns, schema, viewer_ns, scope)
        {
            for f in fields {
                hidden.insert(f.as_str());
            }
        }
    }
    hidden
}

fn find_port_decl<'a>(
    catalog: &'a Catalog,
    ns: &str,
    comp: &str,
    port: &str,
) -> Option<&'a PortDecl> {
    let cf = catalog.files.get(ns)?;
    for entry in &cf.file.entries {
        if let TopEntryKind::Component(c) = &entry.kind
            && c.name == comp
        {
            for m in &c.members {
                if let CompMemberKind::Port(p) = &m.kind
                    && p.name == port
                {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn sanitize_invariant_body_for_render(
    raw_body: &str,
    inv_scope: &InvScope,
    ns: &str,
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    eff_viewer: Option<&str>,
    scope: &ScopeFilter,
) -> String {
    let resolved_port = match inv_scope {
        InvScope::OnInvoke(r) => resolved.resolve_port(ns, r),
        _ => None,
    };
    let invoke_port_hidden = resolved_port.as_ref().is_some_and(|p| {
        !scope.is_vis_allowed_for(
            &p.vis,
            &p.ns,
            Some(&format!("{}::{}.{}", p.ns, p.comp, p.name)),
            eff_viewer,
        )
    });
    let mut body = sanitize_code_expr_for_viewer_ext(
        raw_body,
        resolved,
        ns,
        eff_viewer,
        scope,
        false,
        invoke_port_hidden,
        &BTreeSet::new(),
    );
    if !invoke_port_hidden
        && let Some(ps) = resolved_port
        && let Some(port_decl) = find_port_decl(catalog, &ps.ns, &ps.comp, &ps.name)
    {
        let port_fqn = format!("{}::{}.{}", ps.ns, ps.comp, ps.name);
        let port_viewer = scope.effective_viewer_for(&ps.ns, Some(&port_fqn));
        let hidden = collect_hidden_spread_fields(port_decl, &ps.ns, resolved, port_viewer, scope);
        if !hidden.is_empty() {
            body = redact_hidden_in_fields(&body, &hidden, false);
        }
    }
    body
}

fn redact_hidden_in_fields(raw: &str, hidden: &BTreeSet<&str>, allow_bare: bool) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut idx = 0usize;
    while idx < bytes.len() {
        let ch = raw[idx..].chars().next().unwrap_or('\0');
        // Preserve single- and double-quoted literals verbatim (handling `\` escapes).
        if ch == '\'' || ch == '"' {
            let quote = ch as u8;
            let start = idx;
            idx += 1;
            while idx < bytes.len() {
                if bytes[idx] == b'\\' && idx + 1 < bytes.len() {
                    idx += 1;
                    let esc = raw[idx..].chars().next().unwrap_or('\0');
                    idx += esc.len_utf8();
                    continue;
                }
                if bytes[idx] == quote {
                    idx += 1;
                    break;
                }
                let c = raw[idx..].chars().next().unwrap_or('\0');
                idx += c.len_utf8();
            }
            out.push_str(&raw[start..idx]);
            continue;
        }
        if !(ch.is_ascii_alphabetic() || ch == '_') {
            out.push(ch);
            idx += ch.len_utf8();
            continue;
        }
        let start = idx;
        while idx < bytes.len() {
            let c = raw[idx..].chars().next().unwrap_or('\0');
            if c.is_ascii_alphanumeric() || c == '_' {
                idx += c.len_utf8();
            } else {
                break;
            }
        }
        let ident = &raw[start..idx];
        let after_dot = start >= 1 && bytes[start - 1] == b'.';
        let after_in_dot = start >= 3
            && &bytes[start - 3..start] == b"in."
            && (start == 3
                || !raw[..start - 3]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_'));
        let after_colon = start >= 2 && &bytes[start - 2..start] == b"::";
        let after_lt = start >= 1 && bytes[start - 1] == b'<';
        let next_non_ws = raw[idx..].trim_start().as_bytes().first().copied();
        let followed_by_colon_or_paren = matches!(next_non_ws, Some(b':' | b'('));
        let is_kw = matches!(
            ident,
            "true" | "false" | "None" | "Some" | "in" | "out" | "req" | "implies" | "when"
        );
        let should_redact = hidden.contains(ident)
            && !after_colon
            && !after_lt
            && (after_in_dot
                || (allow_bare && !after_dot && !followed_by_colon_or_paren && !is_kw));
        if should_redact {
            out.push_str("<internal>");
            // Consume any nested `.subfield` chain so private record subfields do not leak.
            while idx + 1 < bytes.len()
                && bytes[idx] == b'.'
                && (bytes[idx + 1].is_ascii_alphabetic() || bytes[idx + 1] == b'_')
            {
                idx += 1;
                while idx < bytes.len()
                    && (bytes[idx].is_ascii_alphanumeric() || bytes[idx] == b'_')
                {
                    idx += 1;
                }
            }
        } else {
            out.push_str(ident);
        }
    }
    out
}
