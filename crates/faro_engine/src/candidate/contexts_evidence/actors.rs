fn warning_ok(f: &super::core::Facts, actor: &Actor, idx: usize) -> bool {
    let d = &actor.decisions[idx];
    let mut found = f.warnings.iter().filter(
        |w| matches!(&w.remedy,Remedy::Inactive(r) if r.flow==actor.flow && r.decision==idx),
    );
    if d.active() || d.request.is_none() {
        return found.next().is_none();
    }
    let Some(w) = found.next() else { return false };
    w.code == "W_INACTIVE_GATE"
        && matches!(&w.remedy,Remedy::Inactive(r) if r.fallback==d.fallback)
        && found.next().is_none()
        && w.related_sites().next() == Some(&d.site.location)
        && w.related_sites()
            .nth(1)
            .is_some_and(|l| source_at(l) == actor.flow.name())
        && w.related_sites()
            .nth(2)
            .is_some_and(|l| source_at(l) == d.request.as_ref().unwrap().premises[0].name())
        && (d.field != "isolation"
            || source_at(&w.primary) == "serializable(relaxed_by: r)"
                && w.related_sites()
                    .last()
                    .is_some_and(|l| source_at(l) == "[r]"))
}
fn activation_ok(case: &Case, model: &CheckedModel) -> bool {
    let retry = case.group == "retry-activation";
    let dead = case.group == "dead-letter-activation";
    let (key, operation, premise) = if retry {
        ("retry_effect", "charge", "debit_once")
    } else if dead {
        ("dead_letter_failure", "dead_letter", "route_up")
    } else {
        ("external_failure", "notify", "mail_up")
    };
    let actor = model.facts.actors.values().next().unwrap();
    let grant = actor.local.iter().find(|i| i.name() == premise).unwrap();
    let clock = actor.local.iter().find(|i| i.name() == "clock_ok").unwrap();
    if case.label == "no-gate" {
        return no_gate_ok(model, actor, grant, retry);
    }
    let expected_active = matches!(case.label, "active" | "lifted" | "inherited");
    let mut cases = vec![(BTreeSet::new(), expected_active)];
    if case.label == "lifted" || retry {
        cases.push((BTreeSet::from([grant.clone()]), false));
        cases.push((BTreeSet::from([clock.clone()]), expected_active));
    }
    let valid = |f: &super::core::Facts, active: bool| {
        let a = &f.actors[&actor.flow];
        let Some((idx, d)) = a.decisions.iter().enumerate().find(|(_, d)| d.field == key) else {
            return false;
        };
        let Some(g) = &d.request else { return false };
        let veto = case.label == "veto" && !dead;
        let fallback = if retry {
            "repeat_possible"
        } else {
            "failure_possible"
        };
        let choice = if retry { "suppress" } else { "none" };
        if d.operation.name() != operation
            || d.active() != active
            || d.fallback != fallback
            || g.choice != choice
            || d.used != if active { choice } else { fallback }
            || g.premises != std::slice::from_ref(grant)
            || d.veto != veto.then(|| grant.clone()).into_iter().collect()
            || d.missing
                != (!a.active.contains(grant))
                    .then(|| grant.clone())
                    .into_iter()
                    .collect()
            || !warning_ok(f, a, idx)
            || a.ledger != actor.ledger
            || a.contribution != actor.contribution
        {
            return false;
        }
        effect_ok(model, f, &a.flow, d)
    };
    if !valid(&model.facts, expected_active) {
        return false;
    }
    for (lift, active) in cases {
        let Ok(f) = model.lift(&lift) else {
            return false;
        };
        if f.actors.values().any(|a| {
            a.lifted != lift
                || a.active != actor.ledger.members.difference(&lift).cloned().collect()
        }) || !valid(&f, active)
        {
            return false;
        }
    }
    let mut expected = BTreeSet::from([
        Claim::Safety(actor.flow.clone()),
        Claim::Escalation(actor.flow.clone()),
    ]);
    if retry {
        let port = model.lowered.calls[0].target.clone();
        let claim = Claim::Requirement(port, Guarantee::Idempotence);
        let a = assess(
            model,
            Some(&BTreeSet::from([claim.clone()])),
            ProofOptions::default(),
            &mut NullSolver,
        );
        if a.outcomes[&claim].reasons
            != BTreeSet::from([Reason::Unsupported("declared_requirement")])
        {
            return false;
        }
        expected.insert(claim);
    }
    if retry && expected_active && !unsupported(model, &actor.flow, "external_retry_keys") {
        return false;
    }
    if !retry && !expected_active && !unsupported(model, &actor.flow, "missing_failure_behavior") {
        return false;
    }
    inventory(model).requested == expected
}
fn billing_ok(case: &Case, model: &CheckedModel) -> bool {
    let a = model.facts.actors.values().next().unwrap();
    let id = |ns: &str, name: &str| {
        model
            .graph
            .source
            .table
            .declarations
            .keys()
            .find(|id| id.namespace == ["App", ns] && id.name() == name)
            .unwrap()
            .clone()
    };
    let local = id("Billing", "clock_ok");
    let link = id("Gateway", "link_ok");
    let audit = id("Gateway", "audit_ok");
    let clock = id("Gateway", "clock_ok");
    let explicit = matches!(case.label, "explicit" | "port-veto");
    let positive = match case.label {
        "local" => Some(vec![local.clone()]),
        "empty" => Some(vec![]),
        _ if explicit => Some(vec![clock.clone(), link.clone()]),
        _ => None,
    };
    let negative = if explicit || case.label == "excluded" {
        vec![link.clone()]
    } else {
        vec![]
    };
    let members = match case.label {
        "local" => BTreeSet::from([local.clone()]),
        "empty" => BTreeSet::new(),
        "excluded" => BTreeSet::from([local.clone(), audit.clone()]),
        _ if explicit => BTreeSet::from([clock.clone()]),
        _ => BTreeSet::from([local.clone(), audit.clone(), link.clone()]),
    };
    let veto = case.label == "port-veto";
    let mut written = vec![audit.clone(), clock.clone(), link.clone()];
    if veto {
        written.push(clock.clone());
    }
    let called = &model.lowered.calls[0].target;
    a.target == id("Gateway", "submit")
        && a.flow == id("Billing", "submit_bill")
        && a.local == [local]
        && a.contribution.positives == Some(written)
        && a.contribution.negatives == [clock.clone()]
        && a.contribution.members == BTreeSet::from([link, audit])
        && a.ledger.positives == positive
        && a.ledger.negatives == negative
        && a.ledger.members == members
        && a.active == members
        && called == &id("Billing", "record")
        && model.effective.get(called).values.get("relaxed_by")
            == Some(&Data::Premises(vec![Some(clock.clone())]))
        && model.effective.get(&a.flow).number("max_actors") == Some(1)
        && (!veto
            || a.decisions.iter().enumerate().any(|(idx, d)| {
                d.operation == a.target
                    && d.field == "external_failure"
                    && d.used == "failure_possible"
                    && d.veto == BTreeSet::from([clock.clone()])
                    && d.missing.is_empty()
                    && warning_ok(&model.facts, a, idx)
            }))
}
fn mixed_ok(model: &CheckedModel, crash: bool) -> bool {
    let mut seen = BTreeSet::new();
    for a in model.facts.actors.values() {
        let strict = a.flow.name() == "strict_flow";
        let r = a.local[0].clone();
        if r.name() != "r"
            || a.active != strict.then(|| r.clone()).into_iter().collect()
            || a.ledger.negatives != if strict { vec![] } else { vec![r.clone()] }
        {
            return false;
        }
        let mut keys = BTreeSet::new();
        for (i, d) in a
            .decisions
            .iter()
            .enumerate()
            .filter(|(_, d)| d.field == "isolation" || crash && d.field == "crash_model")
        {
            let iso = d.field == "isolation";
            let fallback = if iso {
                "read_committed"
            } else {
                "crash_between_steps"
            };
            let strong = if iso { "serializable" } else { "none" };
            if !keys.insert(d.field)
                || d.fallback != fallback
                || d.active() != strict
                || d.used != if strict { strong } else { fallback }
                || d.owner.name() != if iso { "db" } else { a.flow.name() }
                || !matches!(&d.request,Some(g) if g.premises==[r.clone()]&&g.choice==strong)
                || !warning_ok(&model.facts, a, i)
            {
                return false;
            }
        }
        if keys.len() != 1 + usize::from(crash)
            || model.effective.get(&a.flow).number("max_actors") != Some(2)
        {
            return false;
        }
        seen.insert(a.flow.name());
    }
    seen == BTreeSet::from(["strict_flow", "ordinary_flow"])
}
fn peers_ok(case: &Case, model: &CheckedModel) -> bool {
    if matches!(case.label, "strict-first" | "ordinary-first") {
        if !mixed_ok(model, true) {
            return false;
        }
        let entry = model
            .facts
            .actors
            .keys()
            .find(|id| {
                id.name()
                    == if case.label == "strict-first" {
                        "strict_flow"
                    } else {
                        "ordinary_flow"
                    }
            })
            .unwrap();
        return unsupported(model, entry, "mixed_crash_policy");
    }
    let actors = &model.facts.actors;
    let ((machine, ordinal), listed) = model.effective.timers.first_key_value().unwrap();
    if names(listed) != ["r", "s"] || actors.len() != 2 {
        return false;
    }
    let mut all = actors.keys().cloned().collect::<BTreeSet<_>>();
    match case.label {
        "unknown-actors" => {
            all.insert(machine.clone());
        }
        "empty-actors" => all.clear(),
        _ => {}
    }
    let actual = joint(actors, all.clone(), listed);
    if matches!(case.label, "unknown-actors" | "empty-actors") {
        return !actual.resolved && actual.inhibitors.is_empty() && actual.participants == all;
    }
    let common = case.label == "common-inhibitor";
    // Admission must retain both the singleton and joint alternatives.
    // The kernel cannot use the entry's inhibitor for the mixed execution.
    if !common
        && !actors
            .keys()
            .all(|id| unsupported(model, id, "mixed_timer_inhibition"))
    {
        return false;
    }
    if matches!(case.label, "finished" | "future") {
        let waiting = if case.label == "finished" { "B" } else { "A" };
        if !model.facts.callees.iter().any(|(step, port)| {
            port.name() == "wait_turn" && step.parent().is_some_and(|id| id.name() == waiting)
        }) || !participant_history(case, model, machine, *ordinal, &all, listed)
        {
            return false;
        }
    }
    let scratch = model.lift(&BTreeSet::from([listed[1].clone()])).unwrap();
    if !scratch
        .timer(&model.effective, machine, *ordinal, &all)
        .unwrap()
        .inhibitors
        .is_empty()
    {
        return false;
    }
    let expected = common.then(|| listed[1].clone()).into_iter().collect();
    actual.inhibitors == expected
        && actual.resolved
        && model.facts.timer(&model.effective, machine, *ordinal, &all) == Some(actual)
        && actors.iter().all(|(id, actor)| {
            let desired = if id.name() == "B" {
                BTreeSet::from([listed[1].clone()])
            } else if common {
                listed.iter().cloned().collect()
            } else {
                BTreeSet::from([listed[0].clone()])
            };
            actor.active == desired
                && model
                    .facts
                    .timer(
                        &model.effective,
                        machine,
                        *ordinal,
                        &BTreeSet::from([id.clone()]),
                    )
                    .unwrap()
                    .inhibitors
                    == desired
        })
}
// The mixed model remains unsupported. In a separate scratch execution
// lifting both inhibitors, observe the same actors before and after a step.
// Never use the lifted trace as a witness for the original timer policy.
fn participant_history(
    case: &Case,
    original: &CheckedModel,
    machine: &DeclId,
    ordinal: usize,
    all: &BTreeSet<DeclId>,
    listed: &[DeclId],
) -> bool {
    use crate::check::e3::explore::{ActorPc, ExitKind, StepProvenance};
    let removed = listed.iter().cloned().collect::<BTreeSet<_>>();
    let scratch = super::analyze(Snapshot::synthetic(&case.files).unwrap())
        .result
        .unwrap()
        .with_lift(&removed)
        .unwrap();
    let a = assess(&scratch, None, ProofOptions::default(), &mut NullSolver);
    let original_policy = original
        .facts
        .timer(&original.effective, machine, ordinal, all)
        .unwrap();
    let scratch_policy = scratch
        .facts
        .timer(&scratch.effective, machine, ordinal, all)
        .unwrap();
    if !original_policy.resolved
        || !original_policy.inhibitors.is_empty()
        || !scratch_policy.resolved
        || !scratch_policy.inhibitors.is_empty()
        || original_policy.participants != *all
        || scratch_policy.participants != *all
        || a.runs.len() != 2
        || a.inventory != inventory(original)
    {
        return false;
    }
    a.runs.values().all(|run| {
        let Ok(m) = &run.admission else {
            return false;
        };
        let Some(slot) = m
            .machines
            .iter()
            .position(|def| def.fqn == machine.kernel_key())
        else {
            return false;
        };
        let timer_seen = run.audit.nodes.values().any(|node| {
            let Some((_, StepProvenance::Timer { machine_idx }, _)) = &node.parent else {
                return false;
            };
            *machine_idx == slot
        });
        if run.explored != *all || !timer_seen {
            return false;
        }
        // Both worlds must be present at this precise scheduling boundary.
        // BFS can merge the expiry edge into an already visited state.
        let mut states = BTreeSet::new();
        for node in run
            .audit
            .nodes
            .values()
            .filter(|n| n.visited && n.actors.len() == 2)
        {
            let mut observed = BTreeSet::new();
            for (flow, pc, ..) in &node.actors {
                let Some(id) = a.reverse.get(&m.flows[usize::from(*flow)].fqn) else {
                    return false;
                };
                let expected = match (case.label, id.name()) {
                    ("finished", "A") => ActorPc::Done(ExitKind::Ok),
                    ("finished", "B") | ("future", "A") => ActorPc::Step(1),
                    ("future", "B") => ActorPc::Step(0),
                    _ => return false,
                };
                if pc == &expected {
                    observed.insert((*id).clone());
                }
            }
            if observed == original_policy.participants && observed == scratch_policy.participants {
                let state = usize::from(node.machines[slot][0]);
                states.insert(m.machines[slot].states[state].as_str());
            }
        }
        states == BTreeSet::from(["'Open'", "'Done'"])
    })
}
fn unsupported(model: &CheckedModel, entry: &DeclId, reason: &'static str) -> bool {
    let claim = Claim::Safety(entry.clone());
    let a = assess(
        model,
        Some(&BTreeSet::from([claim.clone()])),
        ProofOptions::default(),
        &mut NullSolver,
    );
    let o = &a.outcomes[&claim];
    let run = &a.runs[entry];
    o.status == evidence::Status::Unknown
        && o.witnesses.is_empty()
        && o.reasons
            == if reason == "mixed_crash_policy" {
                BTreeSet::from([
                    Reason::Unsupported("mixed_crash_policy"),
                    Reason::Unsupported("mixed_datastore_policy"),
                ])
            } else {
                BTreeSet::from([Reason::Unsupported(reason)])
            }
        && run.selected == model.facts.actors.keys().cloned().collect()
        && run.explored.is_empty()
}
fn static_ok(case: &Case, model: &CheckedModel) -> bool {
    if case.label == "external-transaction" {
        return model.facts.warnings.iter().any(|w| {
            w.code == case.code
                && source_at(&w.primary) == "s:c.send()"
                && w.related_sites().map(source_at).eq(["db", "send"])
        });
    }
    if matches!(case.label, "ordinary-exclusion" | "omitted-writers") {
        return mixed_ok(model, false)
            && model
                .facts
                .actors
                .keys()
                .all(|id| unsupported(model, id, "mixed_datastore_policy"));
    }
    let store = model
        .effective
        .fields
        .keys()
        .find(|id| id.name() == "db")
        .unwrap();
    let f = model.effective.get(store);
    if f.word("isolation") != Some("read_committed")
        || model
            .facts
            .warnings
            .iter()
            .any(|w| w.code == "W_INACTIVE_GATE")
    {
        return false;
    }
    match f.producers.get("isolation") {
        None => case.label == "omitted-isolation",
        Some(Producer::Written(i)) => {
            let a = &model.lowered.expansion.arena;
            case.label != "omitted-isolation"
                && a.frames[a.fields[*i].frame].parent.is_some()
                    == (case.label == "composed-read-committed")
        }
        _ => false,
    }
}

