//! Walk actual peer interleavings to the two consecutive conflicts. The
//! second snapshot must observe the first committed peer effect.
use super::{ActorPc, Cause, Channel, ExitKind, Report};

pub(in crate::candidate::m10e_tests) fn check(id: &str, r: &Report) {
    if id.starts_with("retries.conflict_") {
        conflict(id, r);
    }
    if matches!(
        id,
        "retries.lock_max"
            | "retries.lock_on"
            | "retries.lock_max_shared"
            | "retries.lock_on_shared"
            | "retries.nested"
            | "retries.override"
    ) {
        locks(id, r);
    }
}
fn conflict(id: &str, r: &Report) {
    let twice = id.contains("_twice_");
    let (family, run) = r
        .runs
        .iter()
        .find(|(f, _)| f.0 != f.1)
        .unwrap_or_else(|| panic!("{id} {:?}", r.omissions));
    let model = run.admission.as_ref().unwrap();
    let strict = usize::from(family.0.name() != "strict_flow");
    let mut node = *run
        .audit
        .roots
        .iter()
        .find(|&&n| r.events.states[&(family.clone(), n)].actors.len() == 2)
        .unwrap();
    let schedule = [
        strict,
        1 - strict,
        1 - strict,
        strict,
        strict,
        1 - strict,
        1 - strict,
        strict,
    ];
    for (i, &actor) in schedule.iter().enumerate() {
        if !twice && (5..=6).contains(&i) {
            continue;
        }
        let edge = r
            .events
            .edges
            .iter()
            .find(|e| {
                e.family == *family
                    && e.parent == node
                    && e.actor == actor
                    && if i == 3 || twice && i == 7 {
                        matches!(e.cause, Cause::Conflict)
                    } else {
                        e.cause == Cause::Call(Channel::Ok)
                    }
            })
            .unwrap_or_else(|| panic!("{id} at {node} actor {actor} step {i} {:?}", r.omissions));
        node = edge.destination.unwrap();
        let a = &edge.after.actors[actor];
        assert_eq!(
            model.flows[usize::from(a.flow_idx)].name,
            if strict == actor {
                "strict_flow"
            } else {
                "ordinary_flow"
            }
        );
        match i {
            0 | 4 => {
                let tx = a.active_tx.as_ref().unwrap();
                let snapshot = tx.read_snapshot.as_ref().unwrap();
                assert_eq!(snapshot.states[0].2, u8::from(i == 4));
                assert_eq!(a.tx_attempt, if i == 0 { 1 } else { 2 });
            }
            2 | 6 => assert_eq!(edge.after.machine_states[0][0], if i == 2 { 1 } else { 2 }),
            3 => {
                assert_eq!((&a.pc, a.tx_attempt), (&ActorPc::Step(0), 2));
                assert!(
                    a.active_tx.is_none()
                        && edge.after.implicit_row_locks.iter().all(Option::is_none)
                );
                assert_eq!(edge.after.machine_states[0][0], 1);
            }
            7 => {
                let exit = if twice {
                    ExitKind::EnvErr("'SerializationConflict'".into())
                } else {
                    ExitKind::Ok
                };
                assert_eq!(a.pc, ActorPc::Done(exit));
                assert!(a.active_tx.is_none());
            }
            _ => {}
        }
    }
}

fn locks(id: &str, r: &Report) {
    let custom = matches!(id, "retries.override" | "retries.nested");
    let mut reached = [0; 2];
    for e in &r.events.edges {
        let Cause::Call(Channel::Environment(tag)) = &e.cause else {
            continue;
        };
        let before = &e.ready.as_ref().unwrap().actors[0];
        let ActorPc::Step(pc) = before.pc else {
            unreachable!()
        };
        let override_first = custom && pc == 0;
        let retry = if override_first { "'Other'" } else { "'Busy'" };
        let limit = if override_first { 2 } else { 3 };
        let n = &e.after.actors[0];
        reached[usize::from(pc)] = reached[usize::from(pc)].max(before.attempt);
        if tag == retry && before.attempt < limit {
            assert_eq!(n.pc, before.pc, "{id}");
            assert_eq!(n.attempt, before.attempt + 1);
            assert!(e.after.locks.iter().any(Option::is_some));
            assert!(e.after.locks.iter().flatten().all(|l| l.1 == 0));
        } else {
            assert!(matches!(n.pc, ActorPc::Done(_)), "{id}");
            assert!(e.after.locks.iter().all(Option::is_none));
        }
    }
    assert_eq!(
        reached,
        [if custom { 2 } else { 3 }, 3],
        "{id} {:?}",
        r.omissions
    );
}
