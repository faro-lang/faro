//! Two failing observations per final vector, even at the same terminal.
use super::{Cause, Channel, Report};
pub(super) fn check(id: &str, r: &Report) {
    let (family, run) = r.runs.iter().next().unwrap();
    let audit = &run.audit;
    let cutoff = id == "effects.state_one";
    let full = id == "effects.full";
    let edges = &r.events.edges;
    assert_eq!(edges.len(), if cutoff { 4 } else { 12 });
    let mut joins = vec![];
    let mut failed = 0;
    for (index, e) in edges.iter().enumerate() {
        let event = e.id.as_ref().unwrap();
        assert_eq!((&event.family, event.node), (family, e.parent));
        let terminal = matches!(
            e.after.actors[0].pc,
            crate::check::e3::explore::ActorPc::Done(_)
        );
        let pair = terminal && e.after.actors[0].obligations != 0;
        let observed = audit
            .witnesses
            .iter()
            .filter(|(hit, _, _)| hit.event.as_ref() == Some(event))
            .collect::<Vec<_>>();
        assert_eq!(observed.len(), if pair { 2 } else { 0 });
        if pair {
            failed += 1;
            assert_eq!(
                (observed[0].1.code, observed[1].1.code),
                ("E_INVARIANT_VIOLATED", "E_OBLIGATION_LEAK")
            );
            for (_, cex, state) in observed {
                assert!(state.is_some() && !cex.steps.is_empty());
            }
        }
        if cutoff {
            assert!(e.destination.is_none());
        }
        if full && index >= 4 {
            if matches!(e.cause, Cause::Call(Channel::Ok)) {
                assert!(e.merged && e.destination == Some(1));
            } else {
                assert!(!e.merged && e.destination.is_none());
            }
        }
        if e.parent == 3 && matches!(e.cause, Cause::Call(Channel::Environment(_))) {
            assert!(pair);
            joins.push((event.vector, e));
        }
    }
    assert_eq!(failed, if cutoff { 1 } else { 9 });
    if !cutoff {
        assert_eq!(
            joins.iter().map(|j| j.0).collect::<Vec<_>>(),
            if id == "effects.reversed_vectors" {
                [1, 0]
            } else {
                [0, 1]
            }
        );
        assert_eq!(joins[0].1.after, joins[1].1.after);
        assert_eq!(joins[0].1.destination, joins[1].1.destination);
        assert_ne!(joins[0].1.id, joins[1].1.id);
    }
}
