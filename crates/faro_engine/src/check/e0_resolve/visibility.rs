//! Cross-namespace visibility traversal over top-level catalog entries for `E0`.

use crate::catalog::Catalog;
use crate::diag::Diagnostic;
use crate::syntax::ast::{
    AttrItem, AttrKey, AttrVal, Expr, Param, SchemaMember, SimpleTarget, StepOutcomeClause,
    StepTarget, TopEntryKind, TypeRhs,
};

use super::assumptions::check_assumes_attr_val;
use super::flows::{collect_flow_steps, format_ref};
use super::ports::collect_type_paths;
use super::visibility_comp::check_component_visibility;
use super::visibility_helpers::{
    check_attr_val_visible, check_expr_visible, check_path_kind_resolved, check_path_visible,
    check_port_ref_visible, check_ref_visible, collect_attr_val_paths,
};
use super::{ItemLookup, ResolvedCatalog, SymbolKind};

#[allow(clippy::too_many_lines)]
pub(super) fn check_cross_ns_visibility(catalog: &Catalog, resolved: &mut ResolvedCatalog) {
    let mut new_diags = Vec::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let span = entry.span;
            match &entry.kind {
                TopEntryKind::Type(t) => {
                    if let TypeRhs::Alias(te) | TypeRhs::Distinct(te) = &t.rhs {
                        let mut paths = Vec::new();
                        collect_type_paths(te, &mut paths);
                        let ctx = format!("type `{}`", t.name);
                        for p in &paths {
                            check_path_visible(
                                resolved,
                                ns,
                                &cf.rel_path,
                                span,
                                &ctx,
                                p,
                                &mut new_diags,
                            );
                        }
                    }
                }
                TopEntryKind::Schema(s) => {
                    let ctx = format!("schema `{}`", s.name);
                    if let Some(ds) = &s.datastore {
                        check_path_visible(
                            resolved,
                            ns,
                            &cf.rel_path,
                            span,
                            &ctx,
                            ds,
                            &mut new_diags,
                        );
                        check_path_kind_resolved(
                            resolved,
                            ns,
                            &cf.rel_path,
                            span,
                            &ctx,
                            ds,
                            SymbolKind::Datastore,
                            "datastore",
                            &mut new_diags,
                        );
                    }
                    for a in &s.attrs {
                        if let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value,
                        } = a
                            && k == "owner"
                        {
                            let mut paths = Vec::new();
                            collect_attr_val_paths(value, &mut paths);
                            for p in &paths {
                                check_path_visible(
                                    resolved,
                                    ns,
                                    &cf.rel_path,
                                    span,
                                    &ctx,
                                    p,
                                    &mut new_diags,
                                );
                            }
                        }
                    }
                    for m in &s.members {
                        if let SchemaMember::Column(col) = m {
                            let mut paths = Vec::new();
                            collect_type_paths(&col.ty, &mut paths);
                            for p in &paths {
                                check_path_visible(
                                    resolved,
                                    ns,
                                    &cf.rel_path,
                                    span,
                                    &ctx,
                                    p,
                                    &mut new_diags,
                                );
                            }
                            for attr in &col.attrs {
                                if let crate::syntax::ast::ColAttr::Fk { target, .. } = attr {
                                    check_path_visible(
                                        resolved,
                                        ns,
                                        &cf.rel_path,
                                        span,
                                        &ctx,
                                        &target.path,
                                        &mut new_diags,
                                    );
                                }
                            }
                        }
                    }
                }
                TopEntryKind::SpecFn(sf) => {
                    let ctx = format!("spec_fn `{}`", sf.name);
                    let mut paths = Vec::new();
                    for param in &sf.params {
                        match param {
                            Param::Spread { schema, .. } => paths.push(schema.clone()),
                            Param::Named { ty: Some(ty), .. } => collect_type_paths(ty, &mut paths),
                            Param::Named { ty: None, .. } => {}
                        }
                    }
                    collect_type_paths(&sf.ret, &mut paths);
                    for p in &paths {
                        check_path_visible(
                            resolved,
                            ns,
                            &cf.rel_path,
                            span,
                            &ctx,
                            p,
                            &mut new_diags,
                        );
                    }
                }
                TopEntryKind::Component(comp) => {
                    check_component_visibility(
                        resolved,
                        ns,
                        &cf.rel_path,
                        span,
                        comp,
                        &mut new_diags,
                    );
                }
                TopEntryKind::Flow(flow) => {
                    let ctx = format!("flow `{}`", flow.name);
                    for ls in &flow.hold_locks {
                        check_path_visible(
                            resolved,
                            ns,
                            &cf.rel_path,
                            span,
                            &ctx,
                            &ls.lock,
                            &mut new_diags,
                        );
                    }
                    if let Some(enforces) = &flow.enforces {
                        for p in enforces {
                            check_path_visible(
                                resolved,
                                ns,
                                &cf.rel_path,
                                span,
                                &ctx,
                                p,
                                &mut new_diags,
                            );
                        }
                    }
                    if let Some(attrs) = &flow.concurrency {
                        let mut paths = Vec::new();
                        let mut conflict_paths = Vec::new();
                        let mut sub_asm_paths = Vec::new();
                        for a in attrs {
                            if let AttrItem::Named {
                                key: AttrKey::Word(k),
                                value,
                            } = a
                                && matches!(
                                    k.as_str(),
                                    "assumes" | "conflicts" | "crash_model" | "liveness"
                                )
                            {
                                collect_attr_val_paths(value, &mut paths);
                                if k == "conflicts" {
                                    collect_attr_val_paths(value, &mut conflict_paths);
                                } else if k == "assumes"
                                    && let AttrVal::Wildcard(ws) = value
                                {
                                    for (op, ps) in &ws.ops {
                                        if matches!(op, crate::syntax::ast::WildcardOp::Sub) {
                                            sub_asm_paths.extend(ps.iter().cloned());
                                        }
                                    }
                                }
                            }
                        }
                        for p in &paths {
                            check_path_visible(
                                resolved,
                                ns,
                                &cf.rel_path,
                                span,
                                &ctx,
                                p,
                                &mut new_diags,
                            );
                        }
                        for p in &conflict_paths {
                            check_path_kind_resolved(
                                resolved,
                                ns,
                                &cf.rel_path,
                                span,
                                &ctx,
                                p,
                                SymbolKind::Flow,
                                "flow",
                                &mut new_diags,
                            );
                        }
                        for p in &sub_asm_paths {
                            check_path_kind_resolved(
                                resolved,
                                ns,
                                &cf.rel_path,
                                span,
                                &ctx,
                                p,
                                SymbolKind::Assumption,
                                "assumption",
                                &mut new_diags,
                            );
                        }
                    }
                    for step in collect_flow_steps(flow) {
                        for arg in &step.tail.args {
                            check_expr_visible(
                                resolved,
                                ns,
                                &cf.rel_path,
                                span,
                                &ctx,
                                &arg.value,
                                &mut new_diags,
                            );
                        }
                        let check_simple =
                            |t: &SimpleTarget, diags: &mut Vec<(String, Diagnostic)>| {
                                if let SimpleTarget::Ok(Some(e)) = t {
                                    check_expr_visible(
                                        resolved,
                                        ns,
                                        &cf.rel_path,
                                        span,
                                        &ctx,
                                        e,
                                        diags,
                                    );
                                }
                            };
                        if let Some(next) = &step.tail.next {
                            match next {
                                StepTarget::Simple(t) => check_simple(t, &mut new_diags),
                                StepTarget::Conditional { arms, else_target } => {
                                    for (cond, t) in arms {
                                        check_expr_visible(
                                            resolved,
                                            ns,
                                            &cf.rel_path,
                                            span,
                                            &ctx,
                                            cond,
                                            &mut new_diags,
                                        );
                                        check_simple(t, &mut new_diags);
                                    }
                                    check_simple(else_target, &mut new_diags);
                                }
                            }
                        }
                        for clause in &step.tail.outcomes {
                            if let StepOutcomeClause::OnFail(arms)
                            | StepOutcomeClause::OnEnv(arms) = clause
                            {
                                for arm in arms {
                                    check_simple(&arm.target, &mut new_diags);
                                }
                            }
                        }
                    }
                }
                TopEntryKind::Datastore(ds) => {
                    let ctx = format!("datastore `{}`", ds.name);
                    let mut paths = Vec::new();
                    for a in &ds.attrs {
                        if let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value,
                        } = a
                            && matches!(
                                k.as_str(),
                                "isolation" | "commit_outcome" | "consistency" | "assumes"
                            )
                        {
                            collect_attr_val_paths(value, &mut paths);
                        }
                    }
                    for p in &paths {
                        check_path_visible(
                            resolved,
                            ns,
                            &cf.rel_path,
                            span,
                            &ctx,
                            p,
                            &mut new_diags,
                        );
                    }
                }
                TopEntryKind::Obligation(obl) => {
                    let ctx = format!("obligation `{}`", obl.name);
                    for a in &obl.attrs {
                        if let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value: AttrVal::Expr(Expr::Ref(r)),
                        } = a
                            && k == "cleanup_via"
                        {
                            check_port_ref_visible(
                                resolved,
                                ns,
                                &cf.rel_path,
                                span,
                                &ctx,
                                r,
                                &mut new_diags,
                            );
                        }
                    }
                }
                TopEntryKind::Source(src) => {
                    let ctx = format!("source `{}`", src.name);
                    for a in &src.attrs {
                        if let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value,
                        } = a
                        {
                            if k == "invokes" || k == "dispatch" {
                                if let AttrVal::Expr(Expr::Ref(r)) = value
                                    && r.tag.is_none()
                                {
                                    if k == "invokes" && r.field_path.fields.is_empty() {
                                        check_path_visible(
                                            resolved,
                                            ns,
                                            &cf.rel_path,
                                            span,
                                            &ctx,
                                            &r.field_path.path,
                                            &mut new_diags,
                                        );
                                    } else {
                                        check_port_ref_visible(
                                            resolved,
                                            ns,
                                            &cf.rel_path,
                                            span,
                                            &ctx,
                                            r,
                                            &mut new_diags,
                                        );
                                    }
                                    let is_resolved = resolved.resolve_port(ns, r).is_some()
                                        || (k == "invokes"
                                            && r.field_path.fields.is_empty()
                                            && resolved
                                                .resolve_item(ns, &r.field_path.path)
                                                .is_some_and(|(fns, fname)| {
                                                    resolved
                                                        .symbols
                                                        .get(&fns)
                                                        .and_then(|t| t.get(&fname))
                                                        .is_some_and(|s| s.kind == SymbolKind::Flow)
                                                }));
                                    if !is_resolved
                                        && !matches!(
                                            resolved.lookup_item(ns, &r.field_path.path),
                                            ItemLookup::InaccessibleReexport
                                        )
                                    {
                                        new_diags.push((
                                            cf.rel_path.clone(),
                                            Diagnostic::error(
                                                "E_UNRESOLVED_SYMBOL",
                                                span,
                                                format!(
                                                    "{ctx} `{k}` references unresolved target `{}`",
                                                    format_ref(r)
                                                ),
                                            ),
                                        ));
                                    }
                                } else {
                                    new_diags.push((
                                        cf.rel_path.clone(),
                                        Diagnostic::error(
                                            "E_ATTR_TYPE",
                                            span,
                                            format!("{ctx} `{k}` expects a symbol reference"),
                                        ),
                                    ));
                                }
                            } else if k == "slots" {
                                if let AttrVal::Expr(Expr::Ref(r)) = value
                                    && r.tag.is_none()
                                {
                                    check_ref_visible(
                                        resolved,
                                        ns,
                                        &cf.rel_path,
                                        span,
                                        &ctx,
                                        r,
                                        &mut new_diags,
                                    );
                                    let is_resolved = match resolved
                                        .lookup_item(ns, &r.field_path.path)
                                    {
                                        ItemLookup::Found(mns, mname) => {
                                            if r.field_path.fields.is_empty() {
                                                resolved
                                                    .machines
                                                    .get(&mns)
                                                    .is_some_and(|ms| ms.contains_key(&mname))
                                            } else {
                                                r.field_path.fields.len() == 1
                                                    && resolved
                                                        .machines
                                                        .get(&mns)
                                                        .and_then(|ms| {
                                                            ms.get(&r.field_path.fields[0])
                                                        })
                                                        .is_some_and(|(owner, _)| owner == &mname)
                                            }
                                        }
                                        ItemLookup::InaccessibleReexport => true,
                                        ItemLookup::NotFound => false,
                                    };
                                    if !is_resolved {
                                        new_diags.push((
                                            cf.rel_path.clone(),
                                            Diagnostic::error(
                                                "E_UNRESOLVED_SYMBOL",
                                                span,
                                                format!(
                                                    "{ctx} `slots` references unresolved machine `{}`",
                                                    format_ref(r)
                                                ),
                                            ),
                                        ));
                                    }
                                } else {
                                    new_diags.push((
                                        cf.rel_path.clone(),
                                        Diagnostic::error(
                                            "E_ATTR_TYPE",
                                            span,
                                            format!("{ctx} `slots` expects a machine reference"),
                                        ),
                                    ));
                                }
                            } else if k == "assumes" {
                                check_assumes_attr_val(
                                    resolved,
                                    ns,
                                    &cf.rel_path,
                                    span,
                                    &ctx,
                                    value,
                                    &mut new_diags,
                                );
                            } else if k == "ordering" {
                                if let AttrVal::Expr(Expr::Call { args, .. }) = value {
                                    for arg in args {
                                        if let AttrItem::Named {
                                            key: AttrKey::Word(ak),
                                            value: av,
                                        } = arg
                                            && ak == "assumes"
                                        {
                                            check_assumes_attr_val(
                                                resolved,
                                                ns,
                                                &cf.rel_path,
                                                span,
                                                &ctx,
                                                av,
                                                &mut new_diags,
                                            );
                                        } else {
                                            let (AttrItem::Named { value: av, .. }
                                            | AttrItem::Positional(av)) = arg;
                                            check_attr_val_visible(
                                                resolved,
                                                ns,
                                                &cf.rel_path,
                                                span,
                                                &ctx,
                                                av,
                                                &mut new_diags,
                                            );
                                        }
                                    }
                                } else {
                                    check_attr_val_visible(
                                        resolved,
                                        ns,
                                        &cf.rel_path,
                                        span,
                                        &ctx,
                                        value,
                                        &mut new_diags,
                                    );
                                }
                            }
                        }
                    }
                }
                TopEntryKind::Invariant(inv) => {
                    let ctx = format!("invariant `{}`", inv.name);
                    for p in &inv.by {
                        check_path_visible(
                            resolved,
                            ns,
                            &cf.rel_path,
                            span,
                            &ctx,
                            p,
                            &mut new_diags,
                        );
                    }
                    if let crate::syntax::ast::InvScope::OnInvoke(port_ref) = &inv.scope {
                        check_port_ref_visible(
                            resolved,
                            ns,
                            &cf.rel_path,
                            span,
                            &ctx,
                            port_ref,
                            &mut new_diags,
                        );
                    }
                    match &inv.body {
                        crate::syntax::ast::InvariantBody::Expr(expr) => {
                            check_expr_visible(
                                resolved,
                                ns,
                                &cf.rel_path,
                                span,
                                &ctx,
                                expr,
                                &mut new_diags,
                            );
                        }
                        crate::syntax::ast::InvariantBody::Pattern(pat) => {
                            for a in &pat.args {
                                match a {
                                    AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => {
                                        check_attr_val_visible(
                                            resolved,
                                            ns,
                                            &cf.rel_path,
                                            span,
                                            &ctx,
                                            v,
                                            &mut new_diags,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    resolved.diagnostics.extend(new_diags);
}
