//! Failed source work has a predecessor and a provenance-qualified witness,
//! but never a spurious edge, consumed event or new quiescence.
use super::Report;
use crate::{
    candidate::operational::effect_records::Participant, check::e3::explore::StepProvenance,
};

pub(super) fn check(id: &str, r: &Report, input: &crate::candidate::CheckedModel) {
    if matches!(id, "sources.closed" | "transport.dispatched") {
        complete_paths(id, r);
    }
    if !matches!(
        id,
        "sources.replay" | "sources.precondition" | "sources.overflow"
    ) {
        return;
    }
    let replay = id == "sources.replay";
    let mut found = false;
    for (family, run) in &r.runs {
        for (hit, cex, terminal) in &run.audit.witnesses {
            if hit.provenance.last() != Some(&StepProvenance::Source) {
                continue;
            }
            let key = hit.event.as_ref().unwrap();
            assert_eq!(key.participant, Participant::Source(usize::from(replay)));
            assert_eq!((&key.family, key.node), (family, hit.node));
            assert!(terminal.is_none());
            assert!(!cex.truncated && cex.steps.last().unwrap().snapshot.is_some());
            assert!(!run.audit.nodes[&hit.node].quiescent);
            assert!(
                !r.events
                    .deliveries
                    .iter()
                    .any(|d| d.node == hit.node && &d.family == family)
            );
            let state = &r.events.states[&(family.clone(), hit.node)];
            if !replay {
                crate::check::e3::explore::event_checks::dispatch::display_probe(
                    input,
                    run.admission.as_ref().unwrap(),
                    state,
                    cex,
                    hit.source_failure,
                );
            }
            assert_eq!(state.actors.len(), usize::from(replay));
            assert_eq!(
                state.source.as_ref().unwrap().events_spawned,
                u16::from(replay)
            );
            found = true;
        }
    }
    assert!(found, "{id} {:?}", r.omissions);
}

fn complete_paths(id: &str, r: &Report) {
    let mut codes = std::collections::BTreeSet::new();
    for (family, run) in &r.runs {
        for (hit, cex, terminal) in &run.audit.witnesses {
            if hit.event.is_some() || hit.obligation.is_none() && hit.invariant.is_none() {
                continue;
            }
            if id == "sources.closed" {
                assert_eq!(hit.node, 4);
            }
            assert!(terminal.is_none());
            assert!(hit.predecessor.is_none());
            let code = if hit.obligation.is_some() {
                "E_OBLIGATION_LEAK"
            } else {
                "E_INVARIANT_VIOLATED"
            };
            assert_eq!(cex.code, code);
            codes.insert(code);
            let mut cursor = hit.node;
            let mut steps = vec![];
            while let Some((parent, _, _)) = &run.audit.nodes[&cursor].parent {
                let edge = r.events.edges.iter().find(|e| {
                    &e.family == family
                        && e.parent == *parent
                        && e.destination == Some(cursor)
                        && !e.merged
                });
                if let Some(e) = edge {
                    steps.push(&e.trace);
                } else {
                    let delivery = r
                        .events
                        .deliveries
                        .iter()
                        .find(|d| {
                            &d.family == family
                                && d.node == *parent
                                && d.destination == Some(cursor)
                                && d.accepted
                                && !d.merged
                        })
                        .unwrap();
                    steps.push(delivery.trace.as_ref().unwrap());
                }
                cursor = *parent;
            }
            assert!(run.audit.roots.contains(&cursor));
            assert_eq!(steps.len(), 2);
            assert_eq!(steps[1].step, "dispatch");
            assert!(matches!(
                hit.provenance.first(),
                Some(StepProvenance::Source)
            ));
            assert_eq!(cex.steps.len(), steps.len());
            for (step, expected) in cex.steps.iter().zip(steps.into_iter().rev()) {
                assert_eq!(
                    (
                        &step.owner_ns,
                        &step.flow,
                        &step.step,
                        step.actor,
                        &step.action
                    ),
                    (
                        &expected.owner_ns,
                        &expected.flow,
                        &expected.step,
                        expected.actor,
                        &expected.action
                    )
                );
            }
        }
    }
    assert!(codes.contains("E_OBLIGATION_LEAK"));
    if id == "transport.dispatched" {
        assert!(codes.contains("E_INVARIANT_VIOLATED"));
    }
}
