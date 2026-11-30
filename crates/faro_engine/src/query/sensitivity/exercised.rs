//! Exact `E3`-grounded attribution of exercised runtime assumption hooks (`crash_model`,
//! `idempotent`, `commit_outcome`, and `auto_env` `inhibited_under`) per flow.

use std::collections::{BTreeMap, BTreeSet};

use crate::check::e0_resolve::{ResolvedCatalog, collect_flow_steps};
use crate::expand::ExpandedCatalog;
use crate::syntax::ast::{
    AttrItem, AttrKey, CompMemberKind, Effect, FlowDecl, PortBodyItem, PortClause, PortDecl,
    TopEntryKind,
};

use super::super::what_if::assumptions::collect_local_assumptions;
use super::WiredAssumptionSite;
use super::sites::{eval_assumes_spec, eval_attr_val_assumes};

pub(super) struct ExercisedRuntimeReport {
    pub exercised_sites: BTreeMap<String, BTreeSet<String>>,
    /// Assumptions declared on ≥ 1 flow (`flow_assumes` or pure `flow_entry_assumes`) where that
    /// flow's `E3` exploration consulted zero single-lift-effective hooks for that assumption.
    pub unmodeled_flow_asms: BTreeSet<String>,
}

struct EntryPortInfo {
    is_external: bool,
    has_env_clause: bool,
    has_non_empty_env: bool,
    body_assumes: BTreeSet<String>,
}

fn build_entry_port_info(
    resolved: &ResolvedCatalog,
    ns: &str,
    local_asms: &[String],
    port: &PortDecl,
) -> EntryPortInfo {
    let mut is_external = false;
    let mut has_env_clause = false;
    let mut has_non_empty_env = false;
    for clause in &port.tail.clauses {
        match clause {
            PortClause::Effects(effs) => {
                is_external |= effs.iter().any(|e| matches!(e, Effect::External(_)));
            }
            PortClause::Env(tags) => {
                has_env_clause = true;
                has_non_empty_env |= !tags.is_empty();
            }
            _ => {}
        }
    }
    let mut body_assumes = BTreeSet::new();
    if let Some(body) = &port.tail.body {
        for item in body {
            if let PortBodyItem::Assumes(spec) = item {
                body_assumes.extend(eval_assumes_spec(resolved, ns, local_asms, spec));
            }
        }
    }
    EntryPortInfo {
        is_external,
        has_env_clause,
        has_non_empty_env,
        body_assumes,
    }
}

fn collect_flow_level_assumptions(
    expanded: &ExpandedCatalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    flow: &FlowDecl,
    called_callee_ports: &BTreeSet<String>,
    entry_ports: &BTreeMap<String, EntryPortInfo>,
) -> (BTreeSet<String>, BTreeSet<String>) {
    let Some(cf) = expanded.catalog.files.get(ns) else {
        return (BTreeSet::new(), BTreeSet::new());
    };
    let local_asms = collect_local_assumptions(&cf.file);
    let mut active_asms = BTreeSet::new();
    if let Some(conc) = &flow.concurrency {
        for attr in conc {
            if let AttrItem::Named {
                key: AttrKey::Word(k),
                value,
            } = attr
                && k == "assumes"
            {
                active_asms.extend(eval_attr_val_assumes(resolved, ns, &local_asms, value));
            }
        }
    }

    let mut flow_level_asms = active_asms.clone();
    if let Some(ps) = resolved.resolve_port(ns, &flow.target) {
        let comp_fqn = format!("{}::{}", ps.ns, ps.comp);
        let ep_fqn = format!("{comp_fqn}.{}", ps.name);
        let is_reconcile_outbox = expanded
            .origins
            .get(&ep_fqn)
            .is_some_and(|o| o.library_rule == "std::patterns::reconcile_outbox");
        let is_macro_synth = expanded
            .origins
            .get(&comp_fqn)
            .or_else(|| expanded.origins.get(&ep_fqn))
            .is_some_and(|o| matches!(o.library_rule, "std::bus::message" | "std::http::webhook"));
        if !is_reconcile_outbox
            && !is_macro_synth
            && !called_callee_ports.contains(&ep_fqn)
            && let Some(ep_info) = entry_ports.get(&ep_fqn)
        {
            let is_ext_guard =
                ep_info.is_external && ep_info.has_env_clause && !ep_info.has_non_empty_env;
            if !is_ext_guard {
                flow_level_asms.extend(ep_info.body_assumes.iter().cloned());
            }
        }
    }
    (active_asms, flow_level_asms)
}

/// Attributes `E3`-recorded exercised `site_id`s (`flow_exercised_sites`) to each flow's active
/// assumptions and flags any flow-level assumption lacking an exercised single-lift-effective hook.
pub(super) fn collect_exercised_runtime_sites(
    expanded: &ExpandedCatalog,
    resolved: &ResolvedCatalog,
    catalog_wide_sites: &BTreeMap<String, Vec<WiredAssumptionSite>>,
    flow_exercised_sites: &BTreeMap<String, BTreeSet<String>>,
) -> ExercisedRuntimeReport {
    let mut flow_map: BTreeMap<String, (&str, &FlowDecl)> = BTreeMap::new();
    let mut called_callee_ports: BTreeSet<String> = BTreeSet::new();
    let mut entry_ports: BTreeMap<String, EntryPortInfo> = BTreeMap::new();

    for (ns, cf) in &expanded.catalog.files {
        let local_asms = collect_local_assumptions(&cf.file);
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Flow(fl) => {
                    flow_map.insert(format!("{ns}::{}", fl.name), (ns.as_str(), fl));
                    for step in collect_flow_steps(fl) {
                        if let Some(ps) = resolved.resolve_port(ns, &step.tail.callee) {
                            called_callee_ports
                                .insert(format!("{}::{}.{}", ps.ns, ps.comp, ps.name));
                        }
                    }
                }
                TopEntryKind::Component(comp) => {
                    for member in &comp.members {
                        let CompMemberKind::Port(port) = &member.kind else {
                            continue;
                        };
                        entry_ports.insert(
                            format!("{ns}::{}.{}", comp.name, port.name),
                            build_entry_port_info(resolved, ns, &local_asms, port),
                        );
                    }
                }
                _ => {}
            }
        }
    }

    let mut exercised_sites: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut unmodeled_flow_asms: BTreeSet<String> = BTreeSet::new();

    for (flow_fqn, &(ns, flow)) in &flow_map {
        let (active_asms, flow_level_asms) = collect_flow_level_assumptions(
            expanded,
            resolved,
            ns,
            flow,
            &called_callee_ports,
            &entry_ports,
        );
        let e3_sites = flow_exercised_sites.get(flow_fqn);
        for asm_fqn in flow_level_asms {
            let mut single_lift_exercised_in_flow = false;
            let out_set = exercised_sites.entry(asm_fqn.clone()).or_default();
            if active_asms.contains(&asm_fqn)
                && let Some(wired_list) = catalog_wide_sites.get(&asm_fqn)
            {
                for s in wired_list {
                    if s.runtime_e3_opt_out && e3_sites.is_some_and(|set| set.contains(&s.site_id))
                    {
                        out_set.insert(s.site_id.clone());
                        if s.single_lift_effective {
                            single_lift_exercised_in_flow = true;
                        }
                    }
                }
            }
            if !single_lift_exercised_in_flow {
                unmodeled_flow_asms.insert(asm_fqn);
            }
        }
    }

    ExercisedRuntimeReport {
        exercised_sites,
        unmodeled_flow_asms,
    }
}
