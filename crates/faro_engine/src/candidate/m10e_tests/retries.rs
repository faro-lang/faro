//! Immediate errors and commit errors enter different lexical handlers.
pub(super) mod handlers;
use crate::{
    candidate::operational::{events::Cause, report::Report},
    check::e3::{
        explore::{ActorPc, ExitKind},
        model::operational::Channel,
    },
};
pub(super) fn routes(id: &str, r: &Report) {
    let mut commit = [vec![], vec![]];
    let mut seen = [[false; 2]; 2];
    for e in &r.events.edges {
        if !matches!(
            e.cause,
            Cause::Call(Channel::Environment(_)) | Cause::Commit(..)
        ) {
            continue;
        }
        let prior = &e.ready.as_ref().unwrap().actors[0];
        let ActorPc::Step(pc) = prior.pc else {
            unreachable!()
        };
        let attempt = usize::from(prior.tx_attempt);
        let next = &e.after.actors[0];
        assert!(next.active_tx.is_none());
        assert!(e.after.implicit_row_locks.iter().all(Option::is_none));
        let policy = &r.directions.policies[&e.family].actors[0].steps[usize::from(pc)];
        let boundary = matches!(e.cause, Cause::Commit(..));
        let arm = &policy.handlers[&(boundary, "'Busy'".into())];
        assert_eq!(arm.inside, !boundary && pc == 0);
        let kind = if boundary || pc != 0 || id.contains(".rethrow_") {
            "rethrow"
        } else if id.contains(".goto_") {
            "goto"
        } else {
            "ok"
        };
        assert_eq!(arm.kind, kind);
        if let Cause::Commit(origin, applied) = e.cause {
            commit[attempt - 1].push((origin.pc, applied));
            assert_eq!(
                e.after
                    .machine_states
                    .iter()
                    .map(|s| s[0])
                    .collect::<Vec<_>>(),
                [u8::from(applied); 2]
            );
        } else {
            seen[attempt - 1][usize::from(pc)] = true;
            if pc == 0 {
                let target = if id.contains(".goto_") {
                    ActorPc::Step(3)
                } else if id.contains(".rethrow_") {
                    ActorPc::Done(ExitKind::EnvErr("'Busy'".into()))
                } else {
                    ActorPc::Done(ExitKind::Ok)
                };
                assert_eq!(next.pc, target, "{id}");
                continue;
            }
        }
        if attempt == 1 {
            assert_eq!((&next.pc, next.tx_attempt), (&ActorPc::Step(0), 2), "{id}");
        } else {
            assert_eq!(
                next.pc,
                ActorPc::Done(ExitKind::EnvErr("'Busy'".into())),
                "{id}"
            );
        }
    }
    let expected = if id.ends_with("_unknown") {
        vec![(0, false), (0, true), (1, false), (1, true)]
    } else {
        vec![(0, false), (1, false)]
    };
    assert_eq!(seen, [[true, true]; 2], "{id} {:?}", r.omissions);
    assert_eq!(commit, [expected.clone(), expected], "{id}");
}
