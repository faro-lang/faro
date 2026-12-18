fn message_ok(a: &Assessment<'_>, dispatch: bool) -> bool {
    check_message(a, dispatch, false)
}
fn check_message(a: &Assessment<'_>, dispatch: bool, lifted: bool) -> bool {
    let Some((owner, p)) = a.input.lowered.products.first_key_value() else {
        return false;
    };
    let fields = a.input.effective.get(owner);
    if p.attempts != 5
        || fields.word("ordering") != Some("partition_fifo")
        || fields.word("delivery") != Some("at_least_once")
    {
        return false;
    }
    if ![Guarantee::Delivery, Guarantee::Fifo].iter().all(|&g| {
        a.outcomes
            .get(&Claim::Requirement(owner.clone(), g))
            .is_some_and(|o| {
                o.status == Status::Unknown
                    && o.trigger == Trigger::Undetermined
                    && o.reasons == BTreeSet::from([Reason::Unsupported("declared_requirement")])
            })
    }) {
        return false;
    }
    let Some(check) = &p.no_silent_drop else {
        return false;
    };
    if !dispatch {
        return a.status == Status::Unknown
            && a.inventory.unenforced.contains(check)
            && a.runs.is_empty();
    }
    let Some((entry, run)) = a.runs.first_key_value() else {
        return false;
    };
    if !dispatch_inputs(a, entry, lifted) {
        return false;
    }
    let Some(o) = a
        .outcomes
        .get(&Claim::Invariant(entry.clone(), check.clone()))
    else {
        return false;
    };
    let Some(safety) = a.outcomes.get(&Claim::Safety(entry.clone())) else {
        return false;
    };
    let Ok(m) = &run.admission else { return false };
    let Some(src) = &m.source else { return false };
    if !reached(o)
        || !reached(safety)
        || a.status != Status::Violated
        || o.status != Status::Violated
        || safety.status != Status::Violated
        || run.audit.capped
        || run.audit.stopped
    {
        return false;
    }
    if !dispatch_edges(a, entry, safety, run) {
        return false;
    }
    let slot = src.slot_machine_idx;
    let machine = &m.machines[slot];
    let dispatch_port = &m.ports[src.dispatch_port_idx];
    if !m.crash_between_steps
        || m.max_actors != 1
        || src.max_events != 1
        || src.max_duplicates != 0
        || src.recurring
        || dispatch_port.name != "consume"
        || machine.fqn != p.lifecycle_id.kernel_key()
    {
        return false;
    }
    let Some(pending) = src.pending_obligation_idx else {
        return false;
    };
    let obl = &m.obligations[pending];
    if p.pending.as_ref() != a.reverse.get(&obl.fqn).copied()
        || !obl.partition_scope
        || dispatch_port.creates_on_ok != [pending]
    {
        return false;
    }
    let Some(counter) = src.attempt_counter_idx else {
        return false;
    };
    if !matches!(
        src.dispatch_guard,
        Some(SigmaPred::CounterCmp {
            value: 5,
            op: CmpOp::Lt,
            ..
        })
    ) {
        return false;
    }
    dispatched(run, o, safety, counter)
}

fn dispatched(run: &Run, result: &Outcome, safety: &Outcome, counter: usize) -> bool {
    let model = run.admission.as_ref().unwrap();
    let src = model.source.as_ref().unwrap();
    let obl = &model.obligations[src.pending_obligation_idx.unwrap()];
    let slot = src.slot_machine_idx;
    let machine = &model.machines[slot];
    let tag = |v: &Visit| machine.states[v.machines[slot][0] as usize].as_str();
    let count = |v: &Visit| v.counters[slot][0][counter];
    let roots = frontier(run);
    if roots.len() != 2 || !roots.iter().all(|v| fresh_root(v) && count(v) == 0) {
        return false;
    }
    let Some(idle) = roots.iter().find(|v| tag(v) == "'Idle'") else {
        return false;
    };
    let Some(queued) = roots.iter().find(|v| tag(v) == "'Queued'") else {
        return false;
    };
    if !idle.quiescent
        || queued.quiescent
        || idle.counters != queued.counters
        || run
            .audit
            .nodes
            .values()
            .any(|v| v.root == idle.root && v.parent.is_some())
    {
        return false;
    }
    let mut ready = idle.machines.clone();
    ready[slot][0] = src.ready_state;
    if ready != queued.machines {
        return false;
    }
    let mut terminal = None;
    for (outcome, expected) in [
        (result, "E_INVARIANT_VIOLATED"),
        (safety, "E_OBLIGATION_LEAK"),
    ] {
        let Some(witness) = outcome
            .witnesses
            .iter()
            .find(|witness| witness.code == expected)
        else {
            return false;
        };
        let Some(i) = witness.runtime else {
            return false;
        };
        let Some(hit) = run.audit.hits.get(i) else {
            return false;
        };
        if terminal
            .replace(hit.node)
            .is_some_and(|prior| prior != hit.node)
        {
            return false;
        }
        let path = chain(run, hit.node);
        let [root, consume, observe] = path.as_slice() else {
            return false;
        };
        if !source_state(consume, 1, 1)
            || !source_state(observe, 1, 0)
            || root.root != queued.root
            || !observe.quiescent
            || !matches!(
                observe.actors.as_slice(),
                [(_, ActorPc::Done(ExitKind::Ok), ..)]
            )
        {
            return false;
        }
        if !matches!(hit.provenance.as_slice(),[StepProvenance::Source,StepProvenance::FlowPort{port_idx,..}] if model.ports[*port_idx].name=="observe")
        {
            return false;
        }
        if run.traces[i].steps.len() != 2
            || run.traces[i].steps[1].step != "inspect"
            || run.traces[i].steps[1].snapshot.as_ref() != Some(&observe.snapshot)
        {
            return false;
        }
        for v in [consume, observe] {
            if tag(v) != "'Delivering'"
                || count(v) != 1
                || v.snapshot.partition_obligations != [obl.fqn.clone()]
            {
                return false;
            }
        }
    }
    true
}

