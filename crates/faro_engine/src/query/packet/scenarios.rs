//! Deterministic `E3` BFS and trusted-contract scenario extraction for `faro_packet`.

use std::collections::BTreeMap;

use crate::catalog::Catalog;
use crate::check::e0_resolve::{self};
use crate::check::e2_interval;
use crate::check::e3::explore::{ScenarioCategory, collect_flow_scenarios_scoped, explore_model};
use crate::check::e3::{ProofOptions, VerdictStatus, model};
use crate::query::slice::ScopedSliceSelection;
use crate::syntax::ast::{CompMemberKind, PortBodyItem, PortClause, SchemaMember, TopEntryKind};

use super::helpers::resolved_port_int_guards;
use super::{MAX_SCENARIOS_PER_PACKET, PacketScenario};

pub(super) type TrustedContractTuple = (String, String, String, Vec<String>);

pub(super) type RawScenarioTuple = (
    ScenarioCategory,
    String,
    String,
    String,
    Vec<String>,
    Vec<String>,
);

#[allow(clippy::too_many_lines)]
pub(super) fn build_scenarios(
    expanded: &Catalog,
    selection: &ScopedSliceSelection,
    max_states: usize,
) -> (Vec<PacketScenario>, Vec<String>, Vec<TrustedContractTuple>) {
    let resolved = e0_resolve::resolve_catalog(expanded);
    let models = model::compile_catalog_models(expanded, &resolved);

    let mut raw_scenarios: Vec<RawScenarioTuple> = Vec::new();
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
        let col = collect_flow_scenarios_scoped(
            fm,
            ProofOptions {
                max_states,
                max_trace_steps: 8,
                check_vacuity: false,
                exhaustive_reachability: true,
                max_post_violation_states: 0,
            },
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
            raw_scenarios.push((
                s.category,
                s.flow_fqn,
                s.title,
                s.expected_outcome,
                visible_refs,
                s.steps,
            ));
        }
    }

    // Derive target-scoped trusted contracts across the catalog once (works for flow, port,
    // machine, and flowless catalog targets without pulling in unrelated namespaces).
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

    // Deduplicate trusted contracts deterministically and add contract scenarios for them.
    trusted_contracts.sort();
    trusted_contracts.dedup();
    for (port_fqn, machine, outcome, omitted) in &trusted_contracts {
        raw_scenarios.push((
            ScenarioCategory::TrustedContract,
            port_fqn.clone(),
            format!(
                "{port_fqn} must not return `{outcome}` when {machine} in [{}]",
                omitted.join(",")
            ),
            format!("reject {outcome}"),
            vec![port_fqn.clone(), machine.clone()],
            vec![
                format!("precondition {machine} in [{}]", omitted.join(",")),
                format!("call {port_fqn} -> not {outcome}"),
            ],
        ));
    }

    // Static contract boundary scenarios for scoped ports & schemas (using resolved & narrowed types).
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
                            if let Some(ret_te) = &port.tail.ret {
                                let ret_info = type_idx.resolve_type_expr(ns, ret_te, 0);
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
                                raw_scenarios.push((
                                    ScenarioCategory::GuardBoundary,
                                    port_fqn.clone(),
                                    title,
                                    expected,
                                    vec![port_fqn.clone()],
                                    steps,
                                ));
                            }
                            let has_guarded_fail = port.tail.clauses.iter().any(|c| {
                                matches!(c, PortClause::Fails(fs) if fs.iter().any(|f| f.guard.is_some()))
                            });
                            let has_req_or_ok_when = port.tail.body.as_ref().is_some_and(|items| {
                                items.iter().any(|item| {
                                    matches!(
                                        item,
                                        PortBodyItem::Requires(_) | PortBodyItem::OkWhen(_)
                                    )
                                })
                            });
                            if has_req_or_ok_when || has_guarded_fail {
                                let title = if has_req_or_ok_when && has_guarded_fail {
                                    format!(
                                        "{}.{}: enforce requires/ok_when and guarded fails",
                                        comp.name, port.name
                                    )
                                } else if has_guarded_fail {
                                    format!(
                                        "{}.{}: enforce guarded fails predicate",
                                        comp.name, port.name
                                    )
                                } else {
                                    format!(
                                        "{}.{}: enforce requires/ok_when guard",
                                        comp.name, port.name
                                    )
                                };
                                raw_scenarios.push((
                                    ScenarioCategory::GuardBoundary,
                                    port_fqn.clone(),
                                    title,
                                    "reject when precondition or fail guard triggers".to_owned(),
                                    vec![port_fqn.clone()],
                                    vec![format!("call {port_fqn} with violated guard -> fail")],
                                ));
                            }
                        }
                    }
                }
                TopEntryKind::Schema(schema) => {
                    let schema_fqn = format!("{ns}::{}", schema.name);
                    if !selection.node_ids.contains(&schema_fqn) {
                        continue;
                    }
                    for m in &schema.members {
                        if let SchemaMember::Column(col) = m {
                            let info = type_idx.resolve_type_expr(ns, &col.ty, 0);
                            if e2_interval::type_info_has_int_overflow(&info) {
                                honesty_unknowns.push(format!(
                                    "UNKNOWN(int_bound_overflow): {schema_fqn}.{} integer range exceeds i128",
                                    col.name
                                ));
                            } else if let Some(iv) = info.int_range
                                && (iv.lo.is_some() || iv.hi.is_some())
                            {
                                let (lo_opt, hi_opt) = (iv.lo, iv.hi);
                                let is_opt = info.optional;
                                let lo =
                                    lo_opt.map_or_else(|| "-inf".to_owned(), |v| v.to_string());
                                let hi =
                                    hi_opt.map_or_else(|| "+inf".to_owned(), |v| v.to_string());
                                let (title, expected, steps) = if is_opt {
                                    (
                                        format!(
                                            "{}.{}: range invariant (allow None or {lo}..{hi})",
                                            schema.name, col.name
                                        ),
                                        format!("allow None or {lo}..{hi}"),
                                        vec![
                                            format!(
                                                "write {}.{}=None -> ok",
                                                schema.name, col.name
                                            ),
                                            format!(
                                                "write {}.{} boundary {lo}..{hi}",
                                                schema.name, col.name
                                            ),
                                        ],
                                    )
                                } else {
                                    (
                                        format!(
                                            "{}.{}: range invariant {lo}..{hi}",
                                            schema.name, col.name
                                        ),
                                        format!("value stays in {lo}..{hi}"),
                                        vec![format!(
                                            "write {}.{} boundary {lo}..{hi}",
                                            schema.name, col.name
                                        )],
                                    )
                                };
                                raw_scenarios.push((
                                    ScenarioCategory::GuardBoundary,
                                    format!("{schema_fqn}.{}", col.name),
                                    title,
                                    expected,
                                    vec![schema_fqn.clone()],
                                    steps,
                                ));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    raw_scenarios.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    raw_scenarios.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1 && a.2 == b.2);
    raw_scenarios.truncate(MAX_SCENARIOS_PER_PACKET);

    let scenarios = raw_scenarios
        .into_iter()
        .enumerate()
        .map(
            |(idx, (cat, target, title, expected_outcome, source_refs, steps))| PacketScenario {
                id: format!("S{}", idx + 1),
                category: cat.as_str().to_owned(),
                target,
                title,
                expected_outcome,
                source_refs,
                steps,
            },
        )
        .collect();

    honesty_unknowns.sort();
    honesty_unknowns.dedup();
    (scenarios, honesty_unknowns, trusted_contracts)
}
