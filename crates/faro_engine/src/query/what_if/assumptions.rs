//! Assumption matching, namespace resolution, unwired-warning filtering, and benchmark target discovery.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::diag::Diagnostic;
use crate::query::patch::PatchError;
use crate::syntax::ast::{AttrItem, AttrKey, AttrVal, Expr, FieldPath, Path, Ref, TopEntryKind};

use super::BenchTargets;
use super::lift::lift_assumptions;

pub(super) fn assumption_matches(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    path: &Path,
    targets: &BTreeSet<&str>,
) -> bool {
    if let Some((r_ns, r_name)) = resolved.resolve_item(ns, path) {
        let resolved_fqn = format!("{r_ns}::{r_name}");
        return targets.contains(resolved_fqn.as_str()) || targets.contains(r_name.as_str());
    }
    let full = path.segments.join("::");
    let local_fqn = if path.segments.len() == 1 {
        format!("{ns}::{full}")
    } else {
        full.clone()
    };
    targets.contains(full.as_str()) || targets.contains(local_fqn.as_str())
}

pub(super) fn simple_word_attr(word: &str) -> AttrVal {
    AttrVal::Expr(Expr::Ref(Ref {
        field_path: FieldPath {
            path: Path {
                segments: vec![word.to_owned()],
            },
            fields: Vec::new(),
        },
        tag: None,
    }))
}

pub(super) fn call_uses_lifted_assumption(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
    targets: &BTreeSet<&str>,
) -> bool {
    let AttrVal::Expr(Expr::Call { args, .. }) = val else {
        return false;
    };
    args.iter().any(|a| match a {
        AttrItem::Named {
            value: AttrVal::Expr(Expr::Ref(r)),
            ..
        } => assumption_matches(resolved, ns, &r.field_path.path, targets),
        AttrItem::Named {
            value: AttrVal::List { items, .. },
            ..
        } => items.iter().any(|it| match it {
            AttrVal::Expr(Expr::Ref(r)) => {
                assumption_matches(resolved, ns, &r.field_path.path, targets)
            }
            _ => false,
        }),
        _ => false,
    })
}

/// Collects declared assumption identifiers in `file` in deterministic source order.
pub fn collect_local_assumptions(file: &crate::syntax::ast::File) -> Vec<String> {
    let mut out = Vec::new();
    for entry in &file.entries {
        match &entry.kind {
            TopEntryKind::Assumptions(list) => {
                for a in list {
                    out.push(a.name.clone());
                }
            }
            TopEntryKind::Assumption(a) => out.push(a.name.clone()),
            _ => {}
        }
    }
    out
}

/// Collects all declared assumptions across `catalog` keyed by canonical `ns::name` FQN.
pub fn collect_all_assumptions(
    catalog: &Catalog,
) -> BTreeMap<String, (String, String, crate::syntax::ast::Visibility)> {
    let mut out = BTreeMap::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Assumptions(list) => {
                    for a in list {
                        let vis = a
                            .vis
                            .clone()
                            .or_else(|| entry.vis.clone())
                            .unwrap_or(crate::syntax::ast::Visibility::Internal);
                        out.insert(
                            format!("{ns}::{}", a.name),
                            (ns.clone(), a.name.clone(), vis),
                        );
                    }
                }
                TopEntryKind::Assumption(a) => {
                    let vis = a
                        .vis
                        .clone()
                        .or_else(|| entry.vis.clone())
                        .unwrap_or(crate::syntax::ast::Visibility::Internal);
                    out.insert(
                        format!("{ns}::{}", a.name),
                        (ns.clone(), a.name.clone(), vis),
                    );
                }
                _ => {}
            }
        }
    }
    out
}

