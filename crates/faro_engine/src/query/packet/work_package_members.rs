//! Port and machine member serializers for `faro_packet` `format=work_package`.

use std::collections::{BTreeMap, BTreeSet};

use crate::check::e0_resolve::ResolvedCatalog;
use crate::fmt::{render_expr, render_transition, render_type_expr};
use crate::json::JsonValue;
use crate::query::slice::ScopedSliceSelection;
use crate::syntax::ast::{
    AssumesSpec, AtomicSpec, AttrItem, AttrKey, AttrVal, Effect, Expr, MachineDecl, MachineKind,
    MachineMember, Param, PortBodyItem, PortClause, PortDecl, SchemaMember, TransitionKind,
    ViaKind,
};

use super::helpers::{
    REDACTED_EXPR_SENTINEL, collect_wired_assumptions_from_attrs,
    collect_wired_assumptions_from_wildcard, exact_i128_json, expr_refs_visible, fmt_simple_expr,
    insert_scoped_assumption, is_datastore_visible, is_port_visible, is_symbol_visible,
    render_resolved_symbol, resolved_port_int_guards, strip_tag_quotes, type_expr_visible,
};
use super::scenarios::TrustedContractTuple;
use super::work_package::CatalogIndex;

pub(super) fn render_checked_expr(
    expr: &Expr,
    resolved: &ResolvedCatalog,
    owner_node_id: &str,
    ns: &str,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> String {
    if expr_refs_visible(expr, resolved, owner_node_id, ns, default_ns, selection) {
        render_expr(expr)
    } else {
        REDACTED_EXPR_SENTINEL.to_owned()
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn build_port_json(
    idx: &CatalogIndex<'_>,
    ns: &str,
    port_fqn: &str,
    port: &PortDecl,
    selection: &ScopedSliceSelection,
    default_ns: Option<&str>,
    trusted_contracts: &[TrustedContractTuple],
    comp_assumptions: &mut BTreeSet<String>,
    comp_lock_fqns: &mut BTreeSet<String>,
    comp_obl_fqns: &mut BTreeSet<String>,
    scoped_datastores: &mut BTreeSet<(String, String, String)>,
    needs_injectable_seams: &mut bool,
    needs_idempotent_double_note: &mut bool,
) -> JsonValue {
    let port_boundary_only = selection.boundary_only_nodes.contains(port_fqn);
    let mut params_json = Vec::new();
    for p in &port.tail.params {
        match p {
            Param::Spread { schema, fields } => {
                let resolved_schema = idx.resolved.resolve_item(ns, schema);
                let schema_vis = resolved_schema.as_ref().is_some_and(|(s_ns, s_name)| {
                    is_symbol_visible(
                        idx.resolved,
                        port_fqn,
                        ns,
                        s_ns,
                        s_name,
                        default_ns,
                        selection,
                    )
                });
                let schema_decl = resolved_schema.as_ref().and_then(|(s_ns, s_name)| {
                    idx.type_idx.schemas.get(&(s_ns.clone(), s_name.clone()))
                });
                for fname in fields {
                    let ty_str = if let (true, Some(sd), Some((s_ns, _))) =
                        (schema_vis, schema_decl, resolved_schema.as_ref())
                    {
                        sd.members
                            .iter()
                            .find_map(|m| match m {
                                SchemaMember::Column(col) if &col.name == fname => Some(
                                    if type_expr_visible(
                                        &col.ty,
                                        idx.resolved,
                                        port_fqn,
                                        s_ns,
                                        default_ns,
                                        selection,
                                    ) {
                                        render_type_expr(&col.ty)
                                    } else {
                                        "[redacted: internal type]".to_owned()
                                    },
                                ),
                                _ => None,
                            })
                            .unwrap_or_else(|| "unknown".to_owned())
                    } else {
                        "[redacted: internal type]".to_owned()
                    };
                    let mut pm = BTreeMap::new();
                    pm.insert("name".to_owned(), JsonValue::Str(fname.clone()));
                    pm.insert("type".to_owned(), JsonValue::Str(ty_str));
                    params_json.push(JsonValue::Object(pm));
                }
            }
            Param::Named { name, ty } => {
                let ty_str = ty.as_ref().map_or_else(
                    || "Unit".to_owned(),
                    |t| {
                        if type_expr_visible(t, idx.resolved, port_fqn, ns, default_ns, selection) {
                            render_type_expr(t)
                        } else {
                            "[redacted: internal type]".to_owned()
                        }
                    },
                );
                let mut pm = BTreeMap::new();
                pm.insert("name".to_owned(), JsonValue::Str(name.clone()));
                pm.insert("type".to_owned(), JsonValue::Str(ty_str));
                params_json.push(JsonValue::Object(pm));
            }
        }
    }

    let returns_js = port.tail.ret.as_ref().map_or(JsonValue::Null, |ret| {
        if type_expr_visible(ret, idx.resolved, port_fqn, ns, default_ns, selection) {
            JsonValue::Str(render_type_expr(ret))
        } else {
            JsonValue::Str("[redacted: internal type]".to_owned())
        }
    });

    let (guards, _) = resolved_port_int_guards(&idx.type_idx, ns, port);
    let int_guards_json: Vec<JsonValue> = guards
        .into_iter()
        .map(|(param, lo, hi, optional)| {
            let mut gm = BTreeMap::new();
            gm.insert("param".to_owned(), JsonValue::Str(param));
            gm.insert("lo".to_owned(), lo.map_or(JsonValue::Null, exact_i128_json));
            gm.insert("hi".to_owned(), hi.map_or(JsonValue::Null, exact_i128_json));
            gm.insert("optional".to_owned(), JsonValue::Bool(optional));
            JsonValue::Object(gm)
        })
        .collect();

    let mut fails_json = Vec::new();
    let mut env_tags = BTreeSet::new();
    let mut effects_json = Vec::new();
    let mut atomic_str = "none".to_owned();
    let mut idem_keys = Vec::new();
    let mut port_asms = BTreeSet::new();
    let mut has_external = false;
    let mut has_idem = false;

    for clause in &port.tail.clauses {
        match clause {
            PortClause::Fails(specs) => {
                for spec in specs {
                    let mut fm = BTreeMap::new();
                    fm.insert(
                        "tag".to_owned(),
                        JsonValue::Str(strip_tag_quotes(&spec.tag).to_owned()),
                    );
                    let guard_js = spec.guard.as_ref().map_or(JsonValue::Null, |g| {
                        JsonValue::Str(render_checked_expr(
                            g,
                            idx.resolved,
                            port_fqn,
                            ns,
                            default_ns,
                            selection,
                        ))
                    });
                    fm.insert("guard".to_owned(), guard_js);
                    fails_json.push(JsonValue::Object(fm));
                }
            }
            PortClause::Env(tags) => {
                for t in tags {
                    env_tags.insert(strip_tag_quotes(t).to_owned());
                }
            }
            PortClause::Effects(effs) => {
                for eff in effs {
                    match eff {
                        Effect::Pure => effects_json.push(JsonValue::Str("pure".to_owned())),
                        Effect::Nondet => effects_json.push(JsonValue::Str("nondet".to_owned())),
                        Effect::Reads(p) | Effect::Writes(p) => {
                            let verb = if matches!(eff, Effect::Reads(_)) {
                                "reads"
                            } else {
                                "writes"
                            };
                            if let Some((d_ns, d_name)) = idx.resolved.resolve_item(ns, p)
                                && is_symbol_visible(
                                    idx.resolved,
                                    port_fqn,
                                    ns,
                                    &d_ns,
                                    &d_name,
                                    default_ns,
                                    selection,
                                )
                            {
                                let lbl = render_resolved_symbol(
                                    port_fqn, ns, &d_ns, &d_name, p, default_ns, selection,
                                );
                                effects_json.push(JsonValue::Str(format!("{verb}({lbl})")));
                            }
                        }
                        Effect::External(p) => {
                            has_external = true;
                            *needs_injectable_seams = true;
                            if let Some((d_ns, d_name)) = idx.resolved.resolve_item(ns, p) {
                                scoped_datastores.insert((
                                    port_fqn.to_owned(),
                                    ns.to_owned(),
                                    format!("{d_ns}::{d_name}"),
                                ));
                                if is_datastore_visible(
                                    idx.expanded,
                                    port_boundary_only,
                                    ns,
                                    &d_ns,
                                    &d_name,
                                    default_ns,
                                    &selection.boundary_namespaces,
                                ) {
                                    let lbl = render_resolved_symbol(
                                        port_fqn, ns, &d_ns, &d_name, p, default_ns, selection,
                                    );
                                    effects_json.push(JsonValue::Str(format!("external({lbl})")));
                                } else {
                                    effects_json.push(JsonValue::Str("external".to_owned()));
                                }
                            } else {
                                effects_json.push(JsonValue::Str(format!(
                                    "external({})",
                                    p.segments.join("::")
                                )));
                            }
                        }
                        Effect::Acquires(p) | Effect::Releases(p) => {
                            let verb = if matches!(eff, Effect::Acquires(_)) {
                                "acquires"
                            } else {
                                "releases"
                            };
                            if let Some((l_ns, l_name)) = idx.resolved.resolve_item(ns, p) {
                                let lk_fqn = format!("{l_ns}::{l_name}");
                                if selection.is_ref_visible(port_fqn, ns, &lk_fqn) {
                                    comp_lock_fqns.insert(lk_fqn);
                                    let lbl = render_resolved_symbol(
                                        port_fqn, ns, &l_ns, &l_name, p, default_ns, selection,
                                    );
                                    effects_json.push(JsonValue::Str(format!("{verb}({lbl})")));
                                }
                            }
                        }
                    }
                }
            }
            PortClause::Atomic(spec) => match spec {
                AtomicSpec::None => "none".clone_into(&mut atomic_str),
                AtomicSpec::DbTxn(ds) => {
                    *needs_injectable_seams = true;
                    if let Some((d_ns, d_name)) = idx.resolved.resolve_item(ns, ds) {
                        scoped_datastores.insert((
                            port_fqn.to_owned(),
                            ns.to_owned(),
                            format!("{d_ns}::{d_name}"),
                        ));
                        if is_datastore_visible(
                            idx.expanded,
                            port_boundary_only,
                            ns,
                            &d_ns,
                            &d_name,
                            default_ns,
                            &selection.boundary_namespaces,
                        ) {
                            let lbl = render_resolved_symbol(
                                port_fqn, ns, &d_ns, &d_name, ds, default_ns, selection,
                            );
                            atomic_str = format!("db_txn({lbl})");
                        } else {
                            "db_txn".clone_into(&mut atomic_str);
                        }
                    } else {
                        "db_txn".clone_into(&mut atomic_str);
                    }
                }
                AtomicSpec::Lock(p) => {
                    if let Some((l_ns, l_name)) = idx.resolved.resolve_item(ns, p) {
                        let lk_fqn = format!("{l_ns}::{l_name}");
                        if selection.is_ref_visible(port_fqn, ns, &lk_fqn) {
                            comp_lock_fqns.insert(lk_fqn);
                            let lbl = render_resolved_symbol(
                                port_fqn, ns, &l_ns, &l_name, p, default_ns, selection,
                            );
                            atomic_str = format!("lock({lbl})");
                        } else {
                            "lock".clone_into(&mut atomic_str);
                        }
                    } else {
                        "lock".clone_into(&mut atomic_str);
                    }
                }
                AtomicSpec::SingleWriter(p) => {
                    if let Some((s_ns, s_name)) = idx.resolved.resolve_item(ns, p) {
                        if let Some(ds_fqn) = idx
                            .resolved
                            .schema_datastores
                            .get(&s_ns)
                            .and_then(|m| m.get(&s_name))
                        {
                            scoped_datastores.insert((
                                port_fqn.to_owned(),
                                ns.to_owned(),
                                ds_fqn.clone(),
                            ));
                        }
                        if is_symbol_visible(
                            idx.resolved,
                            port_fqn,
                            ns,
                            &s_ns,
                            &s_name,
                            default_ns,
                            selection,
                        ) {
                            let lbl = render_resolved_symbol(
                                port_fqn, ns, &s_ns, &s_name, p, default_ns, selection,
                            );
                            atomic_str = format!("single_writer({lbl})");
                        } else {
                            "single_writer".clone_into(&mut atomic_str);
                        }
                    } else {
                        "single_writer".clone_into(&mut atomic_str);
                    }
                }
            },
            PortClause::Idempotent(attrs) => {
                has_idem = true;
                collect_wired_assumptions_from_attrs(
                    idx.expanded,
                    idx.resolved,
                    port_fqn,
                    ns,
                    attrs,
                    selection,
                    &mut port_asms,
                );
                for attr in attrs {
                    if let AttrItem::Named {
                        key: AttrKey::Word(k),
                        value,
                    } = attr
                        && k == "key"
                    {
                        match value {
                            AttrVal::List { items, .. } => {
                                for it in items {
                                    if let AttrVal::Expr(e) = it {
                                        idem_keys.push(fmt_simple_expr(e));
                                    }
                                }
                            }
                            AttrVal::Expr(e) => idem_keys.push(fmt_simple_expr(e)),
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    if has_external && has_idem {
        *needs_idempotent_double_note = true;
    }

    let mut desc_js = JsonValue::Null;
    let mut requires_json = Vec::new();
    let mut ok_when_json = Vec::new();
    let mut ensures_ok_json = Vec::new();
    let mut creates_on_ok = Vec::new();
    let mut creates_on_fail = Vec::new();
    let mut creates_on_env = Vec::new();
    let mut discharges_on_ok = Vec::new();
    let mut discharges_on_fail = Vec::new();
    let mut discharges_if_active_on_ok = Vec::new();
    let mut transforms_on_ok = Vec::new();

    let mut resolve_obls = |paths: &[crate::syntax::ast::Path]| -> Vec<JsonValue> {
        let mut out = Vec::new();
        for p in paths {
            if let Some((o_ns, o_name)) = idx.resolved.resolve_item(ns, p) {
                let fqn = format!("{o_ns}::{o_name}");
                if selection.is_ref_visible(port_fqn, ns, &fqn) {
                    comp_obl_fqns.insert(fqn.clone());
                    out.push(JsonValue::Str(fqn));
                }
            }
        }
        out
    };

    if let Some(items) = &port.tail.body {
        for item in items {
            match item {
                PortBodyItem::Description(d) => desc_js = JsonValue::Str(d.clone()),
                PortBodyItem::Requires(e) => requires_json.push(JsonValue::Str(
                    render_checked_expr(e, idx.resolved, port_fqn, ns, default_ns, selection),
                )),
                PortBodyItem::OkWhen(e) => ok_when_json.push(JsonValue::Str(render_checked_expr(
                    e,
                    idx.resolved,
                    port_fqn,
                    ns,
                    default_ns,
                    selection,
                ))),
                PortBodyItem::EnsuresOk(e) => ensures_ok_json.push(JsonValue::Str(
                    render_checked_expr(e, idx.resolved, port_fqn, ns, default_ns, selection),
                )),
                PortBodyItem::Assumes(AssumesSpec::List(paths)) => {
                    for p in paths {
                        insert_scoped_assumption(
                            idx.resolved,
                            port_fqn,
                            ns,
                            p,
                            selection,
                            &mut port_asms,
                        );
                    }
                }
                PortBodyItem::Assumes(AssumesSpec::Wildcard(ws)) => {
                    collect_wired_assumptions_from_wildcard(
                        idx.expanded,
                        idx.resolved,
                        port_fqn,
                        ns,
                        ws,
                        selection,
                        &mut port_asms,
                    );
                }
                PortBodyItem::CreatesOnOk(paths) => creates_on_ok.extend(resolve_obls(paths)),
                PortBodyItem::CreatesOnFail(arms) => {
                    for arm in arms {
                        let obls = resolve_obls(&arm.obligations);
                        if !obls.is_empty() {
                            let mut am = BTreeMap::new();
                            am.insert(
                                "tag".to_owned(),
                                JsonValue::Str(strip_tag_quotes(&arm.tag).to_owned()),
                            );
                            am.insert("obligations".to_owned(), JsonValue::Array(obls));
                            creates_on_fail.push(JsonValue::Object(am));
                        }
                    }
                }
                PortBodyItem::CreatesOnEnv(arms) => {
                    for arm in arms {
                        let obls = resolve_obls(&arm.obligations);
                        if !obls.is_empty() {
                            let mut am = BTreeMap::new();
                            am.insert(
                                "tag".to_owned(),
                                JsonValue::Str(strip_tag_quotes(&arm.tag).to_owned()),
                            );
                            am.insert("obligations".to_owned(), JsonValue::Array(obls));
                            creates_on_env.push(JsonValue::Object(am));
                        }
                    }
                }
                PortBodyItem::DischargesOnOk(paths) => discharges_on_ok.extend(resolve_obls(paths)),
                PortBodyItem::DischargesOnFail(arms) => {
                    for arm in arms {
                        let obls = resolve_obls(&arm.obligations);
                        if !obls.is_empty() {
                            let mut am = BTreeMap::new();
                            am.insert(
                                "tag".to_owned(),
                                JsonValue::Str(strip_tag_quotes(&arm.tag).to_owned()),
                            );
                            am.insert("obligations".to_owned(), JsonValue::Array(obls));
                            discharges_on_fail.push(JsonValue::Object(am));
                        }
                    }
                }
                PortBodyItem::DischargesIfActiveOnOk(paths) => {
                    discharges_if_active_on_ok.extend(resolve_obls(paths));
                }
                PortBodyItem::TransformsOnOk { from, to } => {
                    let from_obls = resolve_obls(from);
                    let to_obls = resolve_obls(std::slice::from_ref(to));
                    if !from_obls.is_empty()
                        && let Some(to_val) = to_obls.into_iter().next()
                    {
                        let mut tm = BTreeMap::new();
                        tm.insert("from".to_owned(), JsonValue::Array(from_obls));
                        tm.insert("to".to_owned(), to_val);
                        transforms_on_ok.push(JsonValue::Object(tm));
                    }
                }
            }
        }
    }

    comp_assumptions.extend(port_asms.iter().cloned());

    let mut obls_obj = BTreeMap::new();
    if !creates_on_ok.is_empty() {
        obls_obj.insert("creates_on_ok".to_owned(), JsonValue::Array(creates_on_ok));
    }
    if !creates_on_fail.is_empty() {
        obls_obj.insert(
            "creates_on_fail".to_owned(),
            JsonValue::Array(creates_on_fail),
        );
    }
    if !creates_on_env.is_empty() {
        obls_obj.insert(
            "creates_on_env".to_owned(),
            JsonValue::Array(creates_on_env),
        );
    }
    if !discharges_on_ok.is_empty() {
        obls_obj.insert(
            "discharges_on_ok".to_owned(),
            JsonValue::Array(discharges_on_ok),
        );
    }
    if !discharges_on_fail.is_empty() {
        obls_obj.insert(
            "discharges_on_fail".to_owned(),
            JsonValue::Array(discharges_on_fail),
        );
    }
    if !discharges_if_active_on_ok.is_empty() {
        obls_obj.insert(
            "discharges_if_active_on_ok".to_owned(),
            JsonValue::Array(discharges_if_active_on_ok),
        );
    }
    if !transforms_on_ok.is_empty() {
        obls_obj.insert(
            "transforms_on_ok".to_owned(),
            JsonValue::Array(transforms_on_ok),
        );
    }

    let port_trusted: Vec<JsonValue> = trusted_contracts
        .iter()
        .filter(|(pf, _, _, _)| pf == port_fqn)
        .map(|(_, machine, outcome, omitted)| {
            let mut tm = BTreeMap::new();
            tm.insert("machine".to_owned(), JsonValue::Str(machine.clone()));
            tm.insert("outcome".to_owned(), JsonValue::Str(outcome.clone()));
            tm.insert(
                "omitted_states".to_owned(),
                JsonValue::Array(omitted.iter().cloned().map(JsonValue::Str).collect()),
            );
            JsonValue::Object(tm)
        })
        .collect();

    let mut pm = BTreeMap::new();
    pm.insert("id".to_owned(), JsonValue::Str(port_fqn.to_owned()));
    pm.insert("name".to_owned(), JsonValue::Str(port.name.clone()));
    if port.compensation {
        pm.insert("compensation".to_owned(), JsonValue::Bool(true));
    }
    if !matches!(desc_js, JsonValue::Null) {
        pm.insert("description".to_owned(), desc_js);
    }
    if !params_json.is_empty() {
        pm.insert("params".to_owned(), JsonValue::Array(params_json));
    }
    if !matches!(returns_js, JsonValue::Null) {
        pm.insert("returns".to_owned(), returns_js);
    }
    if !int_guards_json.is_empty() {
        pm.insert("int_guards".to_owned(), JsonValue::Array(int_guards_json));
    }
    if !requires_json.is_empty() {
        pm.insert("requires".to_owned(), JsonValue::Array(requires_json));
    }
    if !ok_when_json.is_empty() {
        pm.insert("ok_when".to_owned(), JsonValue::Array(ok_when_json));
    }
    if !ensures_ok_json.is_empty() {
        pm.insert("ensures_ok".to_owned(), JsonValue::Array(ensures_ok_json));
    }
    if !fails_json.is_empty() {
        pm.insert("fails".to_owned(), JsonValue::Array(fails_json));
    }
    if !env_tags.is_empty() {
        pm.insert(
            "env".to_owned(),
            JsonValue::Array(env_tags.into_iter().map(JsonValue::Str).collect()),
        );
    }
    if !effects_json.is_empty() {
        pm.insert("effects".to_owned(), JsonValue::Array(effects_json));
    }
    if atomic_str != "none" {
        pm.insert("atomic".to_owned(), JsonValue::Str(atomic_str));
    }
    if !idem_keys.is_empty() {
        pm.insert(
            "idempotent_keys".to_owned(),
            JsonValue::Array(idem_keys.into_iter().map(JsonValue::Str).collect()),
        );
    }
    if !port_asms.is_empty() {
        pm.insert(
            "assumes".to_owned(),
            JsonValue::Array(port_asms.into_iter().map(JsonValue::Str).collect()),
        );
    }
    if !obls_obj.is_empty() {
        pm.insert("obligations".to_owned(), JsonValue::Object(obls_obj));
    }
    if !port_trusted.is_empty() {
        pm.insert(
            "trusted_contracts".to_owned(),
            JsonValue::Array(port_trusted),
        );
    }
    JsonValue::Object(pm)
}

#[allow(clippy::too_many_arguments)]
fn transition_via_visible(
    resolved: &ResolvedCatalog,
    ns: &str,
    comp_name: &str,
    mach_fqn: &str,
    via: &crate::syntax::ast::Ref,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> bool {
    if let Some(ps) = resolved.resolve_port(ns, via) {
        return is_port_visible(
            resolved, mach_fqn, ns, &ps.ns, &ps.comp, &ps.name, default_ns, selection,
        );
    }
    if via.field_path.fields.is_empty() && via.field_path.path.segments.len() == 1 {
        let port_name = &via.field_path.path.segments[0];
        if resolved
            .ports
            .get(ns)
            .and_then(|c| c.get(comp_name))
            .is_some_and(|p| p.contains_key(port_name))
        {
            return is_port_visible(
                resolved, mach_fqn, ns, ns, comp_name, port_name, default_ns, selection,
            );
        }
    }
    !(selection.boundary_only_nodes.contains(mach_fqn)
        || selection.boundary_namespaces.contains(ns)
        || default_ns.is_some_and(|v| v != ns))
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn build_machine_json(
    idx: &CatalogIndex<'_>,
    ns: &str,
    comp_name: &str,
    mach_fqn: &str,
    mach: &MachineDecl,
    selection: &ScopedSliceSelection,
    default_ns: Option<&str>,
    comp_assumptions: &mut BTreeSet<String>,
) -> JsonValue {
    let mut mm = BTreeMap::new();
    mm.insert("id".to_owned(), JsonValue::Str(mach_fqn.to_owned()));
    let mut partition = JsonValue::Null;
    let mut stored_in = JsonValue::Null;
    let mut absent = JsonValue::Null;
    let mut initial = JsonValue::Null;
    let mut ghost_counters = Vec::new();
    let mut transitions = Vec::new();

    if let MachineKind::Inline { attrs, members } = &mach.kind {
        for attr in attrs {
            if let AttrItem::Named {
                key: AttrKey::Word(k),
                value: AttrVal::Expr(e),
            } = attr
            {
                match k.as_str() {
                    "partition" => partition = JsonValue::Str(fmt_simple_expr(e)),
                    "absent" => absent = JsonValue::Str(render_expr(e)),
                    "initial" => initial = JsonValue::Str(render_expr(e)),
                    "stored_in" => {
                        if let Expr::Ref(r) = e {
                            let vis = idx
                                .resolved
                                .resolve_item(ns, &r.field_path.path)
                                .is_some_and(|(s_ns, s_name)| {
                                    is_symbol_visible(
                                        idx.resolved,
                                        mach_fqn,
                                        ns,
                                        &s_ns,
                                        &s_name,
                                        default_ns,
                                        selection,
                                    )
                                });
                            if vis {
                                stored_in = JsonValue::Str(fmt_simple_expr(e));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        for member in members {
            match member {
                MachineMember::GhostCounter { name, ty, init } => {
                    let ty_str =
                        if type_expr_visible(ty, idx.resolved, mach_fqn, ns, default_ns, selection)
                        {
                            render_type_expr(ty)
                        } else {
                            "[redacted: internal type]".to_owned()
                        };
                    let mut gc = BTreeMap::new();
                    gc.insert("name".to_owned(), JsonValue::Str(name.clone()));
                    gc.insert("type".to_owned(), JsonValue::Str(ty_str));
                    gc.insert("init".to_owned(), JsonValue::Str(init.clone()));
                    ghost_counters.push(JsonValue::Object(gc));
                }
                MachineMember::Transition(tr) => {
                    let mut tr_vis = true;
                    match &tr.kind {
                        TransitionKind::Normal {
                            via_kind,
                            via,
                            guard,
                            inhibited_under,
                            ..
                        } => {
                            if *via_kind != ViaKind::AutoEnv
                                && !transition_via_visible(
                                    idx.resolved,
                                    ns,
                                    comp_name,
                                    mach_fqn,
                                    via,
                                    default_ns,
                                    selection,
                                )
                            {
                                tr_vis = false;
                            }
                            if let Some(g) = guard
                                && !expr_refs_visible(
                                    g,
                                    idx.resolved,
                                    mach_fqn,
                                    ns,
                                    default_ns,
                                    selection,
                                )
                            {
                                tr_vis = false;
                            }
                            for p in inhibited_under {
                                insert_scoped_assumption(
                                    idx.resolved,
                                    mach_fqn,
                                    ns,
                                    p,
                                    selection,
                                    comp_assumptions,
                                );
                                if let Some((a_ns, a_name)) = idx.resolved.resolve_item(ns, p)
                                    && !is_symbol_visible(
                                        idx.resolved,
                                        mach_fqn,
                                        ns,
                                        &a_ns,
                                        &a_name,
                                        default_ns,
                                        selection,
                                    )
                                {
                                    tr_vis = false;
                                }
                            }
                        }
                        TransitionKind::Env { via, .. } => {
                            if !transition_via_visible(
                                idx.resolved,
                                ns,
                                comp_name,
                                mach_fqn,
                                via,
                                default_ns,
                                selection,
                            ) {
                                tr_vis = false;
                            }
                        }
                    }
                    transitions.push(JsonValue::Str(if tr_vis {
                        render_transition(tr)
                    } else {
                        REDACTED_EXPR_SENTINEL.to_owned()
                    }));
                }
                MachineMember::Description(_) | MachineMember::Attr(_) => {}
            }
        }
    }

    if !matches!(partition, JsonValue::Null) {
        mm.insert("partition".to_owned(), partition);
    }
    if !matches!(stored_in, JsonValue::Null) {
        mm.insert("stored_in".to_owned(), stored_in);
    }
    if !matches!(absent, JsonValue::Null) {
        mm.insert("absent".to_owned(), absent);
    }
    if !matches!(initial, JsonValue::Null) {
        mm.insert("initial".to_owned(), initial);
    }
    if !ghost_counters.is_empty() {
        mm.insert(
            "ghost_counters".to_owned(),
            JsonValue::Array(ghost_counters),
        );
    }
    if !transitions.is_empty() {
        mm.insert("transitions".to_owned(), JsonValue::Array(transitions));
    }
    JsonValue::Object(mm)
}
