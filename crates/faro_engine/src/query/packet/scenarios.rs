//! Deterministic `E3` BFS and trusted-contract scenario extraction for `v0.2` `faro_packet`.

use std::collections::BTreeMap;

use faro_syntax::syntax::ast::{CompMemberKind, SchemaMemberKind, TopEntryKind};

use crate::catalog::Catalog;
use crate::check::e0_resolve;
use crate::check::e2_interval;
use crate::check::e3::explore::explore_model;
use crate::check::e3::explore::scenarios::{
    ScenarioCategory, ScenarioOrigin, collect_flow_scenarios_scoped_with_options,
};
use crate::check::e3::{ProofOptions, VerdictStatus, model};
use crate::query::slice::ScopedSliceSelection;

use super::helpers::resolved_port_int_guards;
use super::{MAX_SCENARIOS_PER_PACKET, PacketScenario};

pub(super) type TrustedContractTuple = (String, String, String, Vec<String>);

struct RawScenario {
    category: ScenarioCategory,
    origin: ScenarioOrigin,
    target: String,
    title: String,
    expected_outcome: String,
    source_refs: Vec<String>,
    steps: Vec<String>,
    mutant: Option<String>,
    violated_invariant: Option<String>,
    defense: Option<String>,
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_scenarios(
    expanded: &Catalog,
    selection: &ScopedSliceSelection,
    max_states: usize,
    include_mutant_traces: bool,
) -> (Vec<PacketScenario>, Vec<String>, Vec<TrustedContractTuple>) {
    let resolved = e0_resolve::resolve_catalog(expanded);
    let models = model::compile_catalog_models(expanded, &resolved);

    let mut raw_scenarios: Vec<RawScenario> = Vec::new();
    let mut honesty_unknowns = Vec::new();
    let mut trusted_contracts: Vec<TrustedContractTuple> = Vec::new();
    let mut scoped_flow_called_ports: BTreeMap<String, (String, String)> = BTreeMap::new();

    for fm in &models {
        let flow_ns = fm.flow_fqn.rsplit_once("::").map_or("", |(n, _)| n);
        if !selection.node_ids.contains(&fm.flow_fqn) {
            let verdict = explore_model(
                fm,
                ProofOptions {
                    max_states,
                    max_trace_steps: 8,
                    check_vacuity: false,
                    exhaustive_reachability: false,
                    max_post_violation_states: 0,
                    validate_bindings: false,
                },
            );
            match verdict.status {
                VerdictStatus::Proved => {}
                VerdictStatus::Violated => {
                    honesty_unknowns.push(
                        "VIOLATED(E3): flow verification failed outside visible scope".to_owned(),
                    );
                }
                VerdictStatus::Unknown(reason) => {
                    if reason.starts_with("state_cap") {
                        honesty_unknowns.push(format!(
                            "UNKNOWN(state_cap={max_states}): flow exploration truncated outside visible scope"
                        ));
                    } else {
                        honesty_unknowns.push(format!(
                            "UNKNOWN({reason}): flow verification incomplete outside visible scope"
                        ));
                    }
                }
            }
            continue;
        }
        if let Some(entry_flow) = fm.flows.get(fm.entry_flow_idx) {
            for step in &entry_flow.steps {
                if let Some(port) = fm.ports.get(step.callee_port) {
                    scoped_flow_called_ports
                        .entry(port.fqn.clone())
                        .or_insert_with(|| (fm.flow_fqn.clone(), flow_ns.to_owned()));
                }
            }
        }
        let col = collect_flow_scenarios_scoped_with_options(
            fm,
            ProofOptions {
                max_states,
                max_trace_steps: 8,
                check_vacuity: false,
                exhaustive_reachability: true,
                max_post_violation_states: 0,
                validate_bindings: false,
            },
            include_mutant_traces,
            |fqn| selection.is_ref_visible(&fm.flow_fqn, flow_ns, fqn),
        );
        if let Some(reason) = col.unsupported_reason {
            honesty_unknowns.push(format!("UNKNOWN({reason}): {}", fm.flow_fqn));
        }
        if col.hit_state_cap {
            honesty_unknowns.push(format!(
                "UNKNOWN(state_cap={max_states}): {} scenario exploration truncated",
                fm.flow_fqn
            ));
        }
        if col.had_violation {
            honesty_unknowns.push(format!(
                "VIOLATED(E3): {} (review findings before implementation)",
                fm.flow_fqn
            ));
        }
        for s in col.scenarios {
            let visible_refs: Vec<String> = s
                .source_refs
                .into_iter()
                .filter(|r| selection.is_ref_visible(&fm.flow_fqn, flow_ns, r))
                .collect();
            raw_scenarios.push(RawScenario {
                category: s.category,
                origin: s.origin,
                target: s.flow_fqn,
                title: s.title,
                expected_outcome: s.expected_outcome,
                source_refs: visible_refs,
                steps: s.steps,
                mutant: s.mutant,
                violated_invariant: s.violated_invariant,
                defense: s.defense,
            });
        }
    }

    let (all_trusted, primitive_unknowns) =
        model::catalog_trusted_contracts_and_unknowns(expanded, &resolved);
    for (fqn, _rel_path, reason) in primitive_unknowns {
        if selection.node_ids.contains(&fqn) {
            honesty_unknowns.push(format!("UNKNOWN({reason}): {fqn}"));
        } else {
            honesty_unknowns.push(format!(
                "UNKNOWN({reason}): specification incomplete outside visible scope"
            ));
        }
    }
    for tc in all_trusted {
        let anchor: Option<(&str, &str)> = if selection.node_ids.contains(&tc.port_fqn) {
            selection
                .node_ns_map
                .get(&tc.port_fqn)
                .map(|ns| (tc.port_fqn.as_str(), ns.as_str()))
        } else if selection.node_ids.contains(&tc.machine) {
            selection
                .node_ns_map
                .get(&tc.machine)
                .map(|ns| (tc.machine.as_str(), ns.as_str()))
        } else {
            scoped_flow_called_ports
                .get(&tc.port_fqn)
                .map(|(fid, fns)| (fid.as_str(), fns.as_str()))
        };
        if let Some((anchor_id, anchor_ns)) = anchor
            && selection.is_ref_visible(anchor_id, anchor_ns, &tc.port_fqn)
            && selection.is_ref_visible(anchor_id, anchor_ns, &tc.machine)
        {
            trusted_contracts.push((tc.port_fqn, tc.machine, tc.outcome, tc.omitted_states));
        }
    }

    trusted_contracts.sort();
    trusted_contracts.dedup();
    for (port_fqn, machine, outcome, omitted) in &trusted_contracts {
        raw_scenarios.push(RawScenario {
            category: ScenarioCategory::TrustedContract,
            origin: ScenarioOrigin::StaticContract,
            target: port_fqn.clone(),
            title: format!(
                "{port_fqn} must not return `{outcome}` when {machine} in [{}]",
                omitted.join(",")
            ),
            expected_outcome: format!("reject {outcome}"),
            source_refs: vec![port_fqn.clone(), machine.clone()],
            steps: vec![
                format!("precondition {machine} in [{}]", omitted.join(",")),
                format!("call {port_fqn} -> not {outcome}"),
            ],
            mutant: None,
            violated_invariant: None,
            defense: None,
        });
    }

    let type_idx = e2_interval::build_type_index(expanded, &resolved);
    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Component(comp) => {
                    for member in &comp.members {
                        if let CompMemberKind::Port(port) = &member.kind {
                            let port_fqn = format!("{ns}::{}.{}", comp.name, port.name);
                            if !selection.node_ids.contains(&port_fqn) {
                                continue;
                            }
                            let (guards, overflow_params) =
                                resolved_port_int_guards(&type_idx, ns, port);
                            for pname in overflow_params {
                                honesty_unknowns.push(format!(
                                    "UNKNOWN(int_bound_overflow): {port_fqn}.{pname} integer range exceeds i128"
                                ));
                            }
                            if let Some(ok) = port
                                .body
                                .as_ref()
                                .and_then(|b| b.returns.as_ref())
                                .and_then(|r| r.ok.as_ref())
                            {
                                let ret_info = type_idx.resolve_type_expr(ns, &ok.ty, 0);
                                if e2_interval::type_info_has_int_overflow(&ret_info) {
                                    honesty_unknowns.push(format!(
                                        "UNKNOWN(int_bound_overflow): {port_fqn}.out integer range exceeds i128"
                                    ));
                                }
                            }
                            for (name, lo_opt, hi_opt, is_opt) in guards {
                                let lo =
                                    lo_opt.map_or_else(|| "-inf".to_owned(), |v| v.to_string());
                                let hi =
                                    hi_opt.map_or_else(|| "+inf".to_owned(), |v| v.to_string());
                                let mut steps = Vec::new();
                                if is_opt {
                                    steps.push(format!("call {port_fqn}({name}=None) -> ok"));
                                }
                                if let Some(l) = lo_opt {
                                    steps.push(format!("call {port_fqn}({name}={l}) -> in_range"));
                                }
                                if let Some(h) = hi_opt
                                    && Some(h) != lo_opt
                                {
                                    steps.push(format!("call {port_fqn}({name}={h}) -> in_range"));
                                }
                                let (title, expected) = if is_opt {
                                    (
                                        format!(
                                            "{}.{}: boundary check {name} (allow None or {lo}..{hi})",
                                            comp.name, port.name
                                        ),
                                        format!("allow None or [{lo},{hi}], reject out-of-range"),
                                    )
                                } else {
                                    (
                                        format!(
                                            "{}.{}: boundary check {name} in {lo}..{hi}",
                                            comp.name, port.name
                                        ),
                                        format!("accept [{lo},{hi}], reject out-of-range"),
                                    )
                                };
                                raw_scenarios.push(RawScenario {
                                    category: ScenarioCategory::GuardBoundary,
                                    origin: ScenarioOrigin::StaticContract,
                                    target: port_fqn.clone(),
                                    title,
                                    expected_outcome: expected,
                                    source_refs: vec![port_fqn.clone()],
                                    steps,
                                    mutant: None,
                                    violated_invariant: None,
                                    defense: None,
                                });
                            }
                            let has_req_or_ok_when = port.body.as_ref().is_some_and(|b| {
                                b.requires.is_some()
                                    || b.returns
                                        .as_ref()
                                        .and_then(|r| r.ok.as_ref())
                                        .is_some_and(|ok| ok.guard.is_some())
                            });
                            let has_guarded_fail = port
                                .body
                                .as_ref()
                                .and_then(|b| b.returns.as_ref())
                                .and_then(|r| r.logic_err.as_ref())
                                .is_some_and(|fs| fs.iter().any(|f| f.guard.is_some()));
                            if has_req_or_ok_when || has_guarded_fail {
                                raw_scenarios.push(RawScenario {
                                    category: ScenarioCategory::GuardBoundary,
                                    origin: ScenarioOrigin::StaticContract,
                                    target: port_fqn.clone(),
                                    title: format!(
                                        "{}.{}: enforce requires/guard contract",
                                        comp.name, port.name
                                    ),
                                    expected_outcome:
                                        "reject when precondition or error guard triggers"
                                            .to_owned(),
                                    source_refs: vec![port_fqn.clone()],
                                    steps: vec![format!(
                                        "call {port_fqn} with violated guard -> err"
                                    )],
                                    mutant: None,
                                    violated_invariant: None,
                                    defense: None,
                                });
                            }
                        }
                    }
                }
                TopEntryKind::Datastore(ds) => {
                    for schema in &ds.schemas {
                        let schema_fqn = format!("{ns}::{}.{}", ds.name, schema.name);
                        if !selection.node_ids.contains(&schema_fqn) {
                            continue;
                        }
                        for m in &schema.members {
                            if let SchemaMemberKind::Column(col) = &m.kind {
                                let info = type_idx.resolve_type_expr(ns, &col.ty, 0);
                                if e2_interval::type_info_has_int_overflow(&info) {
                                    honesty_unknowns.push(format!(
                                        "UNKNOWN(int_bound_overflow): {schema_fqn}.{} integer range exceeds i128",
                                        col.name
                                    ));
                                } else if let Some(iv) = info.int_range
                                    && (iv.lo.is_some() || iv.hi.is_some())
                                {
                                    let lo =
                                        iv.lo.map_or_else(|| "-inf".to_owned(), |v| v.to_string());
                                    let hi =
                                        iv.hi.map_or_else(|| "+inf".to_owned(), |v| v.to_string());
                                    let title = format!(
                                        "{}.{}: range invariant {lo}..{hi}",
                                        schema.name, col.name
                                    );
                                    raw_scenarios.push(RawScenario {
                                        category: ScenarioCategory::GuardBoundary,
                                        origin: ScenarioOrigin::StaticContract,
                                        target: schema_fqn.clone(),
                                        title,
                                        expected_outcome: format!("enforce [{lo},{hi}]"),
                                        source_refs: vec![schema_fqn.clone()],
                                        steps: vec![format!(
                                            "persist {schema_fqn}.{} within [{lo},{hi}]",
                                            col.name
                                        )],
                                        mutant: None,
                                        violated_invariant: None,
                                        defense: None,
                                    });
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    raw_scenarios.sort_by(|a, b| {
        a.category
            .cmp(&b.category)
            .then_with(|| a.origin.cmp(&b.origin))
            .then_with(|| a.target.cmp(&b.target))
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.expected_outcome.cmp(&b.expected_outcome))
    });
    raw_scenarios.dedup_by(|a, b| {
        a.category == b.category
            && a.origin == b.origin
            && a.target == b.target
            && a.title == b.title
            && a.expected_outcome == b.expected_outcome
    });
    raw_scenarios.truncate(MAX_SCENARIOS_PER_PACKET);

    let scenarios: Vec<PacketScenario> = raw_scenarios
        .into_iter()
        .enumerate()
        .map(|(idx, s)| PacketScenario {
            id: format!("S{}", idx + 1),
            category: s.category.as_str().to_owned(),
            origin: s.origin.as_str().to_owned(),
            target: s.target,
            title: s.title,
            expected_outcome: s.expected_outcome,
            source_refs: s.source_refs,
            steps: s.steps,
            mutant: s.mutant,
            violated_invariant: s.violated_invariant,
            defense: s.defense,
        })
        .collect();

    (scenarios, honesty_unknowns, trusted_contracts)
}
