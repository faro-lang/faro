//! Automatic vacuity analysis (`W_VACUOUS_INVARIANT`) over `v0.2` `E3` flow models (`R7`, `R8`).
//!
//! Probes `flow.enforces` invariants on passing flows with targeted semantic mutants:
//! 1. `drop_lock_scope` (removes scoped `lock(l) { ... }` guards)
//! 2. `source_non_recurring`
//! 3. `drop_idempotent(<port>)`
//! 4. `skip_logic_err_comp` / `skip_env_err_comp`
//! 5. `skip_step(<step>)`
//! 6. `lift_relaxation(<relaxation>)`
//! 7. `relax_derived_perm(<machine>.<tr_name>)` (Decision 1 / `V1`)

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::Diagnostic;

use crate::v02::check::e3::explore::explore_model_filtered;
use crate::v02::check::e3::model::{
    CommitOutcome, CompiledSimpleTarget, CompiledStepTarget, CompiledTransitionKind, FlowModel,
};
use crate::v02::check::e3::{FlowVerdict, InvariantVacuity, ProofOptions, VerdictStatus};

/// Runs automatic vacuity checks across all unique `flow.enforces` invariants on passing flows.
#[must_use]
pub fn check_vacuity(
    models: &[FlowModel],
    verdicts: &BTreeMap<String, FlowVerdict>,
    options: ProofOptions,
) -> (Vec<InvariantVacuity>, Vec<(String, Diagnostic)>) {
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

    // 1. Drop RAII scoped `lock(l) { ... }` guards.
    if base
        .flows
        .iter()
        .any(|f| f.steps.iter().any(|s| !s.enclosing_lock_blocks.is_empty()))
    {
        let mut m = base.clone();
        for f in &mut m.flows {
            for s in &mut f.steps {
                s.enclosing_lock_blocks.clear();
                s.active_block_labels.clear();
            }
        }
        mutants.push(("drop_lock_scope".to_owned(), m));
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

    // 3. Drop `idempotent_by` on each idempotent port called by any flow.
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

    // 6. Lift each active relaxation (re-enabling `unknown_on_err` on datastores wired to it).
    for relax in &base.active_relaxations {
        let mut m = base.clone();
        m.active_relaxations.remove(relax);
        for port in &mut m.ports {
            if port.rollback_relaxations.contains(relax) {
                port.commit_outcome = CommitOutcome::UnknownOnErr;
            }
        }
        for mach in &mut m.machines {
            if mach.rollback_relaxations.contains(relax) {
                mach.datastore_unknown_on_err = true;
            }
        }
        mutants.push((format!("lift_relaxation({relax})"), m));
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
            for (tag, tgt) in &step.on_logic_err {
                if matches!(tgt, CompiledSimpleTarget::Step(_)) {
                    let mut m = base.clone();
                    m.flows[f_idx].steps[s_idx]
                        .on_logic_err
                        .insert(tag.clone(), CompiledSimpleTarget::LogicErr(tag.clone()));
                    mutants.push((format!("skip_logic_err_comp({}.{})", step.name, tag), m));
                }
            }
            for (tag, tgt) in &step.on_env_err {
                if matches!(tgt, CompiledSimpleTarget::Step(_)) {
                    let mut m = base.clone();
                    m.flows[f_idx].steps[s_idx]
                        .on_env_err
                        .insert(tag.clone(), CompiledSimpleTarget::EnvErr(tag.clone()));
                    mutants.push((format!("skip_env_err_comp({}.{})", step.name, tag), m));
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
        for (pos, &skip_i) in normal_steps.iter().enumerate() {
            let mut m = base.clone();
            if let Some(&next_i) = normal_steps.get(pos + 1) {
                if skip_i == 0 {
                    m.flows[f_idx].steps[0] = m.flows[f_idx].steps[next_i].clone();
                } else {
                    let prev_i = normal_steps[pos - 1];
                    m.flows[f_idx].steps[prev_i].next =
                        CompiledStepTarget::Simple(CompiledSimpleTarget::Step(next_i));
                }
            } else if pos > 0 {
                let prev_i = normal_steps[pos - 1];
                let replacement = flow.steps[skip_i].next.clone();
                m.flows[f_idx].steps[prev_i].next = replacement.clone();
                if let CompiledStepTarget::Simple(simple_repl) = &replacement {
                    for &other_i in &normal_steps[..pos] {
                        if let CompiledStepTarget::Conditional { arms, else_target } =
                            &mut m.flows[f_idx].steps[other_i].next
                        {
                            for (_, tgt) in arms {
                                if *tgt == CompiledSimpleTarget::Step(skip_i) {
                                    *tgt = simple_repl.clone();
                                }
                            }
                            if *else_target == CompiledSimpleTarget::Step(skip_i) {
                                *else_target = simple_repl.clone();
                            }
                        }
                    }
                }
            } else {
                m.flows[f_idx].steps.clear();
            }
            mutants.push((format!("skip_step({})", flow.steps[skip_i].name), m));
        }
    }
}
