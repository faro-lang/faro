//! `relaxations`, `[...local, ...]`, `without_relaxations`, DRY flow inheritance, and
//! `W_ASSUMPTION_UNWIRED` verification for `v0.2` `E0` (`03` §3.3).

use std::collections::BTreeSet;

use faro_syntax::diag::{Diagnostic, Severity, Span};
use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, CompMemberKind, Expr, MachineMember, MachineTail, Path,
    TopEntryKind,
};

use crate::catalog::Catalog;
use crate::expand::patterns::find_named;

use super::visibility_helpers::{check_path_kind_resolved, check_path_visible};
use super::{ResolvedCatalog, SymbolKind};

/// Resolves the effective set of `(def_ns, def_name)` relaxations for a `relaxed_by` /
/// `without_relaxations` attribute list in `ns`, supporting `[...local, ...]` spreads.
#[must_use]
pub fn resolve_effective_relaxations(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    attrs: &[AttrItem],
    inherit_default: Option<BTreeSet<(String, String)>>,
) -> BTreeSet<(String, String)> {
    let set = find_named(attrs, "relaxed_by").map_or_else(
        || inherit_default.unwrap_or_default(),
        |val| expand_relax_attr_val(catalog, resolved, ns, val),
    );

    let exclusions = find_named(attrs, "without_relaxations")
        .map(|v| expand_relax_attr_val(catalog, resolved, ns, v))
        .unwrap_or_default();
    exclude(set, &exclusions)
}

/// Apply exclusions last, independently of the source of each grant.
pub(crate) fn exclude<'a, T: Ord + 'a>(
    mut set: BTreeSet<T>,
    excluded: impl IntoIterator<Item = &'a T>,
) -> BTreeSet<T> {
    for item in excluded {
        set.remove(item);
    }
    set
}

fn collect_local_relaxations(catalog: &Catalog, ns: &str) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    if let Some(cf) = catalog.files.get(ns) {
        for entry in &cf.file.entries {
            if let TopEntryKind::Relaxations(rel) = &entry.kind {
                for item in &rel.entries {
                    out.insert((ns.to_owned(), item.name.clone()));
                }
            }
        }
    }
    out
}

fn expand_relax_attr_val(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    match val {
        AttrVal::List { items, .. } => {
            for item in items {
                out.extend(expand_relax_attr_val(catalog, resolved, ns, item));
            }
        }
        AttrVal::Spread(fp) if fp.fields.is_empty() && fp.path.segments.as_slice() == ["local"] => {
            out.extend(collect_local_relaxations(catalog, ns));
        }
        AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => {
            if let Some((def_ns, def_name)) = resolved.resolve_item(ns, &fp.path) {
                out.insert((def_ns, def_name));
            }
        }
        _ => {}
    }
    out
}

/// Validates all `relaxed_by` / `unless_relaxed_by` / `without_relaxations` references and emits
/// `W_ASSUMPTION_UNWIRED` for any declared relaxation never wired to a semantic hook.
#[allow(clippy::too_many_lines)]
pub fn check_wired_relaxations(catalog: &Catalog, resolved: &mut ResolvedCatalog) {
    let mut wired: BTreeSet<(String, String)> = BTreeSet::new();
    let mut new_diags: Vec<(String, Diagnostic)> = Vec::new();

    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Datastore(ds) => {
                    check_and_wire_attrs(
                        catalog,
                        resolved,
                        ns,
                        &cf.rel_path,
                        entry.span,
                        &format!("datastore `{}`", ds.name),
                        &entry.bracket_attrs,
                        &mut wired,
                        &mut new_diags,
                    );
                }
                TopEntryKind::Source(src) => {
                    check_and_wire_attrs(
                        catalog,
                        resolved,
                        ns,
                        &cf.rel_path,
                        entry.span,
                        &format!("source `{}`", src.name),
                        &entry.bracket_attrs,
                        &mut wired,
                        &mut new_diags,
                    );
                }
                TopEntryKind::Machine(mc) => {
                    check_machine_relaxations(
                        catalog,
                        resolved,
                        ns,
                        &cf.rel_path,
                        &mc.name,
                        &mc.tail,
                        &mut wired,
                        &mut new_diags,
                    );
                }
                TopEntryKind::Component(comp) => {
                    for member in &comp.members {
                        match &member.kind {
                            CompMemberKind::Machine(mc) => {
                                check_machine_relaxations(
                                    catalog,
                                    resolved,
                                    ns,
                                    &cf.rel_path,
                                    &format!("{}.{}", comp.name, mc.name),
                                    &mc.tail,
                                    &mut wired,
                                    &mut new_diags,
                                );
                            }
                            CompMemberKind::Port(port) => {
                                check_and_wire_attrs(
                                    catalog,
                                    resolved,
                                    ns,
                                    &cf.rel_path,
                                    member.span,
                                    &format!("port `{}.{}`", comp.name, port.name),
                                    &member.bracket_attrs,
                                    &mut wired,
                                    &mut new_diags,
                                );
                            }
                            CompMemberKind::Macro(_) => {}
                        }
                    }
                }
                TopEntryKind::Flow(flow) => {
                    let conc_attrs = flow
                        .concurrency
                        .as_ref()
                        .map_or(&[][..], |c| c.attrs.as_slice());
                    // Explicit hook checks (`crash_model`, `liveness`, `relaxed_by`, `without_relaxations`).
                    check_and_wire_attrs(
                        catalog,
                        resolved,
                        ns,
                        &cf.rel_path,
                        entry.span,
                        &format!("flow `{}`", flow.name),
                        conc_attrs,
                        &mut wired,
                        &mut new_diags,
                    );
                    // DRY flow inheritance (`03` §3.3): when `relaxed_by` is omitted on `concurrency`,
                    // inherit `[...local, ...<target_port>.relaxed_by]` (excluding `without_relaxations`).
                    if find_named(conc_attrs, "relaxed_by").is_none() {
                        let mut inherited = collect_local_relaxations(catalog, ns);
                        if let Some(target_port) = resolved.resolve_port(ns, &flow.target) {
                            inherited.extend(resolve_effective_relaxations(
                                catalog,
                                resolved,
                                &target_port.ns,
                                &target_port.relaxed_by_raw,
                                None,
                            ));
                        }
                        if let Some(without) = find_named(conc_attrs, "without_relaxations") {
                            for excluded in expand_relax_attr_val(catalog, resolved, ns, without) {
                                inherited.remove(&excluded);
                            }
                        }
                        // Note: DRY flow inheritance keeps flow-level relaxation availability
                        // without spuriously hiding truly unused local relaxations if no hook
                        // references them; explicit hooks mark `wired`.
                        let _ = inherited;
                    }
                }
                _ => {}
            }
        }
    }

    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Relaxations(rel) = &entry.kind else {
                continue;
            };
            for item in &rel.entries {
                if !wired.contains(&(ns.clone(), item.name.clone())) {
                    new_diags.push((
                        cf.rel_path.clone(),
                        Diagnostic {
                            code: "W_ASSUMPTION_UNWIRED",
                            severity: Severity::Warning,
                            span: item.span,
                            message: format!(
                                "relaxation `{ns}::{}` is declared but not wired to any semantic hook",
                                item.name
                            ),
                        },
                    ));
                }
            }
        }
    }

    resolved.diagnostics.extend(new_diags);
}

