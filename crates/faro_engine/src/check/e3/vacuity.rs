//! Automatic vacuity analysis (`W_VACUOUS_INVARIANT`) over `E3` flow models.
//!
//! For each enforced invariant across passing flows, generates targeted semantic mutants
//! (dropping `hold_locks`, `idempotent`, wired assumptions, compensation routes, guard steps,
//! recurring sources, or relaxing derived permissions) and checks that at least one mutant
//! breaks the invariant. If none does, emits `W_VACUOUS_INVARIANT`.

use std::collections::{BTreeMap, BTreeSet};

use crate::check::e3::explore::explore_model_filtered;
use crate::check::e3::model::{CompiledSimpleTarget, CompiledTransitionKind, FlowModel};
use crate::check::e3::{FlowVerdict, InvariantVacuity, ProofOptions, VerdictStatus};
use crate::diag::Diagnostic;

/// Runs automatic vacuity checks across all unique enforced invariants on passing flows.
#[must_use]
pub fn check_vacuity(
    models: &[FlowModel],
    verdicts: &BTreeMap<String, FlowVerdict>,
    options: ProofOptions,
) -> (Vec<InvariantVacuity>, Vec<(String, Diagnostic)>) {
    // Map `inv_fqn -> list of passing FlowModels that enforce it`.
    let mut inv_models: BTreeMap<String, Vec<&FlowModel>> = BTreeMap::new();
    for m in models {
        let is_proved = verdicts
            .get(&m.flow_fqn)
            .is_some_and(|v| v.status == VerdictStatus::Proved);
        if !is_proved {
            continue;
        }
        for inv in &m.invariants {
            inv_models.entry(inv.fqn.clone()).or_default().push(m);
        }
    }

    let mut results = Vec::new();
    let mut diags = Vec::new();
    let mutant_opts = ProofOptions {
        max_states: options.max_states.min(20_000),
        max_trace_steps: 4,
        check_vacuity: false,
        exhaustive_reachability: false,
        max_post_violation_states: 0,
    };

    for (inv_fqn, enforcing) in inv_models {
        let mut killer = None;
        'outer: for m in &enforcing {
            for (mut_label, mutant) in generate_mutants(m) {
                let res = explore_model_filtered(&mutant, mutant_opts, Some(&inv_fqn));
                if res.status == VerdictStatus::Violated {
                    killer = Some(format!("{}::{}", m.flow_fqn, mut_label));
                    break 'outer;
                }
            }
        }
        if killer.is_none()
            && let Some(first) = enforcing.first()
        {
            diags.push((
                first.rel_path.clone(),
                Diagnostic::warning(
                    "W_VACUOUS_INVARIANT",
                    first.span,
                    format!(
                        "invariant `{inv_fqn}` was not broken by any automatic mutant (possibly vacuous)"
                    ),
                ),
            ));
        }
        results.push(InvariantVacuity {
            invariant_fqn: inv_fqn,
            killed_by: killer,
        });
    }

    (results, diags)
}

fn generate_mutants(base: &FlowModel) -> Vec<(String, FlowModel)> {
    let mut mutants = Vec::new();

    // 1. Drop `hold_locks` spans.
    if base.flows.iter().any(|f| !f.hold_locks.is_empty()) {
        let mut m = base.clone();
        for f in &mut m.flows {
            f.hold_locks.clear();
        }
        mutants.push(("drop_hold_locks".to_owned(), m));
    }

    // 2. Disable `recurring` on source.
    if let Some(src) = &base.source
        && src.recurring
    {
        let mut m = base.clone();
        if let Some(s) = &mut m.source {
            s.recurring = false;
        }
        mutants.push(("source_non_recurring".to_owned(), m));
    }

    // 3. Drop `idempotent` on each idempotent port called by any flow.
    let called_ports: BTreeSet<usize> = base
        .flows
        .iter()
        .flat_map(|f| f.steps.iter().map(|s| s.callee_port))
        .collect();
    for &p_idx in &called_ports {
        if base.ports[p_idx].is_idempotent {
            let mut m = base.clone();
            m.ports[p_idx].is_idempotent = false;
            mutants.push((format!("drop_idempotent({})", base.ports[p_idx].name), m));
        }
    }

    push_flow_step_mutants(base, &mut mutants);

    // 6. Lift each active assumption (including enabling `unknown_on_err` on datastores).
    for assume in &base.active_assumes {
        let mut m = base.clone();
        m.active_assumes.remove(assume);
        if assume.contains("rollback") || assume.contains("commit_outcome") {
            for port in &mut m.ports {
                port.commit_outcome = crate::check::e3::model::CommitOutcome::UnknownOnErr;
            }
            for mach in &mut m.machines {
                mach.datastore_unknown_on_err = true;
            }
        }
        mutants.push((format!("lift_assume({assume})"), m));
    }

    // 7. Relax derived port permissions (Decision 1 / V1): allow `ok` from omitted states.
    for (m_idx, mach) in base.machines.iter().enumerate() {
        let all_mask = if mach.states.len() >= 32 {
            u32::MAX
        } else {
            (1u32 << mach.states.len()) - 1
        };
        for (t_idx, tr) in mach.transitions.iter().enumerate() {
            if let CompiledTransitionKind::Normal {
                via_port,
                via_err: None,
                ..
            } = &tr.kind
                && called_ports.contains(via_port)
                && tr.from_mask != all_mask
            {
                let mut m = base.clone();
                m.machines[m_idx].transitions[t_idx].from_mask = all_mask;
                mutants.push((format!("relax_derived_perm({}.{})", mach.name, tr.name), m));
            }
        }
    }

    mutants
}

fn push_flow_step_mutants(base: &FlowModel, mutants: &mut Vec<(String, FlowModel)>) {
    for (f_idx, flow) in base.flows.iter().enumerate() {
        for (s_idx, step) in flow.steps.iter().enumerate() {
            for (tag, tgt) in &step.on_fail {
                if matches!(tgt, CompiledSimpleTarget::Step(_)) {
                    let mut m = base.clone();
                    m.flows[f_idx].steps[s_idx]
                        .on_fail
                        .insert(tag.clone(), CompiledSimpleTarget::Err(tag.clone()));
                    mutants.push((format!("skip_fail_comp({}.{})", step.name, tag), m));
                }
            }
            for (tag, tgt) in &step.on_env {
                if matches!(tgt, CompiledSimpleTarget::Step(_)) {
                    let mut m = base.clone();
                    m.flows[f_idx].steps[s_idx]
                        .on_env
                        .insert(tag.clone(), CompiledSimpleTarget::Env(tag.clone()));
                    mutants.push((format!("skip_env_comp({}.{})", step.name, tag), m));
                }
            }
        }
    }

    for (f_idx, flow) in base.flows.iter().enumerate() {
        let normal_steps: Vec<usize> = flow
            .steps
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.is_compensate)
            .map(|(i, _)| i)
            .collect();
        for window in normal_steps.windows(2) {
            let skip_i = window[0];
            let next_i = window[1];
            let mut m = base.clone();
            if skip_i == 0 {
                m.flows[f_idx].steps[0] = m.flows[f_idx].steps[next_i].clone();
            } else {
                let prev_i = skip_i - 1;
                m.flows[f_idx].steps[prev_i].next =
                    crate::check::e3::model::CompiledStepTarget::Simple(
                        CompiledSimpleTarget::Step(next_i),
                    );
            }
            mutants.push((format!("skip_step({})", flow.steps[skip_i].name), m));
        }
    }
}