pub(super) fn resolve_assumption_in_ns(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    all_asms: &BTreeMap<String, (String, String, crate::syntax::ast::Visibility)>,
    start_ns: &str,
    rest: &str,
    viewer_ns: Option<&str>,
) -> crate::query::ScopedLookup<String> {
    match crate::query::resolve_in_ns_scoped(resolved, start_ns, rest, viewer_ns) {
        crate::query::ScopedSymbolHit::Item {
            def_ns,
            def_name,
            req_viewers,
            via_cross_ns,
            ..
        } => {
            let fqn = format!("{def_ns}::{def_name}");
            match all_asms.get(&fqn) {
                Some((dns, _, def_vis))
                    if crate::query::all_viewers_visible(
                        def_vis,
                        dns,
                        &req_viewers,
                        viewer_ns,
                        via_cross_ns,
                    ) =>
                {
                    crate::query::ScopedLookup::Found(fqn)
                }
                _ => crate::query::ScopedLookup::Denied,
            }
        }
        crate::query::ScopedSymbolHit::NotBound
        | crate::query::ScopedSymbolHit::PeeledUnbound { .. } => {
            crate::query::ScopedLookup::NotBound
        }
        crate::query::ScopedSymbolHit::Namespace { .. }
        | crate::query::ScopedSymbolHit::MacroChild { .. }
        | crate::query::ScopedSymbolHit::Inaccessible => crate::query::ScopedLookup::Denied,
    }
}

pub(super) fn resolve_assumption_from_ns(
    catalog: &Catalog,
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    all_asms: &BTreeMap<String, (String, String, crate::syntax::ast::Visibility)>,
    from_ns: &str,
    raw: &str,
) -> Option<String> {
    if !raw.contains("::") {
        let local_fqn = format!("{from_ns}::{raw}");
        if all_asms.contains_key(&local_fqn) {
            return Some(local_fqn);
        }
        if let Some(sym) = resolved.symbols.get(from_ns).and_then(|t| t.get(raw)) {
            let fqn = format!("{}::{}", sym.def_ns, sym.def_name);
            if let Some((def_ns, _, def_vis)) = all_asms.get(&fqn)
                && crate::query::is_visible_to(def_vis, def_ns, from_ns)
            {
                return Some(fqn);
            }
        }
        return None;
    }

    let segs: Vec<&str> = raw.split("::").collect();

    // Explicit catalog namespace / `pub import` facade FQN first (so a namespace alias like
    // `import Other::App` cannot shadow catalog FQNs such as `App::Facade::A_pub`).
    for split in (1..segs.len()).rev() {
        let cand_ns = segs[..split].join("::");
        if catalog.files.contains_key(&cand_ns) {
            let rest = segs[split..].join("::");
            match resolve_assumption_in_ns(resolved, all_asms, &cand_ns, &rest, Some(from_ns)) {
                crate::query::ScopedLookup::Found(fqn) => return Some(fqn),
                crate::query::ScopedLookup::Denied => return None,
                crate::query::ScopedLookup::NotBound => {}
            }
        }
    }

    if segs.len() > 1
        && resolved
            .ns_aliases
            .get(from_ns)
            .is_some_and(|m| m.contains_key(segs[0]))
    {
        return match resolve_assumption_in_ns(resolved, all_asms, from_ns, raw, Some(from_ns)) {
            crate::query::ScopedLookup::Found(fqn) => Some(fqn),
            crate::query::ScopedLookup::Denied | crate::query::ScopedLookup::NotBound => None,
        };
    }

    None
}