fn frontier(run: &Run) -> Vec<&Visit> {
    run.audit
        .roots
        .iter()
        .map(|k| &run.audit.nodes[k])
        .collect()
}

fn source_state(v: &Visit, events: u16, inflight: u8) -> bool {
    v.source.as_ref().is_some_and(|s| {
        s.events_spawned == events
            && s.slot_inflight == inflight
            && s.duplicates_used == 0
            && s.redeliveries_used == 0
            && !s.wave_had_crash
    })
}
fn dispatch_inputs(a: &Assessment<'_>, entry: &super::DeclId, lifted: bool) -> bool {
    let actor = &a.input.facts.actors[entry];
    let drivers = a.input.drivers(entry);
    let [source] = drivers.as_slice() else {
        return false;
    };
    let fields = a.input.effective.get(source);
    actor.target.name() == "handle"
        && actor.target.parent().is_some_and(|c| c.name() == "worker")
        && fields.resources("invokes") == std::slice::from_ref(&actor.target)
        && fields
            .resources("slots")
            .first()
            .is_some_and(|s| s.name() == "Lifecycle")
        && fields
            .resources("dispatch")
            .first()
            .is_some_and(|s| s.name() == "consume")
        && actor.active.iter().any(|id| id.name() == "broker_durable") != lifted
        && actor.lifted.iter().any(|id| id.name() == "broker_durable") == lifted
}

fn fresh_root(v: &Visit) -> bool {
    v.visited
        && v.parent.is_none()
        && source_state(v, 0, 0)
        && v.actors.is_empty()
        && v.snapshot.partition_obligations.is_empty()
}

fn broker_lift(files: &[Source], m: &super::CheckedModel) {
    let baseline = assess(m, None, ProofOptions::default(), &mut NullSolver);
    assert!(message_ok(&baseline, true));
    let actor = m.facts.actors.values().next().unwrap();
    let grant = actor
        .active
        .iter()
        .find(|id| id.name() == "broker_durable")
        .unwrap();
    let scratch = super::analyze(Snapshot::synthetic(files).unwrap())
        .result
        .unwrap()
        .with_lift(&BTreeSet::from([grant.clone()]))
        .unwrap();
    let variant = assess(&scratch, None, ProofOptions::default(), &mut NullSolver);
    assert!(consistent(&variant) && check_message(&variant, true, true));
    assert_eq!(baseline.inventory, variant.inventory);
    assert_eq!(baseline.warnings, variant.warnings);
    assert_eq!(baseline.outcomes, variant.outcomes);
    assert_eq!(only(&baseline).audit, only(&variant).audit);
    assert!(
        only(&baseline)
            .admission
            .as_ref()
            .unwrap()
            .active_relaxations
            .contains(&grant.kernel_key())
    );
    assert!(
        !only(&variant)
            .admission
            .as_ref()
            .unwrap()
            .active_relaxations
            .contains(&grant.kernel_key())
    );
    assert_eq!(scratch.lowered, m.lowered);
    assert_eq!(scratch.effective, m.effective);
    assert!(actor.active.contains(grant));
}

fn dispatch_edges(a: &Assessment<'_>, entry: &super::DeclId, safety: &Outcome, run: &Run) -> bool {
    let table = &a.input.graph.source.table;
    let Some(driver) = a.input.drivers(entry).first().and_then(|id| table.mark(id)) else {
        return false;
    };
    if !safety
        .witnesses
        .iter()
        .any(|w| w.code == "E_OBLIGATION_LEAK" && w.related.contains(&driver))
    {
        return false;
    }

    run.audit.nodes.values().any(|n| {
        let Some((parent, StepProvenance::FlowCrash { flow_idx: 0 }, edge)) = &n.parent else {
            return false;
        };
        edge.step == "inspect"
            && run.audit.nodes[parent].actors[0].1 == ActorPc::Step(0)
            && n.actors[0].1 == ActorPc::Done(ExitKind::Crashed)
    })
}
