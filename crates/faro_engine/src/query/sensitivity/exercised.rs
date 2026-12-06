//! Exact `E3`-grounded attribution of exercised runtime relaxation hooks (`crash_model`,
//! `commit_outcome`, `isolation`, and `timer` `unless_relaxed_by`) per flow in `.faro` v0.2.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::syntax::ast::TopEntryKind;
use faro_syntax::syntax::ast_flow::FlowDecl;

use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e0_resolve::relaxations::resolve_effective_relaxations;
use crate::expand::ExpandedCatalog;

use super::WiredAssumptionSite;

pub(super) struct ExercisedRuntimeReport {
    pub(super) exercised_sites: BTreeMap<String, BTreeSet<String>>,
    pub(super) unmodeled_flow_asms: BTreeSet<String>,
}

fn collect_flow_effective_relaxations(
    expanded: &ExpandedCatalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    flow: &FlowDecl,
) -> BTreeSet<String> {
    let mut inherited = BTreeSet::new();
    if let Some(cf) = expanded.catalog.files.get(ns) {
        for e in &cf.file.entries {
            if let TopEntryKind::Relaxations(rel) = &e.kind {
                for r in &rel.entries {
                    inherited.insert((ns.to_owned(), r.name.clone()));
                }
            }
        }
    }
    if let Some(ps) = resolved.resolve_port(ns, &flow.target) {
        inherited.extend(resolve_effective_relaxations(
            &expanded.catalog,
            resolved,
            &ps.ns,
            &ps.relaxed_by_raw,
            None,
        ));
    }
    let conc_attrs = flow
        .concurrency
        .as_ref()
        .map_or(&[][..], |c| c.attrs.as_slice());
    resolve_effective_relaxations(&expanded.catalog, resolved, ns, conc_attrs, Some(inherited))
        .into_iter()
        .map(|(dns, dname)| format!("{dns}::{dname}"))
        .collect()
}

pub(super) fn collect_exercised_runtime_sites(
    expanded: &ExpandedCatalog,
    resolved: &ResolvedCatalog,
    catalog_wide_sites: &BTreeMap<String, Vec<WiredAssumptionSite>>,
    flow_exercised_sites: &BTreeMap<String, BTreeSet<String>>,
) -> ExercisedRuntimeReport {
    let mut exercised_sites: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut unmodeled_flow_asms: BTreeSet<String> = BTreeSet::new();

    for (ns, cf) in &expanded.catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Flow(flow) = &entry.kind else {
                continue;
            };
            let flow_fqn = format!("{ns}::{}", flow.name);
            let active_asms = collect_flow_effective_relaxations(expanded, resolved, ns, flow);
            let e3_sites = flow_exercised_sites.get(&flow_fqn);
            for asm_fqn in active_asms {
                let mut single_lift_exercised = false;
                let out_set = exercised_sites.entry(asm_fqn.clone()).or_default();
                if let Some(wired_list) = catalog_wide_sites.get(&asm_fqn) {
                    for s in wired_list {
                        if s.runtime_e3_opt_out
                            && e3_sites.is_some_and(|set| set.contains(&s.site_id))
                        {
                            out_set.insert(s.site_id.clone());
                            if s.single_lift_effective {
                                single_lift_exercised = true;
                            }
                        }
                    }
                }
                if !single_lift_exercised {
                    unmodeled_flow_asms.insert(asm_fqn);
                }
            }
        }
    }

    ExercisedRuntimeReport {
        exercised_sites,
        unmodeled_flow_asms,
    }
}
