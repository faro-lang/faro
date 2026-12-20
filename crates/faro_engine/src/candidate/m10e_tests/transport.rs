//! Publication is distinct from a later delivery.
use crate::{
    candidate::operational::{events::Cause, report::Report},
    check::e3::model::operational::Channel,
};
pub(super) fn publish(r: &Report) {
    let table = r
        .directions
        .policies
        .values()
        .next()
        .unwrap_or_else(|| panic!("{:?}", r.omissions));
    let broker = table.effects[&(0, 0)].broker.as_ref().unwrap();
    assert_eq!(broker.role, "publish");
    assert_eq!(broker.triggers.len(), 7);
    let mut seen = vec![];
    for event in &r.events.edges {
        let Cause::Call(channel) = &event.cause else {
            continue;
        };
        let row = event
            .operands
            .as_ref()
            .unwrap()
            .disposition
            .as_ref()
            .unwrap();
        assert!(row.local.is_empty());
        assert_eq!(row.remote.len(), 1);
        let m = broker.machine;
        let before = &event.ready.as_ref().unwrap().machine_states[m];
        let after = &event.after.machine_states[m];
        assert_eq!(before[1], after[1]);
        seen.push((
            before[0],
            *channel == Channel::Ok,
            row.publication,
            after[0],
        ));
    }
    assert_eq!(
        seen,
        vec![
            (0, true, true, 1),
            (0, false, false, 0),
            (0, false, true, 1),
            (1, true, true, 1),
            (1, false, false, 1),
            (1, false, true, 1)
        ],
        "{:?}",
        r.omissions
    );
}

pub(super) fn responses(id: &str, r: &Report) {
    if !matches!(
        id,
        "transport.ack" | "transport.terminal_ack" | "transport.nack" | "transport.nack_three"
    ) {
        return;
    }
    let ack = id.ends_with("ack") && !id.ends_with("nack");
    let mut failures = 0;
    let mut success = vec![];
    let mut cap = false;
    for e in &r.events.edges {
        let Cause::Call(channel) = &e.cause else {
            continue;
        };
        let plan = &r.directions.policies[&e.family].effects[&(0, 0)];
        let broker = plan.broker.as_ref().unwrap();
        let m = broker.machine;
        let before = e.ready.as_ref().unwrap();
        let count = before.machine_counters[m][0][0];
        let lifecycle = &r.runs[&e.family].admission.as_ref().unwrap().machines[m];
        let name = |n: u8| lifecycle.states[usize::from(n)].trim_matches('\'');
        assert_eq!(name(before.machine_states[m][0]), "Delivering");
        assert_eq!(
            before.partition_obligations != 0,
            id != "transport.terminal_ack"
        );
        let row = e.operands.as_ref().unwrap().disposition.as_ref().unwrap();
        assert!(!row.publication);
        match channel {
            Channel::Environment(tag) => {
                failures += 1;
                assert_eq!(tag, "'BrokerUnavailable'");
                assert!(row.unresolved && e.destination.is_none() && e.applied.is_none());
                assert_eq!(e.after.machine_states, before.machine_states);
                assert_eq!(e.after.partition_obligations, before.partition_obligations);
                assert!(
                    !r.runs[&e.family]
                        .audit
                        .validated
                        .iter()
                        .any(|(hit, _, _)| hit.event == e.id)
                );
            }
            Channel::Ok => {
                success.push(count);
                assert_eq!(
                    name(e.after.machine_states[m][0]),
                    if ack { "Acked" } else { "Queued" }
                );
                assert_eq!(e.after.partition_obligations == 0, ack);
            }
            Channel::Logic(tag) => {
                assert_eq!(tag, "'MaxRetriesExhausted'");
                assert_eq!(count, 3);
                cap = true;
                assert_eq!(e.after.machine_states, before.machine_states);
            }
        }
    }
    assert!(
        failures > 0 && success.contains(&1),
        "{id} {success:?} {:?}",
        r.omissions
    );
    assert_eq!(cap, id == "transport.nack_three");
    if cap {
        assert!(success.contains(&2));
    }
}

// These are classified observations, never synthetic kernel events.
#[derive(Clone, Copy)]
enum Observation {
    Accepted(char, u8),
    Dispatch(char),
    Lost(char),
    NotAccepted,
    HandlerRetry,
    LostAck,
    Ack,
    Completed,
    Handoff,
    Exhausted,
    Crash,
}

#[derive(Default, Debug, PartialEq, Eq)]
struct Counts {
    deliveries: std::collections::BTreeMap<char, usize>,
    inverted: Vec<(char, char)>,
    lost_without_dispatch: Vec<char>,
}

fn classify(events: &[Observation]) -> Counts {
    let mut result = Counts::default();
    let mut order = Vec::new();
    for &event in events {
        match event {
            Observation::Accepted(id, partition) => {
                assert!(result.deliveries.insert(id, 0).is_none());
                order.push((id, partition));
            }
            Observation::Dispatch(id) => {
                if result.deliveries[&id] == 0 {
                    let i = order.iter().position(|&(k, _)| k == id).unwrap();
                    for &(later, partition) in &order[i + 1..] {
                        if partition == order[i].1 && result.deliveries[&later] != 0 {
                            result.inverted.push((id, later));
                        }
                    }
                }
                *result.deliveries.get_mut(&id).unwrap() += 1;
            }
            Observation::Lost(id) => {
                if result.deliveries[&id] == 0 {
                    result.lost_without_dispatch.push(id);
                }
            }
            Observation::NotAccepted
            | Observation::HandlerRetry
            | Observation::LostAck
            | Observation::Ack
            | Observation::Completed
            | Observation::Handoff
            | Observation::Exhausted
            | Observation::Crash => {}
        }
    }
    result
}

