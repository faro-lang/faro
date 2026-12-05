//! Relaxation matching, namespace resolution, unwired-warning filtering, and benchmark target
//! discovery for `.faro` v0.2.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::Diagnostic;
use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, CompMemberKind, Expr, FieldPath, File, Path, TopEntryKind,
    Visibility,
};

use crate::catalog::Catalog;
use crate::check::e0_resolve::{ResolvedCatalog, SymbolKind};
use crate::query::nearest_candidates;
use crate::query::patch::PatchError;
use crate::query::scoped::{
    ScopedLookup, ScopedSymbolHit, all_viewers_visible, is_visible_to, resolve_in_ns_scoped,
};

use super::BenchTargets;
use super::lift::lift_assumptions;

pub(super) fn assumption_matches(
    resolved: &ResolvedCatalog,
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
    AttrVal::Expr(Expr::FieldPath(FieldPath {
        path: Path {
            segments: vec![word.to_owned()],
        },
        fields: Vec::new(),
    }))
}

pub(super) fn call_uses_lifted_assumption(
    resolved: &ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
    targets: &BTreeSet<&str>,
) -> bool {
    let AttrVal::Expr(Expr::Call { args, .. }) = val else {
        return false;
    };
    args.iter().any(|a| match a {
        AttrItem::Named { value, .. } | AttrItem::Positional(value) => {
            attr_val_uses_lifted(resolved, ns, value, targets)
        }
    })
}

pub(super) fn attr_val_uses_lifted(
    resolved: &ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
    targets: &BTreeSet<&str>,
) -> bool {
    match val {
        AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => {
            assumption_matches(resolved, ns, &fp.path, targets)
        }
        AttrVal::Spread(fp) if fp.fields.is_empty() && fp.path.segments.as_slice() == ["local"] => {
            resolved.symbols.get(ns).is_some_and(|syms| {
                syms.iter().any(|(name, sym)| {
                    sym.kind == SymbolKind::Relaxation
                        && sym.def_ns == ns
                        && (targets.contains(format!("{ns}::{name}").as_str())
                            || targets.contains(name.as_str()))
                })
            })
        }
        AttrVal::List { items, .. } => items
            .iter()
            .any(|it| attr_val_uses_lifted(resolved, ns, it, targets)),
        _ => false,
    }
}

/// Collects declared relaxation identifiers in `file` in deterministic source order.
#[must_use]
pub fn collect_local_assumptions(file: &File) -> Vec<String> {
    let mut out = Vec::new();
    for entry in &file.entries {
        if let TopEntryKind::Relaxations(rel) = &entry.kind {
            for r in &rel.entries {
                out.push(r.name.clone());
            }
        }
    }
    out
}

/// Collects all declared relaxations across `catalog` keyed by canonical `ns::name` FQN.
#[must_use]
pub fn collect_all_assumptions(
    catalog: &Catalog,
) -> BTreeMap<String, (String, String, Visibility)> {
    let mut out = BTreeMap::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Relaxations(rel) = &entry.kind {
                for r in &rel.entries {
                    let vis = r.vis.clone().unwrap_or(Visibility::Internal);
                    out.insert(
                        format!("{ns}::{}", r.name),
                        (ns.clone(), r.name.clone(), vis),
                    );
                }
            }
        }
    }
    out
}

fn resolve_assumption_in_ns(
    resolved: &ResolvedCatalog,
    all_asms: &BTreeMap<String, (String, String, Visibility)>,
    start_ns: &str,
    rest: &str,
    viewer_ns: Option<&str>,
) -> ScopedLookup<String> {
    match resolve_in_ns_scoped(resolved, start_ns, rest, viewer_ns) {
        ScopedSymbolHit::Item {
            def_ns,
            def_name,
            req_viewers,
            via_cross_ns,
            ..
        } => {
            let fqn = format!("{def_ns}::{def_name}");
            match all_asms.get(&fqn) {
                Some((dns, _, def_vis))
                    if all_viewers_visible(def_vis, dns, &req_viewers, viewer_ns, via_cross_ns) =>
                {
                    ScopedLookup::Found(fqn)
                }
                _ => ScopedLookup::Denied,
            }
        }
        ScopedSymbolHit::NotBound | ScopedSymbolHit::PeeledUnbound { .. } => ScopedLookup::NotBound,
        ScopedSymbolHit::Namespace { .. }
        | ScopedSymbolHit::MacroChild { .. }
        | ScopedSymbolHit::Inaccessible => ScopedLookup::Denied,
    }
}

