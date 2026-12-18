//! Provenanced trace-driven scenario synthesis from live `E3` counterexamples and budgeted
//! single-pass vacuity mutants (`M6b`), with strict `@boundary` visibility redaction.

use std::collections::BTreeSet;

use crate::check::e3::model::{CompiledTransitionKind, FlowModel, SigmaPred};
use crate::check::e3::vacuity::generate_mutants;
use crate::check::e3::{ProofOptions, VerdictStatus};

use super::scenarios::{FlowScenario, ScenarioCategory, ScenarioOrigin, format_scenario_step};
use super::{ProvenancedCounterexample, StepProvenance, explore_model_with_provenance};

const MAX_MUTANT_SCENARIOS_PER_FLOW: usize = 4;
const MAX_MUTANT_PROBES_PER_FLOW: usize = 12;
const MAX_MUTANT_EXPLORE_STATES: usize = 10_000;
const MAX_MUTANT_TOTAL_STATES_PER_FLOW: usize = 25_000;

/// Synthesizes concrete visibility-redacted trace scenarios from live counterexamples (if any)
/// or single-pass vacuity mutants on passing flows.
#[must_use]
pub(super) fn collect_trace_driven_scenarios_scoped(
    model: &FlowModel,
    options: ProofOptions,
    live_cexes: &[ProvenancedCounterexample],
    include_mutant_traces: bool,
    is_visible: &dyn Fn(&str) -> bool,
) -> Vec<FlowScenario> {
    if !live_cexes.is_empty() {
        return synthesize_from_live_cexes(model, live_cexes, is_visible);
    }
    if !include_mutant_traces {
        return Vec::new();
    }
    synthesize_from_vacuity_mutants(model, options, is_visible)
}

fn synthesize_from_live_cexes(
    model: &FlowModel,
    live_cexes: &[ProvenancedCounterexample],
    is_visible: &dyn Fn(&str) -> bool,
) -> Vec<FlowScenario> {
    let flow_display = redact_fqn(&model.flow_fqn, is_visible);
    let mut out = Vec::new();

    for (idx, pcex) in live_cexes.iter().take(4).enumerate() {
        let steps: Vec<String> = pcex
            .steps
            .iter()
            .map(|(ts, prov)| format_scenario_step(model, ts, *prov, is_visible))
            .collect();
        let source_refs = collect_visible_refs(model, pcex, is_visible);
        let category = classify_live_cex(model, pcex);
        let violated_invariant = pcex
            .violated_invariant
            .as_ref()
            .map(|inv| redact_fqn(inv, is_visible));
        let target_label = violated_invariant.as_deref().unwrap_or(pcex.code);
        out.push(FlowScenario {
            category,
            origin: ScenarioOrigin::Counterexample,
            flow_fqn: model.flow_fqn.clone(),
            title: format!(
                "{flow_display}: counterexample #{} ({})",
                idx + 1,
                pcex.code
            ),
            expected_outcome: format!("fix {} ({target_label})", pcex.code),
            source_refs,
            steps,
            mutant: None,
            violated_invariant,
            defense: None,
        });
    }

    out
}

