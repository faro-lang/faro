//! The entry consumes exactly the result value of a paid dispatch.
use super::Report;
use crate::candidate::operational::values::Value;
pub(super) fn check(id: &str, r: &Report) {
    if let Some(events) = match id {
        "sources.web_false1" => Some(1),
        "sources.web_false2" => Some(2),
        "sources.web_true1" => Some(3),
        "sources.web_true2" => Some(5),
        _ => None,
    } {
        let run = r.runs.values().next().unwrap();
        let model = run.admission.as_ref().unwrap();
        let state = r.events.states.values().next().unwrap();
        crate::check::e3::explore::event_checks::dispatch::webhook_budget(model, state, events);
    }
    let d = &r.events.deliveries;
    if id.starts_with("sources.bool_") {
        let expected = match id {
            "sources.bool_impossible" => [false, false],
            "sources.bool_either" => [true, true],
            _ => [false, true],
        };
        let ready = d.iter().filter(|e| e.channel == 0).collect::<Vec<_>>();
        assert_eq!(ready.len(), 2, "{id} {:?}", r.omissions);
        for (i, e) in ready.iter().enumerate() {
            assert_eq!(e.input["msg"], Value::Bool(i == 1));
            assert_eq!(e.accepted, expected[i]);
            assert_eq!(e.destination.is_some(), e.accepted);
            if let Some(n) = e.destination {
                assert_eq!(r.states[&(e.family.clone(), n)][0][0].inputs, e.input);
            }
        }
        if expected[1] {
            assert!(
                d.iter()
                    .any(|e| e.transient && e.accepted && e.input["msg"] == Value::Bool(true))
            );
        } else {
            assert!(!r.omissions.is_empty());
        }
    }
    if id.starts_with("sources.slot_") || id.starts_with("sources.pending_") {
        let declared = id.starts_with("sources.pending_");
        let ack = id.ends_with("_ack");
        let ordinary = id.ends_with("_ordinary");
        let active = d.iter().find(|e| e.channel == 0).unwrap();
        let k = (active.family.clone(), active.destination.unwrap());
        let state = &r.events.states[&k];
        let ss = state.source.as_ref().unwrap();
        assert_eq!(
            (
                ss.slot_pending,
                ss.slot_inflight,
                state.partition_obligations
            ),
            (1, 1, u64::from(declared))
        );
        let edge = r
            .events
            .edges
            .iter()
            .find(|e| {
                e.family == k.0
                    && e.after.actors[0].pc
                        == crate::check::e3::explore::ActorPc::Done(
                            crate::check::e3::explore::ExitKind::Ok,
                        )
            })
            .unwrap();
        let done = edge.after.source.as_ref().unwrap();
        assert_eq!(
            (
                done.slot_pending,
                done.slot_inflight,
                edge.after.partition_obligations
            ),
            (u8::from(!ack || !declared), 0, u64::from(declared && !ack))
        );
        if ack {
            assert!(
                !d.iter()
                    .any(|e| e.channel == 1 && Some(e.node) == edge.destination)
            );
        } else {
            assert!(d.iter().any(|e| e.channel == 1 && e.transient != ordinary));
        }
    }
}
