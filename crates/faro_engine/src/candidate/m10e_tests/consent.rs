//! Count attempts on actual retry chains. Each resource has a separate
//! suppression bit. A different step, even at the same port, starts fresh.
use crate::{
    candidate::operational::{events::Cause, report::Report},
    check::e3::model::operational::Channel,
};
use std::collections::BTreeSet;

pub(super) fn check(id: &str, r: &Report) {
    if matches!(
        id,
        "consent.inline_third"
            | "consent.shared_third"
            | "consent.inline_two_resources"
            | "consent.shared_two_resources"
    ) {
        chain(r, if id.ends_with("resources") { 2 } else { 1 });
    }
    if matches!(
        id,
        "consent.flow_veto"
            | "consent.port_veto"
            | "consent.inactive"
            | "consent.no_grant"
            | "consent.clock_only"
            | "consent.reserved"
            | "consent.alias"
    ) {
        let suppressed = matches!(id, "consent.reserved" | "consent.alias");
        let mut count = 0;
        for e in &r.events.edges {
            let Some(row) = e.operands.as_ref().and_then(|a| a.disposition.as_ref()) else {
                continue;
            };
            if e.parent == 4 && matches!(e.cause, Cause::Call(Channel::Environment(_))) {
                count += 1;
                assert_eq!(row.suppressed.len(), usize::from(suppressed), "{id}");
            }
        }
        assert_eq!(
            count,
            if suppressed { 1 } else { 2 },
            "{id} {:?}",
            r.omissions
        );
    }
    if matches!(
        id,
        "consent.fresh" | "consent.changed" | "consent.other_port"
    ) {
        let mut found = false;
        for edge in &r.events.edges {
            let Some(row) = edge.operands.as_ref().and_then(|a| a.disposition.as_ref()) else {
                continue;
            };
            if row.pc == 1 && row.attempt == 1 {
                found = true;
                assert!(row.suppressed.is_empty());
                assert_eq!(
                    row.cumulative.resources.values().sum::<u8>(),
                    u8::from(row.remote.values().any(|&v| v))
                );
            }
        }
        assert!(found, "{id} {:?}", r.omissions);
    }
}

fn chain(r: &Report, width: usize) {
    let mut predecessor = BTreeSet::new();
    let mut combinations = vec![0; 3];
    for edge in &r.events.edges {
        let Cause::Call(channel) = &edge.cause else {
            continue;
        };
        let row = edge
            .operands
            .as_ref()
            .unwrap()
            .disposition
            .as_ref()
            .unwrap();
        assert_eq!(row.remote.len(), width);
        let mut prior = vec![];
        for (resource, &total) in &row.cumulative.resources {
            let applied = row.remote[resource];
            assert!(total <= 1);
            let earlier = total - u8::from(applied);
            prior.push(earlier);
            assert_eq!(row.suppressed.contains(resource), earlier == 1);
            if *channel == Channel::Ok {
                assert_eq!(total, 1);
            }
        }
        if matches!(channel, Channel::Environment(_)) {
            assert_eq!(row.local.values().copied().collect::<Vec<_>>(), [false]);
            combinations[usize::from(row.attempt - 1)] += 1;
            if row.attempt == 3 {
                predecessor.insert(prior);
            }
        }
    }
    assert_eq!(
        combinations,
        if width == 1 { [2, 3, 3] } else { [4, 9, 9] },
        "{:?}",
        r.omissions
    );
    assert_eq!(predecessor.len(), if width == 1 { 2 } else { 4 });
}

/// Direct decision probes. They do not change any admitted invocation.
pub(super) fn probes(input: &crate::candidate::CheckedModel, r: &Report) {
    use crate::candidate::operational::values::Value;
    history_probes(input, r);
    let table = r.directions.policies.values().next().unwrap();
    let step = &table.actors[0].steps[0];
    let plan = &table.effects[&(0, 0)];
    let resource = &plan.resources[0];
    for applied in [None, Some(false), Some(true)] {
        for equal in [None, Some(false), Some(true)] {
            for same in [false, true] {
                assert_eq!(
                    plan.suppresses(input, step, resource, same, applied, equal),
                    same && applied == Some(true) && equal == Some(true)
                );
            }
        }
    }
    let prior = [Value::Bool(true), Value::Int(1)];
    for different in [
        [Value::Int(1), Value::Bool(true)],
        [Value::Bool(true), Value::Int(2)],
        [Value::Bool(false), Value::Int(1)],
    ] {
        assert!(!plan.suppresses(
            input,
            step,
            resource,
            true,
            Some(true),
            Some(prior == different)
        ));
    }
    let different = (resource.0.clone(), vec!["sibling".into()]);
    assert!(!plan.suppresses(input, step, &different, true, Some(true), Some(true)));
}