fn synthesize_from_vacuity_mutants(
    model: &FlowModel,
    options: ProofOptions,
    is_visible: &dyn Fn(&str) -> bool,
) -> Vec<FlowScenario> {
    let mut mutants = generate_mutants(model);
    if mutants.is_empty() {
        return Vec::new();
    }
    mutants.sort_by_key(|(lbl, _)| mutant_priority(lbl));

    let flow_display = redact_fqn(&model.flow_fqn, is_visible);
    let mut seen_families: BTreeSet<(ScenarioCategory, &'static str)> = BTreeSet::new();
    let mut out = Vec::new();
    let mut probes_run = 0usize;
    let mut remaining_states = options
        .max_states
        .saturating_mul(2)
        .min(MAX_MUTANT_TOTAL_STATES_PER_FLOW);

    for (mut_label, mutant_model) in mutants {
        if out.len() >= MAX_MUTANT_SCENARIOS_PER_FLOW
            || probes_run >= MAX_MUTANT_PROBES_PER_FLOW
            || remaining_states == 0
        {
            break;
        }
        if let Some(fixed) = fixed_mutant_family(&mut_label)
            && seen_families.contains(&fixed)
        {
            continue;
        }
        probes_run += 1;
        let mutant_opts = ProofOptions {
            max_states: options
                .max_states
                .min(MAX_MUTANT_EXPLORE_STATES)
                .min(remaining_states),
            max_trace_steps: options.max_trace_steps.min(8),
            check_vacuity: false,
            exhaustive_reachability: false,
            max_post_violation_states: 0,
            validate_bindings: false,
        };
        let (verdict, cexes) = explore_model_with_provenance(&mutant_model, mutant_opts, None);
        remaining_states = remaining_states.saturating_sub(verdict.states_explored.max(1));
        if verdict.status != VerdictStatus::Violated {
            continue;
        }
        let Some(pcex) = cexes.first() else {
            continue;
        };

        let (category, family, redacted_mutant, defense) =
            classify_mutant_kill(model, &mut_label, pcex, is_visible);
        if !seen_families.insert((category, family)) {
            continue;
        }

        let steps: Vec<String> = pcex
            .steps
            .iter()
            .map(|(ts, prov)| format_scenario_step(&mutant_model, ts, *prov, is_visible))
            .collect();
        let source_refs = collect_visible_refs(model, pcex, is_visible);
        let violated_invariant = pcex
            .violated_invariant
            .as_ref()
            .map(|inv| redact_fqn(inv, is_visible));
        let law = violated_invariant.as_deref().unwrap_or(pcex.code);

        out.push(FlowScenario {
            category,
            origin: ScenarioOrigin::VacuityMutant,
            flow_fqn: model.flow_fqn.clone(),
            title: format!("{flow_display}: defense witness [{redacted_mutant}]"),
            expected_outcome: format!("preserve {law} via {defense}"),
            source_refs,
            steps,
            mutant: Some(redacted_mutant),
            violated_invariant,
            defense: Some(defense),
        });
    }

    out
}

fn fixed_mutant_family(label: &str) -> Option<(ScenarioCategory, &'static str)> {
    if label.starts_with("drop_version_check(") {
        Some((ScenarioCategory::StaleStamp, "version_check"))
    } else if label.starts_with("drop_tx_scope(") {
        Some((ScenarioCategory::CrashWindow, "tx_scope"))
    } else if label == "drop_lock_scope" {
        Some((ScenarioCategory::ConcurrencyRace, "lock_scope"))
    } else if label.starts_with("relax_isolation(") {
        Some((ScenarioCategory::ConcurrencyRace, "isolation"))
    } else if label.starts_with("drop_idempotent(") {
        Some((ScenarioCategory::ConcurrencyRace, "idempotent"))
    } else if label.starts_with("skip_env_err_comp(") {
        Some((ScenarioCategory::CrashWindow, "env_comp"))
    } else if label.starts_with("skip_logic_err_comp(") {
        Some((ScenarioCategory::CrashWindow, "logic_comp"))
    } else if label == "source_non_recurring" {
        Some((ScenarioCategory::ConcurrencyRace, "source_recurring"))
    } else if label.starts_with("relax_derived_perm(") {
        Some((ScenarioCategory::ConcurrencyRace, "derived_perm"))
    } else {
        None
    }
}

fn mutant_priority(label: &str) -> u8 {
    if label.starts_with("drop_version_check(") {
        0
    } else if label.starts_with("drop_tx_scope(") {
        1
    } else if label == "drop_lock_scope" {
        2
    } else if label.starts_with("relax_isolation(") {
        3
    } else if label.starts_with("drop_idempotent(") {
        4
    } else if label.starts_with("skip_env_err_comp(") {
        5
    } else if label.starts_with("skip_logic_err_comp(") {
        6
    } else if label == "source_non_recurring" {
        7
    } else if label.starts_with("lift_relaxation(") {
        8
    } else if label.starts_with("relax_derived_perm(") {
        9
    } else {
        10
    }
}

fn classify_live_cex(model: &FlowModel, pcex: &ProvenancedCounterexample) -> ScenarioCategory {
    if trace_has_crash_or_leak(pcex) {
        return ScenarioCategory::CrashWindow;
    }
    if trace_touches_version_guard(model, pcex) {
        return ScenarioCategory::StaleStamp;
    }
    if trace_is_multi_actor_or_dup(pcex)
        || matches!(pcex.code, "E_SELF_DEADLOCK" | "E_LOCK_ORDER_CYCLE")
    {
        return ScenarioCategory::ConcurrencyRace;
    }
    ScenarioCategory::Counterexample
}

#[allow(clippy::too_many_lines)]
fn classify_mutant_kill(
    model: &FlowModel,
    mut_label: &str,
    pcex: &ProvenancedCounterexample,
    is_visible: &dyn Fn(&str) -> bool,
) -> (ScenarioCategory, &'static str, String, String) {
    if let Some(port_name) = strip_paren_arg(mut_label, "drop_version_check") {
        let vis_port = redact_port_name(model, port_name, is_visible);
        return (
            ScenarioCategory::StaleStamp,
            "version_check",
            format!("drop_version_check({vis_port})"),
            format!("version-stamp guard on {vis_port}"),
        );
    }
    if let Some(tx_lbl) = strip_paren_arg(mut_label, "drop_tx_scope") {
        let vis_lbl = redact_tx_label(model, tx_lbl, is_visible);
        return (
            ScenarioCategory::CrashWindow,
            "tx_scope",
            format!("drop_tx_scope({vis_lbl})"),
            format!("transaction atomicity & rollback ({vis_lbl})"),
        );
    }
    if mut_label == "drop_lock_scope" {
        return (
            ScenarioCategory::ConcurrencyRace,
            "lock_scope",
            "drop_lock_scope".to_owned(),
            "scoped lock mutual exclusion".to_owned(),
        );
    }
    if let Some(ds_fqn) = strip_paren_arg(mut_label, "relax_isolation") {
        let vis_ds = redact_fqn(ds_fqn, is_visible);
        return (
            ScenarioCategory::ConcurrencyRace,
            "isolation",
            format!("relax_isolation({vis_ds})"),
            format!("datastore isolation ({vis_ds})"),
        );
    }
    if let Some(port_name) = strip_paren_arg(mut_label, "drop_idempotent") {
        let vis_port = redact_port_name(model, port_name, is_visible);
        return (
            ScenarioCategory::ConcurrencyRace,
            "idempotent",
            format!("drop_idempotent({vis_port})"),
            format!("idempotency key on {vis_port}"),
        );
    }
    if mut_label == "source_non_recurring" {
        return (
            ScenarioCategory::ConcurrencyRace,
            "source_recurring",
            "source_non_recurring".to_owned(),
            "recurring source redelivery handling".to_owned(),
        );
    }
    if let Some(arg) = strip_paren_arg(mut_label, "skip_env_err_comp") {
        let vis_arg = redact_step_qualified(model, arg, is_visible);
        return (
            ScenarioCategory::CrashWindow,
            "env_comp",
            format!("skip_env_err_comp({vis_arg})"),
            format!("environment-fault compensation ({vis_arg})"),
        );
    }
    if let Some(arg) = strip_paren_arg(mut_label, "skip_logic_err_comp") {
        let vis_arg = redact_step_qualified(model, arg, is_visible);
        return (
            ScenarioCategory::CrashWindow,
            "logic_comp",
            format!("skip_logic_err_comp({vis_arg})"),
            format!("failure-path compensation ({vis_arg})"),
        );
    }
    if let Some(relax_fqn) = strip_paren_arg(mut_label, "lift_relaxation") {
        let vis_r = redact_fqn(relax_fqn, is_visible);
        let cat = if trace_has_crash_or_leak(pcex) {
            ScenarioCategory::CrashWindow
        } else {
            ScenarioCategory::ConcurrencyRace
        };
        return (
            cat,
            "relaxation",
            format!("lift_relaxation({vis_r})"),
            format!("relaxation assumption ({vis_r})"),
        );
    }
    if let Some(tr_arg) = strip_paren_arg(mut_label, "relax_derived_perm") {
        let vis_tr = redact_machine_transition(model, tr_arg, is_visible);
        return (
            ScenarioCategory::ConcurrencyRace,
            "derived_perm",
            format!("relax_derived_perm({vis_tr})"),
            format!("state-machine guard ({vis_tr})"),
        );
    }
    if let Some(step_name) = strip_paren_arg(mut_label, "skip_step") {
        let vis_step = redact_step_name(model, step_name, is_visible);
        let cat = if trace_has_crash_or_leak(pcex) {
            ScenarioCategory::CrashWindow
        } else if trace_is_multi_actor_or_dup(pcex) {
            ScenarioCategory::ConcurrencyRace
        } else {
            ScenarioCategory::FailBranch
        };
        return (
            cat,
            "skip_step",
            format!("skip_step({vis_step})"),
            format!("required flow step ({vis_step})"),
        );
    }
    (
        ScenarioCategory::Counterexample,
        "other",
        "<internal>".to_owned(),
        "specification invariant guard".to_owned(),
    )
}

fn redact_tx_label(model: &FlowModel, tx_lbl: &str, is_visible: &dyn Fn(&str) -> bool) -> String {
    let visible = model
        .flows
        .iter()
        .any(|f| is_visible(&f.fqn) && f.tx_blocks.iter().any(|t| t.label == tx_lbl));
    if visible {
        tx_lbl.to_owned()
    } else {
        "<internal>".to_owned()
    }
}

fn redact_step_name(
    model: &FlowModel,
    step_name: &str,
    is_visible: &dyn Fn(&str) -> bool,
) -> String {
    let visible = model
        .flows
        .iter()
        .any(|f| is_visible(&f.fqn) && f.steps.iter().any(|s| s.name == step_name));
    if visible {
        step_name.to_owned()
    } else {
        "<internal>".to_owned()
    }
}

fn redact_step_qualified(
    model: &FlowModel,
    arg: &str,
    is_visible: &dyn Fn(&str) -> bool,
) -> String {
    let step_name = arg.split('.').next().unwrap_or("");
    let visible = model
        .flows
        .iter()
        .any(|f| is_visible(&f.fqn) && f.steps.iter().any(|s| s.name == step_name));
    if visible {
        arg.to_owned()
    } else {
        "<internal>".to_owned()
    }
}

fn strip_paren_arg<'a>(label: &'a str, prefix: &str) -> Option<&'a str> {
    label
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('('))
        .and_then(|rest| rest.strip_suffix(')'))
}