pub(super) fn examples() {
    use Observation::{Accepted, Dispatch};
    let a = Accepted('A', 1);
    let b = Accepted('B', 1);
    let da = Dispatch('A');
    let db = Dispatch('B');
    assert_eq!(classify(&[Observation::NotAccepted]), Counts::default());
    let pending = classify(&[a]);
    assert_eq!(pending.deliveries[&'A'], 0);
    assert!(pending.lost_without_dispatch.is_empty());
    assert_eq!(
        classify(&[a, Observation::Lost('A')]).lost_without_dispatch,
        ['A']
    );
    let once = classify(&[
        a,
        da,
        Observation::HandlerRetry,
        Observation::Completed,
        Observation::Ack,
        Observation::Handoff,
        Observation::Exhausted,
    ]);
    assert_eq!(once.deliveries[&'A'], 1);
    assert_eq!(classify(&[a, da, Observation::Crash]).deliveries[&'A'], 1);
    assert_eq!(
        classify(&[a, da, Observation::LostAck, da]).deliveries[&'A'],
        2
    );
    // A publish retry accepted twice is two identities, even for equal payloads.
    let reversed = classify(&[a, b, db, da]);
    assert_eq!(reversed.deliveries, [('A', 1), ('B', 1)].into());
    assert_eq!(reversed.inverted, [('A', 'B')]);
    let aba = classify(&[a, b, da, db, da]);
    assert!(aba.inverted.is_empty());
    assert_eq!(aba.deliveries, [('A', 2), ('B', 1)].into());
    assert!(classify(&[a, Accepted('B', 2), db, da]).inverted.is_empty());
}

/// Both quiescence hits must refer to the same unacknowledged message,
/// not two different prefixes with similar aggregate outcomes.
pub(super) fn dispatched(r: &Report) {
    use crate::check::e3::explore::{ActorPc, ExitKind};
    let deliveries = r
        .events
        .deliveries
        .iter()
        .filter(|d| d.accepted)
        .collect::<Vec<_>>();
    let [delivery] = deliveries.as_slice() else {
        panic!("one delivery")
    };
    let family = &delivery.family;
    let run = &r.runs[family];
    let machine = &run.admission.as_ref().unwrap().machines[0];
    let tag = |n: u8| machine.states[usize::from(n)].trim_matches('\'');
    let state = |node| &r.events.states[&(family.clone(), node)];
    let mut roots = std::collections::BTreeSet::new();
    for &node in &run.audit.roots {
        let start = state(node);
        assert!(start.actors.is_empty());
        assert_eq!(start.machine_states[0].len(), 2);
        assert_eq!(tag(start.machine_states[0][1]), "Idle");
        assert_eq!(start.machine_counters[0], [vec![0], vec![0]]);
        roots.insert(tag(start.machine_states[0][0]));
    }
    assert_eq!(roots, std::collections::BTreeSet::from(["Idle", "Queued"]));
    assert_eq!(tag(state(delivery.node).machine_states[0][0]), "Queued");
    let received = delivery.destination.unwrap();
    let msg = state(received);
    assert_eq!(msg.actors.len(), 1);
    assert_eq!(
        msg.machine_states[0]
            .iter()
            .copied()
            .map(tag)
            .collect::<Vec<_>>(),
        ["Delivering", "Idle"]
    );
    assert_eq!(msg.machine_counters[0], [vec![1], vec![0]]);
    assert_ne!(msg.partition_obligations, 0);
    let ok = r
        .events
        .edges
        .iter()
        .find(|e| {
            &e.family == family
                && e.parent == received
                && matches!(e.cause, Cause::Call(Channel::Ok))
        })
        .unwrap();
    let node = ok.destination.unwrap();
    assert!(run.audit.nodes[&node].quiescent);
    let end = state(node);
    assert_eq!(end.actors[0].pc, ActorPc::Done(ExitKind::Ok));
    assert_eq!(end.partition_obligations, msg.partition_obligations);
    assert_eq!(end.machine_states, msg.machine_states);
    assert_eq!(end.machine_counters, msg.machine_counters);
    let src = end.source.as_ref().unwrap();
    assert_eq!(
        (
            src.events_spawned,
            src.duplicates_used,
            src.redeliveries_used,
            src.slot_pending,
            src.slot_inflight
        ),
        (1, 0, 0, 1, 0)
    );
    assert!(!src.wave_had_crash);
    for expected in ["E_OBLIGATION_LEAK", "E_INVARIANT_VIOLATED"] {
        assert!(
            run.audit
                .witnesses
                .iter()
                .any(|(hit, cex, _)| hit.node == node && cex.code == expected)
        );
    }
}
