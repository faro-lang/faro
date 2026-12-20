//! Port `ok` and `logic_err` execution, transaction isolation conflict hooks, and dynamic
//! reachable-state `E_PORT_NON_TOTAL` checks for `v0.2` `E3` (`R3`, `R6`, `R7`).

use std::collections::{BTreeMap, BTreeSet};

use crate::check::e3::model::{
    CompiledFlow, CompiledSimpleTarget, CompiledStep, FlowModel, PortDef,
};
use crate::check::e3::{Counterexample, TraceStep};

use super::actor_outcomes_env::{apply_port_env_err, idem_suppresses_effect};
use super::actor_tx::{
    clear_slot_pending_if_discharged, commit_active_tx, effective_machine_counter,
    emit_tx_commit_boundary_errors, machine_stages_in_tx, port_is_tx_db_step,
    port_stages_obls_in_tx, rollback_active_tx, stage_clear_obl, stage_machine_state,
    stage_set_obl, target_aborts_tx, target_commits_tx,
};
use super::actor_tx_iso::{
    check_tx_serialization_conflict, emit_serialization_conflict, record_tx_port_writes,
    record_tx_written_machine,
};
use super::eval_pred::{
    apply_obligations_create, apply_obligations_discharge, clear_obl, eval_pred,
    find_normal_transition, is_obl_active, port_idem_active, resolve_step_target, set_obl,
    set_tracked_outcome,
};
use super::invariants::{apply_deltas, finish_transition};
use super::scenarios::reconstruct_trace_with_snapshots;
use super::trace_snapshot::{build_trace_snapshot, port_lock_fqns, summarize_state};
use super::{ParentLink, State, StepProvenance, SuccEdge, ViolationCollector, fqn_owner_ns};

// A mixed Effects call can be both external and a local writer. Its
// external obligations and application evidence never enter the transaction.
fn effect_store(
    collector: &ViolationCollector,
    base: &State,
    actor: usize,
    port: &PortDef,
) -> Option<usize> {
    if !collector.effects() {
        return None;
    }
    let db = usize::from(base.actors[actor].active_tx.as_ref()?.datastore_idx);
    port.writes_datastores.contains(&db).then_some(db)
}

struct TxCommitInfo {
    tx_idx: usize,
    pre_commit_state: State,
    committed_state: State,
    had_staged_changes: bool,
}

enum PortOkOutcome {
    Applied(Box<(State, TraceStep, Option<TxCommitInfo>)>),
    SerializationConflict(Box<(usize, State)>),
    CounterViolation,
    NoTransition,
}

