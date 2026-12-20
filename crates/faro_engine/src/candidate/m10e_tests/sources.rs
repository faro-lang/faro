//! Independent source graph, work and witness assertions.
use crate::candidate::operational::report::Report;

mod failures;
mod inputs;
mod waves;
#[allow(clippy::too_many_lines)]
pub(super) fn check(id: &str, r: &Report, input: &crate::candidate::CheckedModel) {
    waves::check(id, r);
    inputs::check(id, r);
    failures::check(id, r, input);
    if !(matches!(
        id,
        "sources.closed"
            | "sources.escape"
            | "sources.crash_escape"
            | "sources.wave_forced"
            | "sources.before_replay"
            | "sources.precondition"
            | "sources.overflow"
            | "sources.replay"
            | "sources.bool_checked"
            | "transport.dispatched"
    ) || id.starts_with("bounds.delivery_"))
    {
        return;
    }
    let w = r.ledgers.values().next().unwrap();
    let e = &r.events;
    let hits = r
        .runs
        .values()
        .flat_map(|run| run.audit.validated.iter().map(|(_, code, _)| *code))
        .collect::<Vec<_>>();
    assert_eq!(
        (w.descriptors, w.seed_assignments, e.roots),
        (2, 0, 2),
        "{id} {:?}",
        r.omissions
    );
    match id {
        "sources.closed" => {
            assert_eq!(
                (w.states, w.total(), e.edges.len(), e.deliveries.len()),
                (5, 21, 4, 2),
                "{:?}",
                r.omissions
            );
            assert_eq!(hits, ["E_OBLIGATION_LEAK"]);
            assert_eq!(e.inescapable.len(), 1);
            let d = e.inescapable.first().unwrap();
            assert_eq!(d.1, 4);
            let state = &e.states[d];
            let ss = state.source.as_ref().unwrap();
            assert_eq!(
                (
                    ss.slot_pending,
                    ss.slot_inflight,
                    ss.redeliveries_used,
                    ss.last_wave_callee_env,
                    ss.wave_had_crash
                ),
                (1, 0, 0, true, false)
            );
            assert_eq!(state.machine_counters[0][0][0], 1);
            let replay = &e.deliveries[1];
            assert_eq!(
                (replay.transient, replay.merged, replay.destination),
                (true, true, Some(3))
            );
        }
        "sources.escape" => {
            assert!(e.inescapable.is_empty() && !e.deferred.is_empty());
        }
        "sources.crash_escape" => {
            assert!(
                !e.inescapable.is_empty()
                    && hits.iter().filter(|&&c| c == "E_OBLIGATION_LEAK").count() >= 2
            );
        }
        "sources.before_replay" => {
            assert!(e.inescapable.is_empty() && !w.denied.is_empty());
        }
        "sources.wave_forced" => {
            assert!(e.inescapable.is_empty());
            assert_eq!(hits, ["E_OBLIGATION_LEAK"]);
            assert_eq!((w.states, w.total()), (4, 16));
        }
        "sources.overflow" => assert_eq!(hits, ["E_COUNTER_OVERFLOW"]),
        "sources.precondition" | "sources.replay" => assert!(
            hits.contains(&"E_REQUIRES_VIOLATED"),
            "{id} {hits:?} {:?}",
            r.omissions
        ),
        "sources.bool_checked" => assert_eq!(
            e.deliveries
                .iter()
                .filter(|d| d.node == 1)
                .map(|d| d.accepted)
                .collect::<Vec<_>>(),
            [false, true],
            "{:?}",
            r.omissions
        ),
        "transport.dispatched" => {
            assert!(
                hits.contains(&"E_OBLIGATION_LEAK") && hits.contains(&"E_INVARIANT_VIOLATED"),
                "{hits:?} {:?}",
                r.omissions
            );
        }
        _ => {
            let n = id
                .strip_prefix("bounds.delivery_")
                .unwrap()
                .parse::<usize>()
                .unwrap();
            assert_eq!(w.typed, n.min(4093));
            assert_eq!(e.deliveries.len(), 1 + n.min(4093));
            assert_eq!(e.deliveries.iter().filter(|d| d.accepted).count(), 1);
            assert_eq!(
                w.denied
                    .iter()
                    .any(|s| s.kind == "delivery" && s.position == [1, 0, 4094] && s.end == 4095),
                n == 4094
            );
        }
    }
}