fn redact_fqn(fqn: &str, is_visible: &dyn Fn(&str) -> bool) -> String {
    if is_visible(fqn) {
        fqn.to_owned()
    } else {
        "<internal>".to_owned()
    }
}

fn redact_port_name(
    model: &FlowModel,
    port_name: &str,
    is_visible: &dyn Fn(&str) -> bool,
) -> String {
    if let Some(p) = model.ports.iter().find(|p| p.name == port_name)
        && is_visible(&p.fqn)
    {
        return port_name.to_owned();
    }
    "<internal>".to_owned()
}

fn redact_machine_transition(
    model: &FlowModel,
    tr_arg: &str,
    is_visible: &dyn Fn(&str) -> bool,
) -> String {
    let mach_name = tr_arg.split('.').next().unwrap_or("");
    if let Some(m) = model.machines.iter().find(|m| m.name == mach_name)
        && is_visible(&m.fqn)
    {
        return tr_arg.to_owned();
    }
    "<internal>".to_owned()
}

fn collect_visible_refs(
    model: &FlowModel,
    pcex: &ProvenancedCounterexample,
    is_visible: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let mut refs = BTreeSet::new();
    if let Some(inv) = &pcex.violated_invariant
        && is_visible(inv)
    {
        refs.insert(inv.clone());
    }
    for (_, prov) in &pcex.steps {
        match prov {
            StepProvenance::FlowPort { port_idx, .. } => {
                if let Some(port) = model.ports.get(*port_idx)
                    && is_visible(&port.fqn)
                {
                    refs.insert(port.fqn.clone());
                }
            }
            StepProvenance::Timer { machine_idx } => {
                if let Some(m) = model.machines.get(*machine_idx)
                    && is_visible(&m.fqn)
                {
                    refs.insert(m.fqn.clone());
                }
            }
            StepProvenance::Source => {
                if let Some(src) = &model.source
                    && is_visible(&src.fqn)
                {
                    refs.insert(src.fqn.clone());
                }
            }
            StepProvenance::Counter { .. }
            | StepProvenance::Deadlock
            | StepProvenance::FlowCrash { .. } => {}
        }
    }
    refs.into_iter().collect()
}

