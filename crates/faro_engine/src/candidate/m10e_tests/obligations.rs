//! Compare staged and merged masks before control transfer and the actual
//! leak and invariant occurrences after routing.
use crate::{
    candidate::operational::{events::Cause, report::Report},
    check::e3::{
        explore::{ActorPc, ExitKind},
        model::operational::Channel,
    },
};
pub(super) fn check(id: &str, r: &Report) {
    if !id.starts_with("obligations.") {
        return;
    }
    if id.starts_with("obligations.transform_") {
        let expected = match id.trim_start_matches("obligations.transform_") {
            "both" => 5,
            "one" => 1,
            "target" => 3,
            "none" => 0,
            _ => unreachable!(),
        };
        let mut seen = false;
        for e in &r.events.edges {
            let Some(obs) = e.operands.as_ref().and_then(|o| o.changes.as_ref()) else {
                continue;
            };
            if !obs.transforms.is_empty() {
                assert_eq!(obs.transforms, [(5, 1)]);
                assert_eq!(obs.prior, expected);
                assert_eq!(obs.observed, if expected == 0 { 0 } else { 2 });
                seen = true;
            }
        }
        assert!(seen, "{id} {:?}", r.omissions);
    }
    if matches!(
        id,
        "obligations.cleanup" | "obligations.crash" | "obligations.temporary"
    ) {
        let mut cleared = false;
        let mut failed = false;
        let mut crash = false;
        for e in &r.events.edges {
            let prior = &r.events.states[&(e.family.clone(), e.parent)].actors[0];
            if e.cause == Cause::Fault && prior.attempt == 2 {
                crash = true;
                assert_eq!(e.after.actors[0].obligations, 1);
            }
            let Some(o) = e.operands.as_ref() else {
                continue;
            };
            let obs = o.changes.as_ref().unwrap();
            if obs.conditional != 0 && obs.prior != 0 {
                assert_eq!(obs.observed, 0);
                cleared = true;
            }
            if matches!(&e.cause,Cause::Call(Channel::Environment(t)) if t=="'Down'")
                && obs.prior != 0
            {
                assert_eq!(obs.observed, 1);
                failed = true;
            }
        }
        assert!(failed && cleared, "{id} {:?}", r.omissions);
        assert_eq!(crash, id == "obligations.crash");
    }
    if id.starts_with("obligations.env_err_")
        || id.starts_with("obligations.logic_err_")
        || id.starts_with("obligations.ok_")
    {
        let exempt = id.contains("_true");
        let mut count = 0;
        for edge in &r.events.edges {
            let actor = &edge.after.actors[edge.actor];
            let ActorPc::Done(exit) = &actor.pc else {
                continue;
            };
            if actor.obligations == 0 {
                continue;
            }
            let allowed = exempt && matches!(exit, ExitKind::LogicErr(_) | ExitKind::EnvErr(_));
            let codes = r.runs[&edge.family]
                .audit
                .validated
                .iter()
                .filter_map(|(h, c, t)| (*t && h.event == edge.id).then_some(*c))
                .collect::<Vec<_>>();
            assert_eq!(codes.contains(&"E_OBLIGATION_LEAK"), !allowed, "{id}");
            assert!(codes.contains(&"E_INVARIANT_VIOLATED"));
            count += 1;
        }
        assert!(count > 0, "{id} {:?}", r.omissions);
    }
}
