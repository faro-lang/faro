//! Exercise original and duplicate completion in each order. The predecessor
//! for each pair is a reached state with two active attempts in the same slot.
use super::Report;
use crate::check::e3::explore::{ActorPc, ExitKind};
use std::collections::BTreeSet;

pub(super) fn check(id: &str, r: &Report) {
    match id {
        "sources.mixed" | "sources.mixed_crash" => mixed(r, id.ends_with("crash")),
        "sources.wave_retry"
        | "sources.retry_forced"
        | "sources.wave_direct"
        | "sources.wave_caught"
        | "sources.goto_env"
        | "sources.goto_logic"
        | "sources.goto_ok"
        | "sources.wave_forced" => single(id, r),
        "sources.after_done" => {
            assert!(r.events.deliveries.iter().any(|d| d.channel == 2
                && d.accepted
                && r.runs[&d.family].audit.nodes[&d.node].quiescent));
        }
        "sources.ordinary" => {
            let d = r.events.deliveries.iter().find(|d| d.channel == 1).unwrap();
            let state = &r.events.states[&(d.family.clone(), d.destination.unwrap())];
            assert!(!d.transient);
            assert_eq!(state.machine_counters[0][0][0], 2);
            assert_eq!(state.source.as_ref().unwrap().redeliveries_used, 1);
        }
        "sources.guard_open" => assert!(r.runs.values().any(|run| {
            run.audit
                .validated
                .iter()
                .any(|(_, code, _)| *code == "E_COUNTER_OVERFLOW")
        })),
        "sources.no_counter" => assert!(
            r.events
                .deliveries
                .iter()
                .any(|d| d.channel == 1 && d.transient)
        ),
        _ => {}
    }
}
fn single(id: &str, r: &Report) {
    let replay = matches!(id, "sources.goto_env" | "sources.wave_retry");
    let retry = matches!(id, "sources.wave_retry" | "sources.retry_forced");
    let mut restarted = false;
    let mut qualified = false;
    let mut completed = false;
    let mut success = false;
    for edge in &r.events.edges {
        let ss = edge.after.source.as_ref().unwrap();
        let a = &edge.after.actors[0];
        let before = &r.events.states[&(edge.family.clone(), edge.parent)].actors[0];
        if matches!(a.pc, ActorPc::Done(_)) {
            completed = true;
            if a.pc == ActorPc::Done(ExitKind::Ok) && before.attempt == 2 {
                success = true;
            }
            qualified |= ss.last_wave_callee_env;
            assert_eq!(ss.slot_inflight, 0);
            assert!(!a.retry_callee_env && !a.had_callee_env);
            assert_eq!(
                ss.last_wave_callee_env,
                replay && matches!(a.pc, ActorPc::Done(ExitKind::EnvErr(_))),
                "{id}"
            );
        } else if a.attempt == 2 {
            restarted = true;
            assert_eq!(a.retry_callee_env, replay);
            assert!(!ss.last_wave_callee_env && ss.slot_inflight == 1);
        } else if id.starts_with("sources.goto_") {
            assert!(a.had_callee_env && !ss.last_wave_callee_env);
        }
    }
    assert!(completed, "{id} {:?}", r.omissions);
    assert_eq!(restarted, retry, "{id}");
    assert_eq!(qualified, replay, "{id}");
    assert_eq!(success, id == "sources.wave_retry");
    assert_eq!(
        r.events.deliveries.iter().any(|d| d.transient),
        replay,
        "{id}"
    );
}
fn mixed(r: &Report, crash: bool) {
    let mut orders = BTreeSet::new();
    for d in r
        .events
        .deliveries
        .iter()
        .filter(|d| d.channel == 2 && d.accepted)
    {
        let Some(node) = d.destination else { continue };
        let state = &r.events.states[&(d.family.clone(), node)];
        if state.actors.len() != 2
            || state
                .actors
                .iter()
                .any(|a| matches!(a.pc, ActorPc::Done(_)))
        {
            continue;
        }
        let source = state.source.as_ref().unwrap();
        assert_eq!(
            (
                source.slot_inflight,
                source.duplicates_used,
                source.events_spawned
            ),
            (1, 1, 1)
        );
        for first in r
            .events
            .edges
            .iter()
            .filter(|e| e.family == d.family && e.parent == node)
        {
            let middle = first.after.source.as_ref().unwrap();
            assert_eq!(middle.slot_inflight, 1);
            let qual = matches!(
                first.after.actors[first.actor].pc,
                ActorPc::Done(ExitKind::EnvErr(_))
            );
            let fault = first.after.actors[first.actor].pc == ActorPc::Done(ExitKind::Crashed);
            assert_eq!(
                (middle.last_wave_callee_env, middle.wave_had_crash),
                (qual, fault)
            );
            for second in r
                .events
                .edges
                .iter()
                .filter(|e| e.family == d.family && Some(e.parent) == first.destination)
            {
                assert_ne!(first.actor, second.actor);
                let last = second.after.source.as_ref().unwrap();
                let exit = &second.after.actors[second.actor].pc;
                let final_qual = matches!(exit, ActorPc::Done(ExitKind::EnvErr(_)));
                let final_crash = exit == &ActorPc::Done(ExitKind::Crashed);
                assert_eq!(
                    (
                        last.slot_inflight,
                        last.last_wave_callee_env,
                        last.wave_had_crash
                    ),
                    (0, qual || final_qual, fault || final_crash)
                );
                if qual == final_qual || crash != (fault || final_crash) {
                    continue;
                }
                let replay = r.events.deliveries.iter().any(|e| {
                    e.family == d.family && Some(e.node) == second.destination && e.transient
                });
                assert_eq!(replay, !crash);
                orders.insert((first.actor, qual));
            }
        }
    }
    assert_eq!(orders.len(), 4, "{orders:?} {:?}", r.omissions);
}