fn trace_has_crash_or_leak(pcex: &ProvenancedCounterexample) -> bool {
    if pcex.code == "E_OBLIGATION_LEAK" {
        return true;
    }
    pcex.steps.iter().any(|(ts, prov)| {
        matches!(prov, StepProvenance::FlowCrash { .. })
            || ts.step == "crash"
            || ts.action.contains("crashed")
    })
}

fn trace_is_multi_actor_or_dup(pcex: &ProvenancedCounterexample) -> bool {
    let actors: BTreeSet<usize> = pcex
        .steps
        .iter()
        .filter(|(_, prov)| matches!(prov, StepProvenance::FlowPort { .. }))
        .map(|(ts, _)| ts.actor)
        .collect();
    if actors.len() >= 2 {
        return true;
    }
    pcex.steps.iter().any(|(ts, prov)| {
        matches!(prov, StepProvenance::Source)
            && matches!(ts.step.as_str(), "duplicate_deliver" | "redeliver_timeout")
    })
}

fn trace_touches_version_guard(model: &FlowModel, pcex: &ProvenancedCounterexample) -> bool {
    for (_, prov) in &pcex.steps {
        if let StepProvenance::FlowPort { port_idx, .. } = prov
            && let Some(port) = model.ports.get(*port_idx)
        {
            if port.ok_when.as_ref().is_some_and(pred_has_version_cmp)
                || port
                    .logic_err
                    .iter()
                    .any(|(_, g)| g.as_ref().is_some_and(pred_has_version_cmp))
            {
                return true;
            }
            let mach_cmp = model.machines.iter().any(|m| {
                m.transitions.iter().any(|tr| {
                    matches!(
                        &tr.kind,
                        CompiledTransitionKind::Normal {
                            via_port,
                            guard: Some(g),
                            ..
                        } if *via_port == *port_idx && pred_has_version_cmp(g)
                    )
                })
            });
            if mach_cmp {
                return true;
            }
        }
    }
    false
}