pub(super) fn resolve_assumption_targets(
    catalog: &Catalog,
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    default_ns: Option<&str>,
    raw_names: &[String],
) -> Result<BTreeSet<String>, Vec<PatchError>> {
    let all_asms = collect_all_assumptions(catalog);
    let mut resolved_fqns = BTreeSet::new();
    let mut errors = Vec::new();

    for (idx, raw) in raw_names.iter().enumerate() {
        let mut matched = Vec::new();
        if let Some((def_ns, _, def_vis)) = all_asms.get(raw) {
            if default_ns
                .is_none_or(|from_ns| crate::query::is_visible_to(def_vis, def_ns, from_ns))
            {
                matched.push(raw.clone());
            }
        } else if let Some(from_ns) = default_ns {
            if let Some(fqn) =
                resolve_assumption_from_ns(catalog, resolved, &all_asms, from_ns, raw)
            {
                matched.push(fqn);
            }
        } else if !raw.contains("::") {
            for (fqn, (_, name, _)) in &all_asms {
                if name == raw {
                    matched.push(fqn.clone());
                }
            }
        } else {
            // `default_ns: None` with `::`: resolve ONLY via canonical defining-namespace FQNs
            // (handled above) or `pub` re-export / `NamespaceAlias` facades.
            let segs: Vec<&str> = raw.split("::").collect();
            for split in (1..segs.len()).rev() {
                let cand_ns = segs[..split].join("::");
                if catalog.files.contains_key(&cand_ns) {
                    let rest = segs[split..].join("::");
                    match resolve_assumption_in_ns(resolved, &all_asms, &cand_ns, &rest, None) {
                        crate::query::ScopedLookup::Found(fqn) => {
                            matched.push(fqn);
                            break;
                        }
                        crate::query::ScopedLookup::Denied => break,
                        crate::query::ScopedLookup::NotBound => {}
                    }
                }
            }
        }
        if matched.is_empty() {
            let visible_asms = all_asms.iter().filter_map(|(fqn, (def_ns, _, def_vis))| {
                default_ns
                    .is_none_or(|from_ns| crate::query::is_visible_to(def_vis, def_ns, from_ns))
                    .then_some(fqn.as_str())
            });
            let nearest = crate::query::nearest_candidates(raw, visible_asms, 3);
            errors.push(PatchError {
                code: "E_UNKNOWN_ID",
                op_index: idx,
                target: raw.clone(),
                message: format!("unknown assumption `{raw}`"),
                callsite: None,
                nearest,
            });
        } else {
            resolved_fqns.extend(matched);
        }
    }

    if errors.is_empty() {
        Ok(resolved_fqns)
    } else {
        Err(errors)
    }
}

/// Suppresses synthetic `W_ASSUMPTION_UNWIRED` diagnostics for assumptions explicitly lifted.
pub fn filter_lifted_unwired_warnings(
    diags: Vec<(String, Diagnostic)>,
    lifted_fqns: &BTreeSet<String>,
) -> Vec<(String, Diagnostic)> {
    if lifted_fqns.is_empty() {
        return diags;
    }
    diags
        .into_iter()
        .filter(|(_, d)| {
            if d.code != "W_ASSUMPTION_UNWIRED" {
                return true;
            }
            !lifted_fqns
                .iter()
                .any(|fqn| d.message.contains(&format!("`{fqn}`")))
        })
        .collect()
}

/// Returns a cloned [`Catalog`] with the named assumptions lifted to pessimistic defaults,
/// along with the canonical set of resolved assumption FQNs that were lifted.
///
/// # Errors
/// Returns `Vec<PatchError>` (`E_UNKNOWN_ID` / `E_VISIBILITY_VIOLATION`) if any assumption
/// name cannot be resolved or is inaccessible from `default_ns`.
pub fn lift_catalog_assumptions(
    catalog: &Catalog,
    default_ns: Option<&str>,
    to_lift: &[String],
) -> Result<(Catalog, BTreeSet<String>), Vec<PatchError>> {
    let mut lifted = catalog.clone();
    if to_lift.is_empty() {
        return Ok((lifted, BTreeSet::new()));
    }
    let (resolved_fqns, _) = lift_assumptions(&mut lifted, default_ns, to_lift)?;
    Ok((lifted, resolved_fqns))
}