#[allow(clippy::too_many_arguments)]
fn check_machine_relaxations(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    machine_label: &str,
    tail: &MachineTail,
    wired: &mut BTreeSet<(String, String)>,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    if let MachineTail::Inline { members, .. } = tail {
        for mm in members {
            if let MachineMember::Transition(tr) = mm {
                check_and_wire_attrs(
                    catalog,
                    resolved,
                    ns,
                    rel_path,
                    tr.span,
                    &format!("machine `{machine_label}` transition"),
                    &tr.bracket_attrs,
                    wired,
                    diags,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_and_wire_attrs(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    ctx: &str,
    attrs: &[AttrItem],
    wired: &mut BTreeSet<(String, String)>,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let mut local_wired = BTreeSet::new();
    let mut local_excluded = BTreeSet::new();
    for item in attrs {
        let val = match item {
            AttrItem::Named { key, value } => {
                if let AttrKey::Word(w) = key
                    && matches!(
                        w.as_str(),
                        "relaxed_by" | "unless_relaxed_by" | "without_relaxations"
                    )
                {
                    let target_set = if w == "without_relaxations" {
                        &mut local_excluded
                    } else {
                        &mut local_wired
                    };
                    validate_relax_attr_val(
                        catalog, resolved, ns, rel_path, span, ctx, w, value, target_set, diags,
                    );
                }
                value
            }
            AttrItem::Positional(value) => value,
        };
        if let AttrVal::Expr(Expr::Call { args, .. }) = val {
            check_and_wire_attrs(
                catalog, resolved, ns, rel_path, span, ctx, args, wired, diags,
            );
        }
    }
    for ex in &local_excluded {
        local_wired.remove(ex);
    }
    wired.extend(local_wired);
}

#[allow(clippy::too_many_arguments)]
fn validate_relax_attr_val(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    ctx: &str,
    attr_name: &str,
    val: &AttrVal,
    target_set: &mut BTreeSet<(String, String)>,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    match val {
        AttrVal::List { items, .. } => {
            for it in items {
                validate_relax_attr_val(
                    catalog, resolved, ns, rel_path, span, ctx, attr_name, it, target_set, diags,
                );
            }
        }
        AttrVal::Spread(fp) => {
            if fp.fields.is_empty() && fp.path.segments.as_slice() == ["local"] {
                target_set.extend(collect_local_relaxations(catalog, ns));
            } else {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_ATTR_TYPE",
                        span,
                        format!("{ctx} `{attr_name}` only supports `...local` spread"),
                    ),
                ));
            }
        }
        AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => {
            check_single_relax_path(
                resolved, ns, rel_path, span, ctx, &fp.path, target_set, diags,
            );
        }
        _ => {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_ATTR_TYPE",
                    span,
                    format!("{ctx} `{attr_name}` expects relaxation path(s)"),
                ),
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_single_relax_path(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    ctx: &str,
    path: &Path,
    target_set: &mut BTreeSet<(String, String)>,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    check_path_visible(resolved, ns, rel_path, span, ctx, path, diags);
    check_path_kind_resolved(
        resolved,
        ns,
        rel_path,
        span,
        ctx,
        path,
        SymbolKind::Relaxation,
        "relaxation",
        diags,
    );
    if let Some((def_ns, def_name)) = resolved.resolve_item(ns, path) {
        target_set.insert((def_ns, def_name));
    }
}