fn effect_ok(
    model: &CheckedModel,
    f: &super::core::Facts,
    flow: &DeclId,
    d: &super::activation::Decision,
) -> bool {
    let Some(g) = &d.request else { return false };
    let grant = &g.premises[0];
    let retry = d.field == "retry_effect";
    let active = d.active();
    let fields = model.effective.get(&d.owner);
    if !matches!(fields.values.get("relaxed_by"),Some(Data::Premises(list)) if list.contains(&Some(grant.clone())))
    {
        return false;
    }
    if d.field == "dead_letter_failure" {
        return d.operation.parent() == Some(d.owner.clone())
            && d.owner.name() == "Topic"
            && g.dlq.as_ref().is_some_and(|id| {
                id.name() == "DeadLetters" && same_route(id, fields.values.get("dlq"))
            })
            && model.lowered.products[&d.owner].ports[&d.operation].failure_gap;
    }
    if d.owner != d.operation
        || g.resources.len() != 1
        || g.resources[0].path.segments != [if retry { "psp" } else { "smtp" }]
        || fields.values.get("external") != Some(&Data::Labels(g.resources.clone()))
    {
        return false;
    }
    let sig = &f.signatures[&d.owner];
    if !retry {
        return sig.env.is_empty() && model.lowered.ports[&d.owner].env == Some(vec![]);
    }
    let mut repeats = BTreeSet::from([
        History::Unapplied,
        History::AppliedDifferent,
        History::AppliedUnknownKey,
        History::UnknownApplication,
    ]);
    if !active {
        repeats.insert(History::AppliedEqual);
    }
    g.keys == [0]
        && fields.values.get("idempotent_by") == Some(&Data::Inputs(vec![0]))
        && d.repeats.as_ref() == Some(&repeats)
        && !d.suppresses(false, Some(true), Some(true))
        && sig.env.keys().eq(["'Timeout'"])
        && f.retries[flow]
            .values()
            .any(|r| r.attempts == 2 && r.tags == ["'Timeout'"])
}

