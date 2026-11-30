//! Assumption wiring verification (`W_ASSUMPTION_UNWIRED`) and `assumes` attribute checks for `E0`.

use std::collections::BTreeSet;

use crate::catalog::Catalog;
use crate::diag::{Diagnostic, Severity, Span};
use crate::syntax::ast::{
    AssumesSpec, AttrItem, AttrKey, AttrVal, CompMemberKind, Expr, MachineKind, MachineMember,
    Path, PortBodyItem, PortClause, TopEntryKind, TransitionKind,
};

use super::visibility_helpers::{check_path_kind_resolved, check_path_visible};
use super::{ResolvedCatalog, SymbolKind};

pub(super) fn check_wired_assumptions(catalog: &Catalog, resolved: &mut ResolvedCatalog) {
    let mut wired: BTreeSet<(String, String)> = BTreeSet::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Datastore(ds) => {
                    collect_wired_in_attrs(resolved, ns, &ds.attrs, &mut wired);
                }
                TopEntryKind::Source(src) => {
                    collect_wired_in_attrs(resolved, ns, &src.attrs, &mut wired);
                }
                TopEntryKind::Component(comp) => {
                    for m in &comp.members {
                        match &m.kind {
                            CompMemberKind::Machine(mc) => {
                                if let MachineKind::Inline { members, .. } = &mc.kind {
                                    for mm in members {
                                        if let MachineMember::Transition(tr) = mm
                                            && let TransitionKind::Normal {
                                                inhibited_under, ..
                                            } = &tr.kind
                                        {
                                            for p in inhibited_under {
                                                mark_wired(resolved, ns, p, &mut wired);
                                            }
                                        }
                                    }
                                }
                            }
                            CompMemberKind::Port(port) => {
                                for clause in &port.tail.clauses {
                                    if let PortClause::Idempotent(attrs) = clause {
                                        collect_wired_in_attrs(resolved, ns, attrs, &mut wired);
                                    }
                                }
                                if let Some(body) = &port.tail.body {
                                    for item in body {
                                        if let PortBodyItem::Assumes(spec) = item {
                                            mark_assumes_spec(resolved, ns, spec, &mut wired);
                                        }
                                    }
                                }
                            }
                            CompMemberKind::Macro(_) => {}
                        }
                    }
                }
                TopEntryKind::Flow(flow) => {
                    if let Some(conc) = &flow.concurrency {
                        collect_wired_in_attrs(resolved, ns, conc, &mut wired);
                    }
                }
                _ => {}
            }
        }
    }

    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let names: Vec<String> = match &entry.kind {
                TopEntryKind::Assumptions(items) => items.iter().map(|a| a.name.clone()).collect(),
                TopEntryKind::Assumption(a) => vec![a.name.clone()],
                _ => Vec::new(),
            };
            for name in names {
                if !wired.contains(&(ns.clone(), name.clone())) {
                    resolved.diagnostics.push((
                        cf.rel_path.clone(),
                        Diagnostic {
                            code: "W_ASSUMPTION_UNWIRED",
                            severity: Severity::Warning,
                            span: entry.span,
                            message: format!(
                                "assumption `{ns}::{name}` is declared but not wired to any semantic hook"
                            ),
                        },
                    ));
                }
            }
        }
    }
}

pub(super) fn collect_wired_in_attrs(
    resolved: &ResolvedCatalog,
    ns: &str,
    attrs: &[AttrItem],
    wired: &mut BTreeSet<(String, String)>,
) {
    for item in attrs {
        let val = match item {
            AttrItem::Named { key, value } => {
                if matches!(key, AttrKey::Word(w) if w == "assumes") {
                    mark_attr_val_paths(resolved, ns, value, wired);
                }
                value
            }
            AttrItem::Positional(value) => value,
        };
        if let AttrVal::Expr(Expr::Call { args, .. }) = val {
            collect_wired_in_attrs(resolved, ns, args, wired);
        }
    }
}

pub(super) fn mark_attr_val_paths(
    resolved: &ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
    wired: &mut BTreeSet<(String, String)>,
) {
    match val {
        AttrVal::List { items, .. } => {
            for it in items {
                mark_attr_val_paths(resolved, ns, it, wired);
            }
        }
        AttrVal::Expr(Expr::Ref(r)) if r.field_path.fields.is_empty() && r.tag.is_none() => {
            mark_wired(resolved, ns, &r.field_path.path, wired);
        }
        AttrVal::Wildcard(ws) => {
            for (_, paths) in &ws.ops {
                for p in paths {
                    mark_wired(resolved, ns, p, wired);
                }
            }
        }
        _ => {}
    }
}

pub(super) fn mark_assumes_spec(
    resolved: &ResolvedCatalog,
    ns: &str,
    spec: &AssumesSpec,
    wired: &mut BTreeSet<(String, String)>,
) {
    match spec {
        AssumesSpec::List(paths) => {
            for p in paths {
                mark_wired(resolved, ns, p, wired);
            }
        }
        AssumesSpec::Wildcard(ws) => {
            for (_, paths) in &ws.ops {
                for p in paths {
                    mark_wired(resolved, ns, p, wired);
                }
            }
        }
    }
}

pub(super) fn mark_wired(
    resolved: &ResolvedCatalog,
    ns: &str,
    path: &Path,
    wired: &mut BTreeSet<(String, String)>,
) {
    if let Some((def_ns, def_name)) = resolved.resolve_item(ns, path) {
        wired.insert((def_ns, def_name));
    }
}

pub(super) fn extract_int_attr(attrs: &[AttrItem], key: &str) -> Option<i64> {
    attrs.iter().find_map(|item| match item {
        AttrItem::Named {
            key: AttrKey::Word(w),
            value: AttrVal::Expr(Expr::Literal(crate::syntax::ast::Literal::Int(s))),
        } if w == key => s.replace('_', "").parse::<i64>().ok(),
        _ => None,
    })
}

pub(super) fn check_assumes_attr_val(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    ctx: &str,
    value: &AttrVal,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let mut check_single = |val: &AttrVal| {
        if let AttrVal::Expr(Expr::Ref(r)) = val
            && r.tag.is_none()
            && r.field_path.fields.is_empty()
        {
            check_path_visible(resolved, ns, rel_path, span, ctx, &r.field_path.path, diags);
            check_path_kind_resolved(
                resolved,
                ns,
                rel_path,
                span,
                ctx,
                &r.field_path.path,
                SymbolKind::Assumption,
                "assumption",
                diags,
            );
        } else {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_ATTR_TYPE",
                    span,
                    format!("{ctx} `assumes` expects assumption path(s)"),
                ),
            ));
        }
    };
    match value {
        AttrVal::List {
            items,
            suffix: None,
        } => {
            for it in items {
                check_single(it);
            }
        }
        other => check_single(other),
    }
}