/// Feed only the cursor an inconsistent continuation of an otherwise valid
/// retry. The checked route and evidence remain immutable throughout.
fn history_probes(input: &crate::candidate::CheckedModel, r: &Report) {
    use crate::{
        candidate::operational::{Reason, limits::EntryLedger, paths::Alternative, values::Value},
        check::e3::explore::effects::EffectCursor,
    };
    let paid = r
        .events
        .edges
        .iter()
        .find(|e| e.destination == Some(4))
        .unwrap();
    let prior = &paid
        .operands
        .as_ref()
        .unwrap()
        .disposition
        .as_ref()
        .unwrap()
        .cumulative;
    let retry = r
        .events
        .edges
        .iter()
        .find(|e| e.parent == 4 && matches!(e.cause, Cause::Call(Channel::Environment(_))))
        .unwrap();
    let operands = retry.operands.as_ref().unwrap();
    let alt = Alternative {
        bindings: operands.bindings.clone(),
        site: r.edges.first().unwrap().0.clone(),
        choice: operands.choice.clone(),
        space: operands.worlds.clone(),
        arm: operands.arm,
        key: operands.key.clone(),
        boundary_error: false,
        flow_reads: operands.reads.clone(),
    };
    let begin = |previous: Option<&crate::check::e3::explore::effects::History>, resident| {
        EffectCursor::start(
            input,
            r.runs[&retry.family].admission.as_ref().unwrap(),
            Some(&r.directions.policies[&retry.family]),
            retry.ready.as_ref().unwrap(),
            0,
            0,
            &alt,
            previous,
            resident,
        )
    };
    // Two UUID inputs per concrete world, no tracked outcome or locals.
    // The operation retains a scalar id, one store bit, one remote bit
    // and its cumulative count alongside the existing retry history.
    assert!(alt.space.iter().all(|world| world.inputs.len() == 2
        && world.locals.is_empty()
        && world.history.is_empty()
        && world.invocation.is_empty()));
    let allowance = 4096 - 4 - 2 * alt.space.len();
    assert!(matches!(
        begin(Some(prior), allowance + 1),
        Err(Reason::ProofBudget("live_slots", 4097, 4096))
    ));
    let start =
        |previous: Option<&crate::check::e3::explore::effects::History>| begin(previous, allowance);
    let mut cursor = start(Some(prior)).unwrap().unwrap();
    let mut work = EntryLedger::new(1_000_000);
    let mut local = 1;
    let row = cursor.next_paid(&mut work, &mut local).unwrap().unwrap();
    assert_eq!(row.suppressed.len(), 1);
    assert_eq!(row.cumulative, *prior);
    assert!(cursor.next_paid(&mut work, &mut local).unwrap().is_none());
    assert_eq!(local, 1);
    let mut other = prior.clone();
    other.key = vec![Value::Bool(true)];
    assert!(matches!(
        start(Some(&other)),
        Err(Reason::Unsupported("external_retry_keys"))
    ));
    other.clone_from(prior);
    other.actor = 1;
    assert!(matches!(
        start(Some(&other)),
        Err(Reason::Unsupported("external_retry_keys"))
    ));
    other.clone_from(prior);
    *other.resources.values_mut().next().unwrap() = 2;
    assert!(matches!(
        start(Some(&other)),
        Err(Reason::Unsupported("external_retry_history"))
    ));
    other.resources.clear();
    assert!(matches!(
        start(Some(&other)),
        Err(Reason::Unsupported("external_retry_history"))
    ));
    assert!(matches!(
        start(None),
        Err(Reason::Unsupported("external_retry_history"))
    ));
}

/// Force exhaustion immediately before the final choice in the checked
/// one- and two-axis products. The first vector was prepaid by the caller.
pub(super) fn suffix(input: &crate::candidate::CheckedModel, r: &Report, width: usize) {
    use crate::{
        candidate::operational::{limits::EntryLedger, paths::Alternative},
        check::e3::explore::effects::EffectCursor,
    };
    let edge = r
        .events
        .edges
        .iter()
        .find(|e| e.parent == 0 && matches!(e.cause, Cause::Call(Channel::Environment(_))))
        .unwrap();
    let operands = edge.operands.as_ref().unwrap();
    let alt = Alternative {
        bindings: operands.bindings.clone(),
        site: r.edges.first().unwrap().0.clone(),
        choice: operands.choice.clone(),
        space: operands.worlds.clone(),
        arm: operands.arm,
        key: operands.key.clone(),
        boundary_error: false,
        flow_reads: operands.reads.clone(),
    };
    let mut cursor = EffectCursor::start(
        input,
        r.runs[&edge.family].admission.as_ref().unwrap(),
        Some(&r.directions.policies[&edge.family]),
        edge.ready.as_ref().unwrap(),
        0,
        0,
        &alt,
        None,
        0,
    )
    .unwrap()
    .unwrap();
    let mut work = EntryLedger::new(1_000_000);
    work.begin(&edge.family.1, Some(edge.parent), Some(0));
    let paid = (1 << width) - 1;
    let mut local = 4097 - paid;
    for ordinal in 0..paid {
        assert_eq!(
            cursor
                .next_paid(&mut work, &mut local)
                .unwrap()
                .unwrap()
                .ordinal,
            ordinal
        );
    }
    let error = cursor.next_paid(&mut work, &mut local).unwrap_err();
    cursor.deny(&mut work, 0, 0, &error);
    let mut position = vec![0, 0, paid];
    position.extend(std::iter::repeat_n(1, width));
    assert_eq!(work.denied[0].position, position);
    assert_eq!(work.denied[0].end, 2);
}