fn resolve_assumption_from_ns(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    all_asms: &BTreeMap<String, (String, String, Visibility)>,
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
                && is_visible_to(def_vis, def_ns, from_ns)
            {
                return Some(fqn);
            }
        }
        return None;
    }

    let segs: Vec<&str> = raw.split("::").collect();
    for split in (1..segs.len()).rev() {
        let cand_ns = segs[..split].join("::");
        if catalog.files.contains_key(&cand_ns) {
            let rest = segs[split..].join("::");
            match resolve_assumption_in_ns(resolved, all_asms, &cand_ns, &rest, Some(from_ns)) {
                ScopedLookup::Found(fqn) => return Some(fqn),
                ScopedLookup::Denied => return None,
                ScopedLookup::NotBound => {}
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
            ScopedLookup::Found(fqn) => Some(fqn),
            ScopedLookup::Denied | ScopedLookup::NotBound => None,
        };
    }
    None
}

pub(super) fn resolve_assumption_targets(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
    raw_names: &[String],
) -> Result<BTreeSet<String>, Vec<PatchError>> {
    let all_asms = collect_all_assumptions(catalog);
    let mut resolved_fqns = BTreeSet::new();
    let mut errors = Vec::new();

    for (idx, raw) in raw_names.iter().enumerate() {
        let mut matched = Vec::new();
        if let Some((def_ns, _, def_vis)) = all_asms.get(raw) {
            if default_ns.is_none_or(|from_ns| is_visible_to(def_vis, def_ns, from_ns)) {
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
            let segs: Vec<&str> = raw.split("::").collect();
            for split in (1..segs.len()).rev() {
                let cand_ns = segs[..split].join("::");
                if catalog.files.contains_key(&cand_ns) {
                    let rest = segs[split..].join("::");
                    match resolve_assumption_in_ns(resolved, &all_asms, &cand_ns, &rest, None) {
                        ScopedLookup::Found(fqn) => {
                            matched.push(fqn);
                            break;
                        }
                        ScopedLookup::Denied => break,
                        ScopedLookup::NotBound => {}
                    }
                }
            }
        }
        if matched.is_empty() {
            let visible_asms = all_asms.iter().filter_map(|(fqn, (def_ns, _, def_vis))| {
                default_ns
                    .is_none_or(|from_ns| is_visible_to(def_vis, def_ns, from_ns))
                    .then_some(fqn.as_str())
            });
            let nearest = nearest_candidates(raw, visible_asms, 3);
            errors.push(PatchError {
                code: "E_UNKNOWN_ID",
                op_index: idx,
                target: raw.clone(),
                message: format!("unknown relaxation `{raw}`"),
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

/// Suppresses synthetic `W_ASSUMPTION_UNWIRED` diagnostics for relaxations explicitly lifted.
#[must_use]
pub fn filter_lifted_unwired_warnings(
    diags: Vec<(String, Diagnostic)>,
    lifted_fqns: &BTreeSet<String>,
) -> Vec<(String, Diagnostic)> {
    if lifted_fqns.is_empty() {
        return diags;
    }
    let lifted_short: BTreeSet<&str> = lifted_fqns
        .iter()
        .filter_map(|fqn| fqn.rsplit_once("::").map(|(_, name)| name))
        .collect();
    diags
        .into_iter()
        .filter(|(_, d)| {
            if d.code != "W_ASSUMPTION_UNWIRED" {
                return true;
            }
            !lifted_fqns.iter().any(|fqn| d.message.contains(fqn))
                && !lifted_short
                    .iter()
                    .any(|name| d.message.contains(&format!("`{name}`")))
        })
        .collect()
}

/// Clones `catalog` and lifts `raw_names` relaxations, returning the modified catalog.
///
/// # Errors
///
/// Returns [`PatchError`] if any relaxation name in `raw_names` does not exist or is invisible.
pub fn lift_catalog_assumptions(
    catalog: &Catalog,
    default_ns: Option<&str>,
    raw_names: &[String],
) -> Result<(Catalog, BTreeSet<String>), Vec<PatchError>> {
    let mut cloned = catalog.clone();
    let (lifted, collateral) = lift_assumptions(&mut cloned, default_ns, raw_names)?;
    let mut all = lifted;
    all.extend(collateral);
    Ok((cloned, all))
}

/// Discovers catalog-agnostic benchmark targets from a `v0.2` [`Catalog`].
#[must_use]
pub fn discover_bench_targets(catalog: &Catalog) -> BenchTargets {
    let mut out = BenchTargets::default();
    let resolved = crate::check::e0_resolve::resolve_catalog(catalog);

    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            if out.sample_port.is_none()
                && let TopEntryKind::Component(c) = &entry.kind
                && let Some(port) = c.members.iter().find_map(|m| match &m.kind {
                    CompMemberKind::Port(p) => Some(p),
                    _ => None,
                })
            {
                out.default_ns = Some(ns.clone());
                out.sample_port = Some(format!("{ns}::{}.{}", c.name, port.name));
                out.impact_op = Some(format!(
                    "set {}.{}.description = Bench probe",
                    c.name, port.name
                ));
            }
            if let TopEntryKind::Datastore(_) = &entry.kind {
                for attr in &entry.bracket_attrs {
                    if let AttrItem::Named {
                        key: AttrKey::Word(k),
                        value: AttrVal::Expr(Expr::Call { args, .. }),
                    } = attr
                        && k == "commit_outcome"
                    {
                        for arg in args {
                            let (AttrItem::Positional(v) | AttrItem::Named { value: v, .. }) = arg;
                            if let AttrVal::Expr(Expr::FieldPath(fp)) = v
                                && fp.fields.is_empty()
                                && let Some((dns, dname)) = resolved.resolve_item(ns, &fp.path)
                            {
                                let fqn = format!("{dns}::{dname}");
                                if !out.default_opt_out_assumptions.contains(&fqn) {
                                    out.default_opt_out_assumptions.push(fqn);
                                }
                            }
                        }
                    }
                }
            }
            if let TopEntryKind::Flow(fl) = &entry.kind {
                if let Some(conc) = &fl.concurrency {
                    for attr in &conc.attrs {
                        if let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value: AttrVal::Expr(Expr::Call { args, .. }),
                        } = attr
                            && k == "crash_model"
                        {
                            for arg in args {
                                let (AttrItem::Positional(v) | AttrItem::Named { value: v, .. }) =
                                    arg;
                                if let AttrVal::Expr(Expr::FieldPath(fp)) = v
                                    && fp.fields.is_empty()
                                    && let Some((dns, dname)) = resolved.resolve_item(ns, &fp.path)
                                {
                                    let fqn = format!("{dns}::{dname}");
                                    if !out.default_opt_out_assumptions.contains(&fqn) {
                                        out.default_opt_out_assumptions.push(fqn);
                                    }
                                }
                            }
                        }
                    }
                }
                if out.parallel_variants.is_empty() {
                    for (idx, tag) in ["v1", "v2", "v3"].iter().enumerate() {
                        out.parallel_variants.insert(
                            (*tag).to_owned(),
                            vec![format!(
                                "set {ns}::{}.description = Parallel probe {idx}",
                                fl.name
                            )],
                        );
                    }
                }
            }
        }
    }
    out.default_opt_out_assumptions.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::e0_resolve::resolve_catalog;
    use crate::expand_catalog;

    const NS_A: &str = "\
faro 0.2
namespace App::A
relaxations {
  pub r_pub: \"Public.\"
  r_priv: \"Private.\"
}
pub component a { pub port p() }
";
    const NS_B: &str = "\
faro 0.2
namespace App::B
import App::A as A
import App::A::{r_pub}
relaxations {
  pub r_local: \"Local.\"
}
pub component b { pub port q() }
";

    #[test]
    fn resolve_assumption_targets_covers_scoped_alias_import_bare_and_errors() {
        let cat = Catalog::from_sources("asm_t", &[("app/a.faro", NS_A), ("app/b.faro", NS_B)]);
        let exp = expand_catalog(&cat);
        let res = resolve_catalog(&exp.catalog);

        // Qualified, local, aliased from App::B.
        let ok = resolve_assumption_targets(
            &cat,
            &res,
            Some("App::B"),
            &[
                "App::A::r_pub".to_owned(),
                "r_local".to_owned(),
                "A::r_pub".to_owned(),
            ],
        )
        .expect("visible relaxations resolve");
        assert!(ok.contains("App::A::r_pub"));
        assert!(ok.contains("App::B::r_local"));

        // Private foreign relaxation denied from App::B.
        assert!(
            resolve_assumption_targets(
                &cat,
                &res,
                Some("App::B"),
                &[
                    "App::A::r_priv".to_owned(),
                    "A::r_priv".to_owned(),
                    "unknown_r".to_owned()
                ],
            )
            .is_err()
        );

        // No default_ns: bare name + qualified + unknown.
        let ok_none = resolve_assumption_targets(
            &cat,
            &res,
            None,
            &["r_pub".to_owned(), "App::B::r_local".to_owned()],
        )
        .expect("bare & qualified");
        assert!(ok_none.contains("App::A::r_pub"));
        assert!(
            resolve_assumption_targets(&cat, &res, None, &["App::A::nope".to_owned()]).is_err()
        );

        // `assumption_matches` fallback for unresolved paths + `call_uses_lifted_assumption` with list.
        let targets: BTreeSet<&str> = ["App::A::r_unres", "r_bare"].into_iter().collect();
        assert!(assumption_matches(
            &res,
            "App::A",
            &Path {
                segments: vec!["r_unres".to_owned()]
            },
            &targets
        ));
        let call_val = AttrVal::Expr(Expr::Call {
            callee: FieldPath {
                path: Path {
                    segments: vec!["snapshot".to_owned()],
                },
                fields: Vec::new(),
            },
            args: vec![AttrItem::Named {
                key: AttrKey::Word("relaxed_by".to_owned()),
                value: AttrVal::List {
                    items: vec![simple_word_attr("r_bare")],
                    fat_arrow: None,
                },
            }],
        });
        assert!(call_uses_lifted_assumption(
            &res, "App::A", &call_val, &targets
        ));
    }
}