fn no_gate_ok(model: &CheckedModel, actor: &Actor, grant: &DeclId, retry: bool) -> bool {
    let port = &model.lowered.calls[0].target;
    let f = model.effective.get(port);
    if !matches!(f.values.get("relaxed_by"),Some(Data::Premises(list)) if list.contains(&Some(grant.clone())))
    {
        return false;
    }
    for lift in [BTreeSet::new(), BTreeSet::from([grant.clone()])] {
        let facts = model.lift(&lift).unwrap();
        let a = &facts.actors[&actor.flow];
        if a.active.contains(grant) != lift.is_empty()
            || a.decisions
                .iter()
                .any(|d| d.request.is_some() || d.field == "external_failure")
        {
            return false;
        }
        let Some(d) = a.decisions.iter().find(|d| d.field == "retry_effect") else {
            return false;
        };
        if d.used != "repeat_possible"
            || !d
                .repeats
                .as_ref()
                .is_some_and(|r| r.len() == 5 && r.contains(&History::AppliedEqual))
        {
            return false;
        }
        let tag = if retry { "'Timeout'" } else { "'Down'" };
        if !facts.signatures[port].env.keys().eq([tag]) {
            return false;
        }
    }
    inventory(model)
        .requested
        .contains(&Claim::Requirement(port.clone(), Guarantee::Idempotence))
        == retry
}