/// Deterministically discovers catalog-agnostic targets for §4.3 latency benchmarking.
///
/// Finds a sample port for `faro_slice`, a 1-op impact edit, 3 valid non-destructive parallel
/// variants, and all assumptions opting out of pessimistic `crash_model` / `commit_outcome` defaults.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn discover_bench_targets(catalog: &Catalog) -> BenchTargets {
    let resolved = crate::check::e0_resolve::resolve_catalog(catalog);
    let mut first_pub_port: Option<(String, String)> = None;
    let mut first_any_port: Option<(String, String)> = None;
    let mut first_any_item: Option<(String, String)> = None;
    let mut opt_out_assumptions: BTreeSet<String> = BTreeSet::new();

    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Component(comp) => {
                    if first_any_item.is_none() {
                        first_any_item = Some((ns.clone(), format!("{ns}::{}", comp.name)));
                    }
                    let comp_pub = matches!(entry.vis, Some(crate::syntax::ast::Visibility::Pub));
                    for member in &comp.members {
                        if let crate::syntax::ast::CompMemberKind::Port(port) = &member.kind {
                            let port_fqn = format!("{ns}::{}.{}", comp.name, port.name);
                            if first_any_port.is_none() {
                                first_any_port = Some((ns.clone(), port_fqn.clone()));
                            }
                            let port_pub = comp_pub
                                && matches!(member.vis, Some(crate::syntax::ast::Visibility::Pub));
                            if port_pub && first_pub_port.is_none() {
                                first_pub_port = Some((ns.clone(), port_fqn));
                            }
                        }
                    }
                }
                TopEntryKind::Flow(flow) => {
                    if first_any_item.is_none() {
                        first_any_item = Some((ns.clone(), format!("{ns}::{}", flow.name)));
                    }
                    if let Some(attrs) = &flow.concurrency {
                        for attr in attrs {
                            if let AttrItem::Named {
                                key: AttrKey::Word(k),
                                value,
                            } = attr
                                && k == "crash_model"
                            {
                                collect_call_assumptions(
                                    &resolved,
                                    ns,
                                    value,
                                    &mut opt_out_assumptions,
                                );
                            }
                        }
                    }
                }
                TopEntryKind::Datastore(ds) => {
                    for attr in &ds.attrs {
                        if let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value,
                        } = attr
                            && k == "commit_outcome"
                        {
                            collect_call_assumptions(
                                &resolved,
                                ns,
                                value,
                                &mut opt_out_assumptions,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let chosen_port = first_pub_port.or(first_any_port);
    let chosen_edit = chosen_port.clone().or(first_any_item);
    let (default_ns, impact_op, parallel_variants) = if let Some((ns, target)) = chosen_edit {
        let impact = format!("set {target}.description = Bench impact probe");
        let mut variants = BTreeMap::new();
        variants.insert(
            "v1_desc".to_owned(),
            vec![format!(
                "set {target}.description = Bench parallel variant 1"
            )],
        );
        variants.insert(
            "v2_desc".to_owned(),
            vec![format!(
                "set {target}.description = Bench parallel variant 2"
            )],
        );
        variants.insert(
            "v3_desc".to_owned(),
            vec![format!(
                "set {target}.description = Bench parallel variant 3"
            )],
        );
        (Some(ns), Some(impact), variants)
    } else {
        let mut variants = BTreeMap::new();
        variants.insert("v1_noop".to_owned(), Vec::new());
        variants.insert("v2_noop".to_owned(), Vec::new());
        variants.insert("v3_noop".to_owned(), Vec::new());
        (None, None, variants)
    };

    BenchTargets {
        default_ns,
        sample_port: chosen_port.map(|(_, fqn)| fqn),
        impact_op,
        parallel_variants,
        default_opt_out_assumptions: opt_out_assumptions.into_iter().collect(),
    }
}

pub(super) fn collect_call_assumptions(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
    out: &mut BTreeSet<String>,
) {
    let AttrVal::Expr(Expr::Call { args, .. }) = val else {
        return;
    };
    let mut record = |path: &Path| {
        let fqn = resolved.resolve_item(ns, path).map_or_else(
            || {
                if path.segments.len() == 1 {
                    format!("{ns}::{}", path.segments[0])
                } else {
                    path.segments.join("::")
                }
            },
            |(r_ns, r_name)| format!("{r_ns}::{r_name}"),
        );
        out.insert(fqn);
    };
    for arg in args {
        match arg {
            AttrItem::Named {
                key: AttrKey::Word(k),
                value: AttrVal::Expr(Expr::Ref(r)),
            } if k == "assumes" => record(&r.field_path.path),
            AttrItem::Named {
                key: AttrKey::Word(k),
                value: AttrVal::List { items, .. },
            } if k == "assumes" => {
                for item in items {
                    if let AttrVal::Expr(Expr::Ref(r)) = item {
                        record(&r.field_path.path);
                    }
                }
            }
            _ => {}
        }
    }
}