fn pred_has_version_cmp(pred: &SigmaPred) -> bool {
    match pred {
        SigmaPred::CounterParamCmp { .. } => true,
        SigmaPred::Not(p) => pred_has_version_cmp(p),
        SigmaPred::And(a, b) | SigmaPred::Or(a, b) | SigmaPred::Implies(a, b) => {
            pred_has_version_cmp(a) || pred_has_version_cmp(b)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_mutant_family_maps_deterministic_mutants_and_leaves_dynamic_ones_none() {
        assert_eq!(
            fixed_mutant_family("drop_version_check(p)"),
            Some((ScenarioCategory::StaleStamp, "version_check"))
        );
        assert_eq!(
            fixed_mutant_family("drop_tx_scope(tx1)"),
            Some((ScenarioCategory::CrashWindow, "tx_scope"))
        );
        assert_eq!(
            fixed_mutant_family("drop_lock_scope"),
            Some((ScenarioCategory::ConcurrencyRace, "lock_scope"))
        );
        assert_eq!(
            fixed_mutant_family("relax_isolation(App::db)"),
            Some((ScenarioCategory::ConcurrencyRace, "isolation"))
        );
        assert_eq!(
            fixed_mutant_family("drop_idempotent(p)"),
            Some((ScenarioCategory::ConcurrencyRace, "idempotent"))
        );
        assert_eq!(
            fixed_mutant_family("skip_env_err_comp(s1.E)"),
            Some((ScenarioCategory::CrashWindow, "env_comp"))
        );
        assert_eq!(
            fixed_mutant_family("skip_logic_err_comp(s1.E)"),
            Some((ScenarioCategory::CrashWindow, "logic_comp"))
        );
        assert_eq!(
            fixed_mutant_family("source_non_recurring"),
            Some((ScenarioCategory::ConcurrencyRace, "source_recurring"))
        );
        assert_eq!(
            fixed_mutant_family("relax_derived_perm(M.t)"),
            Some((ScenarioCategory::ConcurrencyRace, "derived_perm"))
        );
        assert_eq!(fixed_mutant_family("lift_relaxation(App::r)"), None);
        assert_eq!(fixed_mutant_family("skip_step(s1)"), None);
    }
}
