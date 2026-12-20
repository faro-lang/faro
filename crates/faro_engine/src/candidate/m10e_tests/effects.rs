//! Independent write eligibility and commit-origin comparisons.
use crate::{
    candidate::operational::{events::Cause, report::Report},
    check::e3::{explore::policies::Action, model::operational::Channel},
    json::JsonValue,
};

mod terminals;
pub(super) fn check(id: &str, control: &JsonValue, r: &Report) {
    if matches!(
        id,
        "effects.pay" | "effects.reversed_vectors" | "effects.full" | "effects.state_one"
    ) {
        terminals::check(id, r);
    }
    if id.starts_with("effects.tx_") {
        mixed(id, r);
    }
    if id == "transport.publish" {
        super::transport::publish(r);
    }
    if control.get("table").and_then(JsonValue::as_str) == Some("routing") {
        super::retries::routes(id, r);
    }
    if matches!(
        control.get("table").and_then(JsonValue::as_str),
        Some("pay" | "suppressed")
    ) || id.starts_with("effects.product_")
    {
        verify_products(id, control, r);
    }
    if control.get("table").and_then(JsonValue::as_str) != Some("writes") {
        return;
    }
    let table = r
        .directions
        .policies
        .values()
        .next()
        .unwrap_or_else(|| panic!("{id} {:?}", r.omissions));
    let tail = id.starts_with("effects.tail_");
    let policy = &table.actors[0].steps[usize::from(tail)];
    let plan = &table.effects[&(0, usize::from(tail))];
    let write = id.contains("_rw_") || id.starts_with("effects.rw_");
    assert_eq!(plan.target, Some(0), "{id}");
    assert_eq!(plan.reads.len(), 1, "{id}");
    assert_eq!(plan.writes.len(), usize::from(write), "{id}");
    assert_eq!(plan.stores.len(), usize::from(write), "{id}");
    assert_eq!(
        policy
            .actions
            .iter()
            .filter(|a| matches!(a, Action::Schema(_)))
            .count(),
        usize::from(write),
        "{id}"
    );
    if let Some(expected) = control.get("writers") {
        let actual = r
            .events
            .edges
            .iter()
            .filter_map(|edge| match edge.cause {
                Cause::Commit(writer, applied) => Some((writer.pc, usize::from(applied))),
                _ => None,
            })
            .collect::<Vec<_>>();
        let expected = expected
            .as_array()
            .unwrap()
            .iter()
            .map(|t| {
                let p = t.as_array().unwrap();
                (p[0].as_usize().unwrap(), p[1].as_usize().unwrap())
            })
            .collect::<Vec<_>>();
        assert_eq!(actual, expected, "{id}");
    } else {
        let down = r
            .events
            .edges
            .iter()
            .filter_map(|edge| match &edge.cause {
                Cause::Call(Channel::Environment(tag)) => {
                    assert_eq!(tag, "'Down'");
                    edge.applied
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let expected = control
            .get("down")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_bool().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(down, expected, "{id} {:?}", r.omissions);
        let non_total = r
            .results
            .values()
            .flat_map(|o| &o.witnesses)
            .any(|w| w.code == "E_PORT_NON_TOTAL");
        assert_eq!(non_total, write && id.ends_with("_disabled"), "{id}");
    }
}

fn verify_products(id: &str, control: &JsonValue, r: &Report) {
    let table = control.get("table").and_then(JsonValue::as_str);
    let edges = &r.events.edges;
    let mut actual = vec![];
    let mut vectors = vec![];
    for e in edges {
        let Cause::Call(channel) = &e.cause else {
            continue;
        };
        let row = e.operands.as_ref().unwrap().disposition.as_ref().unwrap();
        let mask = row
            .local
            .values()
            .chain(row.remote.values())
            .map(|&b| if b { '1' } else { '0' })
            .collect::<String>();
        if matches!(channel, Channel::Environment(_)) {
            vectors.push(mask.clone());
        }
        if table.is_some() {
            let name = match channel {
                Channel::Ok => "ok",
                Channel::Logic(t) | Channel::Environment(t) => t.trim_matches('\''),
            };
            let net = e.after.machine_counters[0][0][0];
            assert_eq!(i8::try_from(e.after.machine_states[0][0]).unwrap(), net);
            actual.push(format!(
                r#"[{},"{}","{}",{},{},{},{},{}]"#,
                e.parent,
                name,
                mask,
                net,
                e.after.actors[0].obligations != 0,
                row.cumulative.resources.values().sum::<u8>(),
                e.destination.unwrap(),
                matches!(
                    e.after.actors[0].pc,
                    crate::check::e3::explore::ActorPc::Done(_)
                ) && e.after.actors[0].obligations != 0
            ));
        }
    }
    if let Some(table) = table {
        let tables = super::records::registry()
            .get("tables")
            .unwrap()
            .get(table)
            .unwrap();
        let incoming = crate::json::parse_json(&format!("[{}]", actual.join(","))).unwrap();
        assert_eq!(
            tables.get("incoming"),
            Some(&incoming),
            "{id} {:?}",
            r.omissions
        );
        let w = r.ledgers.values().next().unwrap();
        assert_eq!(
            (w.states, w.total(), w.frontier),
            (6, if table == "pay" { 27 } else { 26 }, 4),
            "{id}"
        );
    } else {
        let expected = control
            .get("vectors")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(vectors, expected, "{id} {:?}", r.omissions);
    }
}

fn mixed(id: &str, r: &Report) {
    let mut declines = 0;
    let mut timeouts = vec![];
    let mut commits = vec![];
    let mut confirmed = false;
    let mut aborted = false;
    let mut crashed = false;
    for event in &r.events.edges {
        let after = &event.after;
        let actor = &after.actors[0];
        let count = after.machine_counters[0][0][0];
        let before = &r.events.states[&(event.family.clone(), event.parent)].actors[0];
        match &event.cause {
            Cause::Call(Channel::Logic(tag)) if tag == "'CardDeclined'" => {
                declines += 1;
                assert!(event.aborted && actor.active_tx.is_none());
                assert_eq!(
                    (after.machine_states[0][0], count, actor.obligations),
                    (0, 0, 0)
                );
                if id == "effects.tx_logic_known" {
                    let definition = &r.runs[&event.family].admission.as_ref().unwrap().machines[0];
                    assert!(definition.transitions.iter().any(|t| matches!(
                        &t.kind,
                        crate::check::e3::model::CompiledTransitionKind::Normal{to:Some(1),via_err:Some(label),deltas,..}
                        if label == "'CardDeclined'" && deltas == &[(0,1)]
                    )));
                }
            }
            Cause::Call(Channel::Environment(tag)) if tag == "'Timeout'" => {
                let d = event
                    .operands
                    .as_ref()
                    .unwrap()
                    .disposition
                    .as_ref()
                    .unwrap();
                timeouts.push(*d.remote.values().next().unwrap());
                assert_eq!((count, actor.obligations), (0, 1));
                assert!(d.local.values().all(|v| !*v));
            }
            Cause::Call(Channel::Environment(tag)) if tag == "'Busy'" => {
                aborted = true;
                assert_eq!((count, actor.obligations), (0, 1));
                assert!(actor.active_tx.is_none());
            }
            Cause::Commit(origin, applied) => {
                assert_eq!(origin.pc, 2);
                commits.push(*applied);
                assert_eq!(
                    (count, actor.obligations),
                    (if *applied { 2 } else { 0 }, 1)
                );
            }
            Cause::Call(Channel::Ok)
                if before.pc == crate::check::e3::explore::ActorPc::Step(1) =>
            {
                let tx = actor.active_tx.as_ref().unwrap();
                assert_eq!((count, actor.obligations), (0, 1));
                assert_eq!(tx.staged_counters, [(0, 0, 0, 1)]);
                assert!(tx.origins.is_empty());
            }
            Cause::Call(Channel::Ok)
                if before.pc == crate::check::e3::explore::ActorPc::Step(2) =>
            {
                confirmed = true;
                assert_eq!((count, actor.obligations), (2, 1));
            }
            Cause::Fault if before.pc == crate::check::e3::explore::ActorPc::Step(2) => {
                crashed = true;
                assert_eq!((count, actor.obligations), (0, 1));
                assert!(actor.active_tx.is_none());
            }
            _ => {}
        }
    }
    assert_eq!(declines, 1, "{id}");
    assert_eq!(timeouts, [false, true], "{id} {:?}", r.omissions);
    assert_eq!(
        commits,
        if id.ends_with("known") && !id.ends_with("unknown") {
            vec![false]
        } else {
            vec![false, true]
        },
        "{id}"
    );
    assert!(confirmed && aborted);
    assert_eq!(crashed, id.ends_with("crash"));
}
