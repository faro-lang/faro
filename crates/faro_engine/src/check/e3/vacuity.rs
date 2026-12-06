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
//! 8. `drop_tx_scope(<label>)`, `relax_isolation(<datastore>)`, `drop_version_check(<port>)` (`M3c`)

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::Diagnostic;

use crate::check::e3::explore::explore_model_filtered;
use crate::check::e3::model::{
    CommitOutcome, CompiledSimpleTarget, CompiledStepTarget, CompiledTransitionKind, FlowModel,
    IsolationLevel, SigmaPred,
};
use crate::check::e3::{FlowVerdict, InvariantVacuity, ProofOptions, VerdictStatus};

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
        validate_bindings: false,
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

pub(crate) fn generate_mutants(base: &FlowModel) -> Vec<(String, FlowModel)> {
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

    // 6. Lift each active relaxation (re-enabling `unknown_on_err` and downgrading `isolation`).
    for relax in &base.active_relaxations {
        let mut m = base.clone();
        m.active_relaxations.remove(relax);
        for ds in &mut m.datastores {
            if ds.rollback_relaxations.contains(relax) {
                ds.commit_outcome = CommitOutcome::UnknownOnErr;
            }
            if ds.isolation_relaxations.contains(relax) {
                ds.isolation = IsolationLevel::ReadCommitted;
            }
        }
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

    // 7. SQL vacuity mutants (`M3c`): `drop_tx_scope`, `relax_isolation`, `drop_version_check`.
    push_sql_mutants(base, &called_ports, &mut mutants);

    // 8. Relax derived port permissions (Decision 1 / V1): allow `ok` from omitted states.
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
                for (tx_idx, tx) in m.flows[f_idx].tx_blocks.iter_mut().enumerate() {
                    if tx.entry_step_idx == skip_i
                        && flow.steps[next_i].enclosing_tx == Some(tx_idx)
                    {
                        tx.entry_step_idx = next_i;
                    }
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

fn push_sql_mutants(
    base: &FlowModel,
    called_ports: &BTreeSet<usize>,
    mutants: &mut Vec<(String, FlowModel)>,
) {
    // 7a. `drop_tx_scope(<label>)`: strip transaction scoping from each tx block.
    for (f_idx, flow) in base.flows.iter().enumerate() {
        for (tx_idx, tx) in flow.tx_blocks.iter().enumerate() {
            let mut m = base.clone();
            for step in &mut m.flows[f_idx].steps {
                if step.enclosing_tx == Some(tx_idx) {
                    step.enclosing_tx = None;
                    step.active_block_labels
                        .retain(|l| !l.contains("transaction("));
                }
            }
            mutants.push((format!("drop_tx_scope({})", tx.label), m));
        }
    }

    // 7b. `relax_isolation(<ds_fqn>)`: downgrade `isolation > ReadCommitted` to `ReadCommitted`.
    for (d_idx, ds) in base.datastores.iter().enumerate() {
        if ds.isolation > IsolationLevel::ReadCommitted {
            let mut m = base.clone();
            m.datastores[d_idx].isolation = IsolationLevel::ReadCommitted;
            mutants.push((format!("relax_isolation({})", ds.fqn), m));
        }
    }

    // 7c. `drop_version_check(<port>)`: relax `CounterParamCmp` guards on `ok` and suppress stale-version `logic_err`.
    for &p_idx in called_ports {
        let port = &base.ports[p_idx];
        let port_has_cmp = port.ok_when.as_ref().is_some_and(pred_has_version_cmp)
            || port
                .logic_err
                .iter()
                .any(|(_, g)| g.as_ref().is_some_and(pred_has_version_cmp));
        let mach_has_cmp = base.machines.iter().any(|mach| {
            mach.transitions.iter().any(|tr| {
                matches!(
                    &tr.kind,
                    CompiledTransitionKind::Normal {
                        via_port,
                        guard: Some(g),
                        ..
                    } if *via_port == p_idx && pred_has_version_cmp(g)
                )
            })
        });
        if !port_has_cmp && !mach_has_cmp {
            continue;
        }
        let mut m = base.clone();
        if let Some(g) = &mut m.ports[p_idx].ok_when {
            *g = relax_version_cmp_pred(g, true);
        }
        for (_, g) in &mut m.ports[p_idx].logic_err {
            if g.as_ref().is_some_and(pred_has_version_cmp) {
                *g = Some(SigmaPred::Not(Box::new(SigmaPred::True)));
            }
        }
        for mach in &mut m.machines {
            for tr in &mut mach.transitions {
                if let CompiledTransitionKind::Normal {
                    via_port,
                    via_err,
                    guard: Some(g),
                    ..
                } = &mut tr.kind
                    && *via_port == p_idx
                    && pred_has_version_cmp(g)
                {
                    *g = if via_err.is_none() {
                        relax_version_cmp_pred(g, true)
                    } else {
                        SigmaPred::Not(Box::new(SigmaPred::True))
                    };
                }
            }
        }
        mutants.push((format!("drop_version_check({})", port.name), m));
    }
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

fn relax_version_cmp_pred(pred: &SigmaPred, positive: bool) -> SigmaPred {
    match pred {
        SigmaPred::CounterParamCmp { .. } => {
            if positive {
                SigmaPred::True
            } else {
                SigmaPred::Not(Box::new(SigmaPred::True))
            }
        }
        SigmaPred::Not(p) => SigmaPred::Not(Box::new(relax_version_cmp_pred(p, !positive))),
        SigmaPred::And(a, b) => SigmaPred::And(
            Box::new(relax_version_cmp_pred(a, positive)),
            Box::new(relax_version_cmp_pred(b, positive)),
        ),
        SigmaPred::Or(a, b) => SigmaPred::Or(
            Box::new(relax_version_cmp_pred(a, positive)),
            Box::new(relax_version_cmp_pred(b, positive)),
        ),
        SigmaPred::Implies(a, b) => SigmaPred::Implies(
            Box::new(relax_version_cmp_pred(a, !positive)),
            Box::new(relax_version_cmp_pred(b, positive)),
        ),
        other => other.clone(),
    }
}