enum PortLogicErrOutcome {
    Applied(Box<(State, TraceStep, Option<TxCommitInfo>)>),
    SerializationConflict(Box<(usize, State)>),
    CounterViolation,
    NoTransition,
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn step_actor_outcomes(
    model: &FlowModel,
    base_state: &State,
    actor_idx: usize,
    step_idx: usize,
    inst: usize,
    driving_machines: &[usize],
    port: &PortDef,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    exercised_sites: &mut BTreeSet<String>,
    collector: &mut ViolationCollector,
    terminal_exits: &mut usize,
    escalated_exits: &mut usize,
    out: &mut Vec<SuccEdge>,
) {
    let flow_idx = usize::from(base_state.actors[actor_idx].flow_idx);
    let flow = &model.flows[flow_idx];
    let step = &flow.steps[step_idx];
    let step_prov = StepProvenance::FlowPort {
        flow_idx,
        port_idx: step.callee_port,
    };

    // A. `ok` outcome.
    let mut non_env_enabled = false;
    let ok_guard_holds = port
        .ok_when
        .as_ref()
        .is_none_or(|g| eval_pred(g, model, base_state, Some(actor_idx)));
    #[cfg(all(test, feature = "m9-stage"))]
    let ok_guard_holds = ok_guard_holds
        && collector
            .choice
            .as_ref()
            .is_none_or(|c| matches!(c.channel, crate::check::e3::model::operational::Channel::Ok));
    if ok_guard_holds {
        match apply_port_ok(
            model,
            base_state,
            actor_idx,
            step_idx,
            inst,
            driving_machines,
            node_idx,
            trace_nodes,
            max_trace,
            target_inv_fqn,
            states_explored,
            exercised_sites,
            collector,
            terminal_exits,
            escalated_exits,
        ) {
            PortOkOutcome::Applied(boxed) => {
                let (ns, ts, tx_commit) = *boxed;
                non_env_enabled = true;
                out.push(SuccEdge::normal(ns, ts, step_prov));
                if collector.should_stop(states_explored) {
                    return;
                }
                if let Some(info) = tx_commit
                    && let Some(tx) = flow.tx_blocks.get(info.tx_idx)
                {
                    emit_tx_commit_boundary_errors(
                        model,
                        &info.pre_commit_state,
                        &info.committed_state,
                        actor_idx,
                        step_idx,
                        inst,
                        tx,
                        info.had_staged_changes,
                        step_prov,
                        node_idx,
                        trace_nodes,
                        max_trace,
                        target_inv_fqn,
                        states_explored,
                        exercised_sites,
                        collector,
                        terminal_exits,
                        escalated_exits,
                        out,
                    );
                    if collector.should_stop(states_explored) {
                        return;
                    }
                }
            }
            PortOkOutcome::SerializationConflict(boxed) => {
                let (tx_idx, pre_commit_state) = *boxed;
                non_env_enabled = true;
                if let Some(tx) = flow.tx_blocks.get(tx_idx) {
                    emit_serialization_conflict(
                        model,
                        &pre_commit_state,
                        actor_idx,
                        step_idx,
                        inst,
                        tx,
                        step_prov,
                        node_idx,
                        trace_nodes,
                        max_trace,
                        target_inv_fqn,
                        states_explored,
                        collector,
                        terminal_exits,
                        escalated_exits,
                        out,
                    );
                    if collector.should_stop(states_explored) {
                        return;
                    }
                }
            }
            PortOkOutcome::CounterViolation => {
                non_env_enabled = true;
                if collector.should_stop(states_explored) {
                    return;
                }
            }
            PortOkOutcome::NoTransition => {}
        }
    }

    // B. `logic_err` outcomes (skipped if this idempotent port already secretly applied for this actor).
    let port_u16 = u16::try_from(step.callee_port).unwrap_or(0);
    let already_idem_applied = !collector.actors()
        && port_idem_active(model, port)
        && base_state.actors[actor_idx]
            .idem_applied
            .contains(&port_u16);
    if already_idem_applied
        && idem_suppresses_effect(
            model,
            base_state,
            actor_idx,
            step.callee_port,
            inst,
            driving_machines,
            port,
            ok_guard_holds,
        )
    {
        exercised_sites.insert(format!("port:{}.idempotent", port.fqn));
    }
    if !already_idem_applied {
        for (tag, guard) in &port.logic_err {
            #[cfg(all(test,feature="m9-stage"))]
            if collector.choice.as_ref().is_some_and(|c|!matches!(&c.channel,crate::check::e3::model::operational::Channel::Logic(t) if t==tag)){continue;}
            let guard_holds = guard
                .as_ref()
                .is_none_or(|g| eval_pred(g, model, base_state, Some(actor_idx)));
            if !guard_holds {
                continue;
            }
            match apply_port_logic_err(
                model,
                base_state,
                actor_idx,
                step_idx,
                inst,
                driving_machines,
                tag,
                node_idx,
                trace_nodes,
                max_trace,
                target_inv_fqn,
                states_explored,
                exercised_sites,
                collector,
                terminal_exits,
                escalated_exits,
            ) {
                PortLogicErrOutcome::Applied(boxed) => {
                    let (ns, ts, tx_commit) = *boxed;
                    non_env_enabled = true;
                    out.push(SuccEdge::normal(ns, ts, step_prov));
                    if collector.should_stop(states_explored) {
                        return;
                    }
                    if let Some(info) = tx_commit
                        && let Some(tx) = flow.tx_blocks.get(info.tx_idx)
                    {
                        emit_tx_commit_boundary_errors(
                            model,
                            &info.pre_commit_state,
                            &info.committed_state,
                            actor_idx,
                            step_idx,
                            inst,
                            tx,
                            info.had_staged_changes,
                            step_prov,
                            node_idx,
                            trace_nodes,
                            max_trace,
                            target_inv_fqn,
                            states_explored,
                            exercised_sites,
                            collector,
                            terminal_exits,
                            escalated_exits,
                            out,
                        );
                        if collector.should_stop(states_explored) {
                            return;
                        }
                    }
                }
                PortLogicErrOutcome::SerializationConflict(boxed) => {
                    let (tx_idx, pre_commit_state) = *boxed;
                    non_env_enabled = true;
                    if let Some(tx) = flow.tx_blocks.get(tx_idx) {
                        emit_serialization_conflict(
                            model,
                            &pre_commit_state,
                            actor_idx,
                            step_idx,
                            inst,
                            tx,
                            step_prov,
                            node_idx,
                            trace_nodes,
                            max_trace,
                            target_inv_fqn,
                            states_explored,
                            collector,
                            terminal_exits,
                            escalated_exits,
                            out,
                        );
                        if collector.should_stop(states_explored) {
                            return;
                        }
                    }
                }
                PortLogicErrOutcome::CounterViolation => {
                    non_env_enabled = true;
                    if collector.should_stop(states_explored) {
                        return;
                    }
                }
                PortLogicErrOutcome::NoTransition => {}
            }
        }
    }

    // Dynamic reachable-state totality check (`R7`): a `writes` port invoked in a reachable state
    // must have at least one enabled `ok` or `logic_err` outcome.
    #[cfg(all(test, feature = "m9-stage"))]
    let totality_checked = collector.choice.is_some();
    #[cfg(not(all(test, feature = "m9-stage")))]
    let totality_checked = false;
    if !totality_checked
        && port.has_writes
        && !non_env_enabled
        && !already_idem_applied
        && target_inv_fqn.is_none()
    {
        record_port_non_total(
            model,
            base_state,
            actor_idx,
            flow,
            step,
            port,
            node_idx,
            trace_nodes,
            max_trace,
            states_explored,
            collector,
        );
        if collector.should_stop(states_explored) {
            return;
        }
    }

    // C. `env_err` outcomes (handling retry, `uncertain[not_applied, applied]`, and `unknown_on_err`).
    #[cfg(all(test, feature = "m9-stage"))]
    let non_env_enabled = collector
        .choice
        .as_ref()
        .map_or(non_env_enabled, |choice| choice.non_env_enabled);
    for tag in &port.env_err {
        #[cfg(all(test,feature="m9-stage"))]
        if collector.choice.as_ref().is_some_and(|c|!matches!(&c.channel,crate::check::e3::model::operational::Channel::Environment(t) if t==tag)){continue;}
        let env_results = apply_port_env_err(
            model,
            base_state,
            actor_idx,
            step_idx,
            inst,
            driving_machines,
            tag,
            non_env_enabled,
            node_idx,
            trace_nodes,
            max_trace,
            target_inv_fqn,
            states_explored,
            exercised_sites,
            collector,
            terminal_exits,
            escalated_exits,
        );
        for (ns, ts) in env_results {
            if non_env_enabled {
                out.push(SuccEdge::adversarial(ns, ts, step_prov));
            } else {
                out.push(SuccEdge::normal(ns, ts, step_prov));
            }
        }
        if collector.should_stop(states_explored) {
            return;
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn apply_port_ok(
    model: &FlowModel,
    base: &State,
    actor_idx: usize,
    step_idx: usize,
    inst: usize,
    driving_machines: &[usize],
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    exercised_sites: &mut BTreeSet<String>,
    collector: &mut ViolationCollector,
    terminal_exits: &mut usize,
    escalated_exits: &mut usize,
) -> PortOkOutcome {
    let flow = &model.flows[usize::from(base.actors[actor_idx].flow_idx)];
    let step = &flow.steps[step_idx];
    let port = &model.ports[step.callee_port];
    let already_idem_applied = !collector.actors()
        && port_idem_active(model, port)
        && base.actors[actor_idx]
            .idem_applied
            .contains(&u16::try_from(step.callee_port).unwrap_or(0));

    let mut next = base.clone();
    if !already_idem_applied {
        for &m_idx in driving_machines {
            let Some((to_st, deltas)) = find_normal_transition(
                model,
                base,
                Some(actor_idx),
                m_idx,
                inst,
                step.callee_port,
                None,
            ) else {
                return PortOkOutcome::NoTransition; // Derived permission (Decision 1 / V1)
            };
            let stage_m = machine_stages_in_tx(model, base, actor_idx, port, m_idx)
                || effect_store(collector, base, actor_idx, port)
                    .is_some_and(|db| model.machines[m_idx].datastore_idx == Some(db));
            if let Some(st) = to_st {
                if stage_m {
                    stage_machine_state(&mut next, actor_idx, m_idx, inst, st);
                    record_tx_written_machine(model, &mut next, actor_idx, m_idx);
                } else {
                    next.machine_states[m_idx][inst] = st;
                }
            }
            if !deltas.is_empty() && stage_m {
                record_tx_written_machine(model, &mut next, actor_idx, m_idx);
            }
            if let Some((cex, provs)) = apply_deltas(
                model,
                &mut next,
                m_idx,
                inst,
                &deltas,
                stage_m,
                actor_idx,
                flow,
                step,
                node_idx,
                trace_nodes,
                max_trace,
                target_inv_fqn,
            ) {
                let key = format!("counter:{}:{}", model.machines[m_idx].fqn, cex.message);
                collector.record_bfs(key, None, cex, provs, states_explored);
                return PortOkOutcome::CounterViolation;
            }
        }
        record_tx_port_writes(model, &mut next, actor_idx, port);
    }

    let stage_obls = port_stages_obls_in_tx(base, actor_idx, port);
    #[cfg(all(feature = "m9-stage", test))]
    let prior = super::effects::obligations::Changes::active(model, &next, actor_idx);
    if stage_obls {
        for &o in &port.creates_on_ok {
            stage_set_obl(model, &mut next, actor_idx, o);
        }
        for &o in port
            .discharges_on_ok
            .iter()
            .chain(port.discharges_if_active_on_ok.iter())
        {
            stage_clear_obl(model, &mut next, actor_idx, o);
        }
        for (from_list, to_obl) in &port.transforms_on_ok {
            let mut any_active = false;
            for &f_obl in from_list {
                if is_obl_active(model, &next, actor_idx, f_obl) {
                    stage_clear_obl(model, &mut next, actor_idx, f_obl);
                    any_active = true;
                }
            }
            if any_active {
                stage_set_obl(model, &mut next, actor_idx, *to_obl);
            }
        }
    } else {
        apply_obligations_create(model, &mut next, actor_idx, &port.creates_on_ok);
        apply_obligations_discharge(model, &mut next, actor_idx, &port.discharges_on_ok);
        apply_obligations_discharge(
            model,
            &mut next,
            actor_idx,
            &port.discharges_if_active_on_ok,
        );
        for (from_list, to_obl) in &port.transforms_on_ok {
            let mut any_active = false;
            for &f_obl in from_list {
                if is_obl_active(model, &next, actor_idx, f_obl) {
                    clear_obl(model, &mut next, actor_idx, f_obl);
                    any_active = true;
                }
            }
            if any_active {
                set_obl(model, &mut next, actor_idx, *to_obl);
            }
        }
        clear_slot_pending_if_discharged(model, &mut next, inst);
    }

    #[cfg(all(feature = "m9-stage", test))]
    super::effects::obligations::capture(collector, model, port, actor_idx, prior, &next);
    // Snapshot state after step side effects (tx-db changes staged; external/db2 changes global)
    // and BEFORE `ok`-only `data_facts`/`version_regs`/`tracked_outcomes`, so commit-boundary
    // error branches neither erase non-atomic external/db2 effects nor leak `ok` bindings.
    #[cfg(all(feature = "m9-stage", test))]
    if let Some(turn) = &mut collector.turn {
        turn.record(model, base, &mut next, actor_idx, step_idx);
        turn.staged.clone_from(&next.actors[actor_idx].active_tx);
    }
    let pre_commit_state = step.enclosing_tx.map(|_| next.clone());

    if let Some(bind_name) = &step.bind
        && !port.ensures_bool_fields.is_empty()
    {
        for field in &port.ensures_bool_fields {
            let fact = format!("{bind_name}.{field}");
            if !next.actors[actor_idx].data_facts.contains(&fact) {
                next.actors[actor_idx].data_facts.push(fact);
            }
        }
        next.actors[actor_idx].data_facts.sort();
    }

    if let Some(bind_name) = &step.bind
        && !port.ensures_counter_captures.is_empty()
    {
        for &(ref field_opt, m_idx, c_idx) in &port.ensures_counter_captures {
            let slot = inst.min(next.machine_counters[m_idx].len().saturating_sub(1));
            let val = effective_machine_counter(&next, Some(actor_idx), m_idx, slot, c_idx);
            let key = field_opt
                .as_ref()
                .map_or_else(|| bind_name.clone(), |f| format!("{bind_name}.{f}"));
            let regs = &mut next.actors[actor_idx].version_regs;
            match regs.binary_search_by(|(k, _)| k.cmp(&key)) {
                Ok(pos) => regs[pos].1 = val,
                Err(pos) => regs.insert(pos, (key, val)),
            }
        }
    }

    if step.track_outcome {
        set_tracked_outcome(&mut next.actors[actor_idx], step_idx, "'ok'");
    }

    #[cfg(all(test, feature = "m9-stage"))]
    let target = collector
        .choice
        .as_ref()
        .and_then(|c| c.transfer.clone())
        .unwrap_or_else(|| resolve_step_target(&step.next, &next.actors[actor_idx]));
    #[cfg(not(all(test, feature = "m9-stage")))]
    let target = resolve_step_target(&step.next, &next.actors[actor_idx]);
    let mut tx_commit = None;
    let mut action = format!("{}.{} -> ok", port.comp, port.name);
    if let Some(tx_idx) = step.enclosing_tx {
        let pre_state = pre_commit_state.unwrap_or_else(|| base.clone());
        let commits = target_commits_tx(flow, tx_idx, &target);
        #[cfg(all(feature = "m9-stage", test))]
        let commits = if let Some(turn) = &mut collector.turn {
            let policy = turn
                .table
                .at(base, actor_idx, step_idx)
                .expect("checked call");
            turn.aborted = policy.explicit_transfer && commits
                || !commits && target_aborts_tx(flow, tx_idx, &target);
            commits && !turn.aborted
        } else {
            commits
        };
        let writes_tx_ds = port_is_tx_db_step(base, actor_idx, port)
            || effect_store(collector, base, actor_idx, port).is_some();
        if ((!already_idem_applied && writes_tx_ds) || commits)
            && check_tx_serialization_conflict(
                model,
                &next,
                actor_idx,
                inst,
                exercised_sites,
                #[cfg(all(feature = "m9-stage", test))]
                collector.turn.as_ref(),
            )
        {
            return PortOkOutcome::SerializationConflict(Box::new((tx_idx, pre_state)));
        }
        if commits {
            let had_staged = commit_active_tx(model, &mut next, actor_idx, inst);
            let mut committed_err_state = pre_state.clone();
            commit_active_tx(model, &mut committed_err_state, actor_idx, inst);
            if let Some(tx) = flow.tx_blocks.get(tx_idx) {
                action = format!("{}.{} -> ok (commit `{}`)", port.comp, port.name, tx.label);
            }
            tx_commit = Some(TxCommitInfo {
                tx_idx,
                pre_commit_state: pre_state,
                committed_state: committed_err_state,
                had_staged_changes: had_staged,
            });
        } else if target_aborts_tx(flow, tx_idx, &target)
            || collector.actors() && matches!(target, CompiledSimpleTarget::Ok)
        {
            rollback_active_tx(&mut next, actor_idx);
        }
    }

    let (ns, ts) = finish_transition(
        model,
        next,
        actor_idx,
        step_idx,
        &target,
        false,
        action,
        node_idx,
        trace_nodes,
        max_trace,
        target_inv_fqn,
        states_explored,
        collector,
        terminal_exits,
        escalated_exits,
    );
    PortOkOutcome::Applied(Box::new((ns, ts, tx_commit)))
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn apply_port_logic_err(
    model: &FlowModel,
    base: &State,
    actor_idx: usize,
    step_idx: usize,
    inst: usize,
    driving_machines: &[usize],
    tag: &str,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    exercised_sites: &mut BTreeSet<String>,
    collector: &mut ViolationCollector,
    terminal_exits: &mut usize,
    escalated_exits: &mut usize,
) -> PortLogicErrOutcome {
    let flow = &model.flows[usize::from(base.actors[actor_idx].flow_idx)];
    let step = &flow.steps[step_idx];
    let port = &model.ports[step.callee_port];
    let mut next = base.clone();

    for &m_idx in driving_machines {
        let Some((to_st, deltas)) = find_normal_transition(
            model,
            base,
            Some(actor_idx),
            m_idx,
            inst,
            step.callee_port,
            Some(tag),
        ) else {
            return PortLogicErrOutcome::NoTransition;
        };
        let stage_m = machine_stages_in_tx(model, base, actor_idx, port, m_idx)
            || effect_store(collector, base, actor_idx, port)
                .is_some_and(|db| model.machines[m_idx].datastore_idx == Some(db));
        if let Some(st) = to_st {
            if stage_m {
                stage_machine_state(&mut next, actor_idx, m_idx, inst, st);
                record_tx_written_machine(model, &mut next, actor_idx, m_idx);
            } else {
                next.machine_states[m_idx][inst] = st;
            }
        }
        if !deltas.is_empty() && stage_m {
            record_tx_written_machine(model, &mut next, actor_idx, m_idx);
        }
        if let Some((cex, provs)) = apply_deltas(
            model,
            &mut next,
            m_idx,
            inst,
            &deltas,
            stage_m,
            actor_idx,
            flow,
            step,
            node_idx,
            trace_nodes,
            max_trace,
            target_inv_fqn,
        ) {
            let key = format!("counter:{}:{}", model.machines[m_idx].fqn, cex.message);
            collector.record_bfs(key, None, cex, provs, states_explored);
            return PortLogicErrOutcome::CounterViolation;
        }
    }

    let target = step
        .on_logic_err
        .get(tag)
        .cloned()
        .unwrap_or_else(|| CompiledSimpleTarget::LogicErr(tag.to_owned()));
    let aborts_tx = step.enclosing_tx.is_some_and(|tx_idx| {
        step.tx_caught_logic_err.contains(tag) || target_aborts_tx(flow, tx_idx, &target)
    });
    #[cfg(all(feature = "m9-stage", test))]
    let aborts_tx = if let Some(turn) = &mut collector.turn {
        turn.aborted =
            aborts_tx || step.enclosing_tx.is_some() && matches!(target, CompiledSimpleTarget::Ok);
        turn.aborted
    } else {
        aborts_tx
    };
    let commits_tx = step
        .enclosing_tx
        .is_some_and(|_| !aborts_tx && matches!(target, CompiledSimpleTarget::Ok));
    let stage_obls = !aborts_tx && port_stages_obls_in_tx(&next, actor_idx, port);
    if aborts_tx {
        rollback_active_tx(&mut next, actor_idx);
    }

    #[cfg(all(feature = "m9-stage", test))]
    let prior = super::effects::obligations::Changes::active(model, &next, actor_idx);
    if stage_obls {
        if let Some(obls) = port.creates_on_logic_err.get(tag) {
            for &o in obls {
                stage_set_obl(model, &mut next, actor_idx, o);
            }
        }
        if let Some(obls) = port.discharges_on_logic_err.get(tag) {
            for &o in obls {
                stage_clear_obl(model, &mut next, actor_idx, o);
            }
        }
        if let Some(obls) = port.discharges_if_active_on_logic_err.get(tag) {
            for &o in obls {
                stage_clear_obl(model, &mut next, actor_idx, o);
            }
        }
    } else {
        if let Some(obls) = port.creates_on_logic_err.get(tag) {
            apply_obligations_create(model, &mut next, actor_idx, obls);
        }
        if let Some(obls) = port.discharges_on_logic_err.get(tag) {
            apply_obligations_discharge(model, &mut next, actor_idx, obls);
            clear_slot_pending_if_discharged(model, &mut next, inst);
        }
        if let Some(obls) = port.discharges_if_active_on_logic_err.get(tag) {
            apply_obligations_discharge(model, &mut next, actor_idx, obls);
            clear_slot_pending_if_discharged(model, &mut next, inst);
        }
    }

    #[cfg(all(feature = "m9-stage", test))]
    super::effects::obligations::capture(collector, model, port, actor_idx, prior, &next);
    let mut tx_commit = None;
    if let Some(tx_idx) = step.enclosing_tx
        && !aborts_tx
    {
        let pre_state = next.clone();
        #[cfg(all(feature = "m9-stage", test))]
        if let Some(turn) = &mut collector.turn {
            turn.staged.clone_from(&next.actors[actor_idx].active_tx);
        }
        let writes_tx_ds = port_is_tx_db_step(base, actor_idx, port)
            || effect_store(collector, base, actor_idx, port).is_some();
        if (writes_tx_ds || commits_tx)
            && check_tx_serialization_conflict(
                model,
                &next,
                actor_idx,
                inst,
                exercised_sites,
                #[cfg(all(feature = "m9-stage", test))]
                collector.turn.as_ref(),
            )
        {
            return PortLogicErrOutcome::SerializationConflict(Box::new((tx_idx, pre_state)));
        }
        if commits_tx {
            let had_staged = commit_active_tx(model, &mut next, actor_idx, inst);
            let mut committed_err_state = pre_state.clone();
            commit_active_tx(model, &mut committed_err_state, actor_idx, inst);
            tx_commit = Some(TxCommitInfo {
                tx_idx,
                pre_commit_state: pre_state,
                committed_state: committed_err_state,
                had_staged_changes: had_staged,
            });
        }
    }
    if step.track_outcome {
        set_tracked_outcome(&mut next.actors[actor_idx], step_idx, tag);
    }
    let action = if aborts_tx {
        format!(
            "{}.{} -> logic_err {tag} (tx rollback)",
            port.comp, port.name
        )
    } else if commits_tx {
        format!("{}.{} -> logic_err {tag} (tx commit)", port.comp, port.name)
    } else {
        format!("{}.{} -> logic_err {tag}", port.comp, port.name)
    };
    let (ns, ts) = finish_transition(
        model,
        next,
        actor_idx,
        step_idx,
        &target,
        false,
        action,
        node_idx,
        trace_nodes,
        max_trace,
        target_inv_fqn,
        states_explored,
        collector,
        terminal_exits,
        escalated_exits,
    );
    PortLogicErrOutcome::Applied(Box::new((ns, ts, tx_commit)))
}

#[allow(clippy::too_many_arguments)]
fn record_port_non_total(
    model: &FlowModel,
    base_state: &State,
    actor_idx: usize,
    flow: &CompiledFlow,
    step: &CompiledStep,
    port: &PortDef,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    states_explored: usize,
    collector: &mut ViolationCollector,
) {
    let key = format!("port_non_total:{}:{}", port.fqn, step.name);
    if collector.has_key(&key) {
        return;
    }
    let summary = summarize_state(model, base_state);
    let (mut steps, mut provs, dropped) =
        reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
    let flow_idx = usize::from(base_state.actors[actor_idx].flow_idx);
    steps.push(TraceStep {
        actor: actor_idx,
        owner_ns: fqn_owner_ns(model, &flow.fqn),
        flow: flow.name.clone(),
        step: step.name.clone(),
        action: format!(
            "writes port {}.{} has no enabled `ok` or `logic_err` outcome",
            port.comp, port.name
        ),
        state_summary: summary.clone(),
        snapshot: Some(build_trace_snapshot(
            model,
            base_state,
            port_lock_fqns(model, port),
            BTreeMap::new(),
        )),
    });
    provs.push(StepProvenance::FlowPort {
        flow_idx,
        port_idx: step.callee_port,
    });
    collector.record_bfs(
        key,
        None,
        Counterexample {
            code: "E_PORT_NON_TOTAL",
            message: format!(
                "writes port `{}` has no enabled `ok` or `logic_err` outcome in reachable state at step `{}`: state [{summary}]",
                port.fqn, step.name
            ),
            steps,
            truncated: dropped > 0,
            dropped_prefix_steps: dropped,
        },
        provs,
        states_explored,
    );
}
