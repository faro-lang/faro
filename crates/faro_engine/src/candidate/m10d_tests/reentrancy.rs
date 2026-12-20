//! Checked actor controls beyond the fixed portable observations.
use super::transactions::Graph;
use crate::{
    candidate::{
        self, Analysis, ClaimRequest, ProofOptions, Scope,
        claims::Claim,
        evidence::{Assessment, Reason, Status},
        inspection::Capability,
        operational::events::Cause,
    },
    catalog::snapshot::{Snapshot, Source},
    check::e3::{explore::ActorPc, model::operational::Channel},
};
use std::fmt::Write as _;

pub(super) fn checked(source: &str) -> Analysis {
    let source = Source {
        path: "a.faro".into(),
        text: format!(
            "namespace A\nrelaxations {{ nc:\"No crash.\" r:\"Isolation premise.\" }}\n{source}"
        ),
    };
    let analysis = candidate::analyze(Snapshot::synthetic(&[source]).unwrap());
    assert!(
        analysis.result.is_ok(),
        "{:?}",
        analysis.result.as_ref().err()
    );
    analysis
}
pub(super) fn assess(input: &Analysis) -> Assessment<'_> {
    input
        .assess_for(
            &Scope::Full,
            &ClaimRequest::All,
            ProofOptions::default(),
            Capability::Actors,
        )
        .unwrap()
        .raw
}
fn graph<'a>(p: &'a Assessment<'a>, mixed: bool) -> Graph<'a> {
    let family = p
        .operational
        .as_ref()
        .unwrap()
        .runs
        .keys()
        .find(|f| (f.0 != f.1) == mixed)
        .unwrap_or_else(|| {
            panic!(
                "missing family {mixed} {:?}",
                p.warnings
                    .iter()
                    .map(|w| &w.reason)
                    .take(4)
                    .collect::<Vec<_>>()
            )
        });
    Graph::new(p, family)
}
fn uncertain(g: &Graph<'_>, reason: &Reason) {
    let safety = &g.p.outcomes[&Claim::Safety(g.family.0.clone())];
    assert_eq!(safety.status, Status::Unknown, "{safety:?}");
    assert!(safety.reasons.contains(reason), "{safety:?}");
    assert!(safety.witnesses.is_empty());
}
pub(super) fn independent_stores() {
    for (first, second) in [("db", "other"), ("other", "db")] {
        for active in ["db", "other"] {
            let store = |name: &str| {
                format!(
                    "{} datastore {name}:relational {{[writable_by_components:[c]] schema t {{[pk] id:Uuid status:Enum['Open','Done']}}}}",
                    if name == active {
                        "[commit_outcome:known_rollback(relaxed_by:nc)]"
                    } else {
                        ""
                    }
                )
            };
            for wrapped in [true, false] {
                let call = if wrapped {
                    "t:transaction(third){w:c.change()} catch {'Busy'=>return ok()}"
                } else {
                    "w:c.change() catch {'Busy'=>return ok()}"
                };
                let input=checked(&format!("{} {} {}
component c {{port run() [writes:[{first}.t,{second}.t]] port change(){{returns {{ok:void,env_err:['Busy']}}}}}}
flow f for c.run {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}} steps {{{call} return ok()}}}}",store(first),store(second),store("third")));
                let assessed = assess(&input);
                let g = graph(&assessed, false);
                uncertain(&g, &Reason::Unsupported("multi_store_commit"));
                let step = &g.table.actors[0].steps[0];
                assert_eq!(g.model.ports[step.port].writes_datastores.len(), 2);
                assert!(!step.known_rollback);
                let ok = g.path(1, &[0])[0];
                assert_eq!(ok.cause, Cause::Call(Channel::Ok));
                assert_eq!(g.edges().count(), 1);
                assert!(
                    g.r.omissions
                        .iter()
                        .any(|(_, s, r)| s.step.as_ref() == Some(&step.step)
                            && matches!(s.channel, Some(Channel::Environment(_)))
                            && *r == Reason::Unsupported("multi_store_commit"))
                );
            }
        }
    }
    for block in ["lock(gate)", "transaction(db)"] {
        let a=checked(&format!("lock gate
datastore db:relational {{[writable_by_components:[c]] schema t {{[pk] id:Uuid}}}}
component c {{port run() port tick()}}
flow f for c.run {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}} steps {{{block}{{a:c.tick() b:c.tick()}} if false {{return ok()}} else {{return ok()}}}}}}"));
        let assessed = assess(&a);
        let g = graph(&assessed, false);
        let path = g.path(1, &[0, 0]);
        assert_eq!(path[0].operands.as_ref().unwrap().arm, 0);
        assert_eq!(path[1].operands.as_ref().unwrap().arm, 1);
        assert!(matches!(path[1].after.actors[0].pc, ActorPc::Done(_)));
    }
}

pub(super) fn flow_reads() {
    for (op, observes) in [
        (
            "get:c.read_y() if c.X.state == 'Open' {goto w} else {return ok()}",
            true,
        ),
        (
            "get:c.read_y() if true || c.X.state == 'Open' {goto w} else {return ok()}",
            false,
        ),
        (
            "get:c.read_y() if c.X.state == 'Done' {return ok()} else {goto w}",
            true,
        ),
        ("get:c.check(c.X.state == 'Open')", true),
        ("get:c.check(false && c.X.state == 'Open')", false),
        ("get:c.observe()", false),
        ("get:c.look()", true),
        ("get:c.declared()", true),
    ] {
        let input = transaction(op, "");
        let assessed = assess(&input);
        let g = graph(&assessed, true);
        let path = g.path(2, &[0, 1, 0, 0]);
        let get = path[2];
        let last = path[3];
        let tx = get.after.actors[0].active_tx.as_ref().unwrap();
        assert_ne!(g.view(get, 0), g.committed(g.before(get), 0));
        assert_eq!(tx.read_machines.contains(&0), observes, "{op}");
        assert_eq!(last.cause == Cause::Conflict, observes, "{op}");
        assert_eq!(
            last.after.machine_states[1] == get.after.machine_states[1],
            observes
        );
    }
    // Two feasible worlds take the same target. The boolean short
    // circuit skips X only in one, so only its peer world rolls back.
    let input = transaction(
        "get:c.read_y() if input.skip || c.X.state == 'Open' {goto w} else {return ok()}",
        "skip:Bool",
    );
    let assessed = assess(&input);
    let g = graph(&assessed, true);
    let prefix = g.path(2, &[0, 1]);
    let reached = g
        .edges()
        .filter(|e| Some(e.parent) == prefix[1].destination)
        .collect::<Vec<_>>();
    assert_eq!(reached.len(), 2);
    for get in reached {
        let worlds = &g.r.states[&(get.family.clone(), get.destination.unwrap())][0];
        let [world] = worlds.as_slice() else { panic!() };
        let skip = world.inputs["skip"].boolean().unwrap();
        let tx = get.after.actors[0].active_tx.as_ref().unwrap();
        assert_eq!(tx.read_machines.contains(&0), !skip);
        let last = g
            .edges()
            .find(|e| Some(e.parent) == get.destination)
            .unwrap();
        assert_eq!(last.cause == Cause::Conflict, !skip);
    }
}
fn transaction(op: &str, params: &str) -> Analysis {
    checked(&format!("
[isolation:serializable(relaxed_by:r)] datastore db:relational {{
 [writable_by_components:[c]] schema x {{[pk] id:Uuid status:Enum['Open','Done']}}
 [writable_by_components:[c]] schema y {{[pk] id:Uuid status:Enum['Open','Done']}}
}}
component c {{
 port first({params}){{returns {{ok:void,env_err:['SerializationConflict']}}}} port second()
 [stored_in:db.x.status,states:['Open','Done']] machine X {{['Open','Done'] -> 'Done' on write_x}}
 [stored_in:db.y.status,states:['Open','Done']] machine Y {{
 ['Open','Done'] -> self on read_y
 ['Open','Done'] -> 'Done' on write_y
 }}
 [writes:[db.x]] port write_x()
 [reads:[db.y]] port read_y() [writes:[db.y]] port write_y() port check(v:Bool)
 port observe(){{returns {{ok:void when true || c.X.state == 'Open'}}}}
 port look(){{returns {{ok:void when false || c.X.state == 'Open'}}}}
 [reads:[db.x]] port declared(){{returns {{ok:void when true || c.X.state == 'Open'}}}}
}}
flow f for c.first {{concurrency {{conflicts:[g],crash_model:none(relaxed_by:nc)}} steps {{t:transaction(db){{begin:c.read_y() {op} w:c.write_y()}} catch {{'SerializationConflict'=>rethrow}} return ok()}}}}
flow g for c.second {{concurrency {{conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)}} steps {{t:transaction(db){{u:c.write_x()}} return ok()}}}}
"))
}

pub(super) fn locks() {
    for n in [255, 256] {
        let mut steps = String::new();
        for i in 0..n {
            write!(steps, "a{i}:c.take() ").unwrap();
        }
        let input=checked(&format!("[reentrant:true] lock gate
component c {{port run() [acquires:[gate]] port take() [releases:[gate]] port drop_one() port end()}}
flow f for c.run {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}} steps {{{steps} drop_step:c.drop_one() end_step:c.end() return ok()}}}}"));
        let assessed = assess(&input);
        if n > 255 {
            // The checked model's static peak bound denies the first excess
            // before a descriptor can be admitted to u8 storage.
            let expected = Reason::ProofBudget("lock_depth", 256, 255);
            assert!(assessed.warnings.iter().any(|w| w.reason == expected));
            assert!(
                assessed
                    .operational
                    .as_ref()
                    .unwrap()
                    .events
                    .edges
                    .is_empty()
            );
            continue;
        }
        let g = graph(&assessed, false);
        let prefix = g.path(1, &[0; 255]);
        for (i, e) in prefix.iter().enumerate() {
            assert_eq!(e.after.locks[0], Some((0, u8::try_from(i + 1).unwrap(), 0)));
        }
        let (_, mut port_depth, _) = prefix[254].after.locks[0].unwrap();
        let overflow = candidate::operational::limits::grant(&mut port_depth);
        assert_eq!(overflow, Err(Reason::ProofBudget("lock_depth", 256, 255)));
        assert_eq!(port_depth, 255);
        let all = g.path(1, &[0; 257]);
        assert_eq!(all[255].after.locks[0], Some((0, 254, 0)));
        assert_eq!(all[256].after.locks[0], None);
    }
    keyed();
    partial();
}

fn keyed() {
    for (first, second) in [("true", "false"), ("true", "true"), ("input.v", "input.v")] {
        let input=checked(&format!("datastore db:relational {{[writable_by_components:[c]] schema t {{[pk] id:Bool}}}}
[per:db.t.id] lock gate
component c {{port first(v:Bool) port second(v:Bool) port tick(id:Bool)}}
flow f for c.first {{concurrency {{conflicts:[g],crash_model:none(relaxed_by:nc)}} steps {{lock(gate){{a:c.tick({first}) b:c.tick({first})}} return ok()}}}}
flow g for c.second {{concurrency {{conflicts:[f],crash_model:none(relaxed_by:nc)}} steps {{lock(gate){{a:c.tick({second}) b:c.tick({second})}} return ok()}}}}"));
        let assessed = assess(&input);
        let g = graph(&assessed, true);
        uncertain(&g, &Reason::Unsupported("lock_key"));
        assert!(g.r.events.waits.is_empty());
        assert!(g.edges().all(|e| !matches!(e.cause, Cause::Acquire(_))));
        let path = g.path(2, &[0, 0, 1, 1]);
        assert!(matches!(path[3].after.actors[1].pc, ActorPc::Done(_)));
        assert!(
            !g.edges()
                .any(|e| Some(e.parent) == path[0].destination && e.actor == 1)
        );
    }
}
fn partial() {
    let input=checked("[rank:1,reentrant:true] lock low [rank:2] lock high
component c {port enter() port other() port tick() [acquires:[low]] port take() [acquires:[low,high],releases:[high,low]] port both()}
flow f for c.enter {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {first:c.take() a:c.both() end_step:c.tick() return ok()}}
flow g for c.other {concurrency {conflicts:[f],crash_model:none(relaxed_by:nc)} steps {lock(high){a:c.tick() b:c.tick()} return ok()}}");
    let assessed = assess(&input);
    let g = graph(&assessed, true);
    let start = g.path(2, &[1, 0]);
    let stalled = g
        .edges()
        .find(|e| Some(e.parent) == start[1].destination && matches!(e.cause, Cause::Acquire(_)))
        .unwrap();
    let lock = g.model.locks.iter().position(|l| l.name == "low").unwrap();
    assert_eq!(stalled.after.locks[lock], Some((0, 2, 0)));
    let release = g
        .edges()
        .find(|e| Some(e.parent) == stalled.destination && e.actor == 1)
        .unwrap();
    let resume = g
        .edges()
        .find(|e| Some(e.parent) == release.destination && e.actor == 0)
        .unwrap();
    assert_eq!(resume.ready.as_ref().unwrap().locks[lock], Some((0, 2, 0)));
    assert_eq!(resume.after.locks[lock], Some((0, 1, 0)));
}

/// The last operation can update the other datastore or create an
/// immediate obligation. Neither is undone by a rollback of the first.
pub(super) fn immediate_tail() {
    use crate::candidate::operational::{events::Probe, limits::EntryLedger};
    let mut budget = EntryLedger::new(1);
    budget.validate(|l| l.charge(&mut 0).unwrap());
    assert_eq!(budget.recharged, 1);
    for write in [false, true] {
        let effect = if write {
            "[writes:[other.y]] port tail()"
        } else {
            "port tail(){returns {ok:void creates [Pending]}}"
        };
        let update = if write { "'Done'" } else { "self" };
        let a=checked(&format!("
[scope:async] obligation Pending
datastore db:relational {{[writable_by_components:[c]] schema x {{[pk] id:Uuid status:Enum['Open','Done']}}}}
datastore other:relational {{[writable_by_components:[c]] schema y {{[pk] id:Uuid status:Enum['Open','Done']}}}}
component c {{
 port run() {{returns {{ok:void,env_err:['Busy']}}}}
 [stored_in:db.x.status,states:['Open','Done']] machine X {{'Open' -> 'Done' on change}}
 [stored_in:other.y.status,states:['Open','Done']] machine Y {{'Open' -> {update} on tail}}
 [states:['Open','Done']] machine Z {{'Open' -> self on tail}}
 [writes:[db.x]] port change() {{returns {{ok:void,env_err:['Busy']}}}}
 {effect}
}}
[check:on_flow_exit] invariant before_commit {{c.X.state == 'Open'}}
[enforces:[before_commit]] flow f for c.run {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}} steps {{
 change_both: transaction(db) {{one:c.change() two:c.tail()}} catch {{'Busy'=>rethrow}} return ok()
}}}}"));
        let p = assess(&a);
        let g = graph(&p, false);
        let slot = |name: &str| {
            g.model
                .machines
                .iter()
                .position(|m| m.name == name)
                .unwrap()
        };
        let local = slot("X");
        let other = slot("Y");
        let unchanged = slot("Z");
        let start = g.path(1, &[0])[0];
        let mut outcomes = std::collections::BTreeSet::new();
        for edge in g.edges().filter(|e| Some(e.parent) == start.destination) {
            let applied = match edge.cause {
                Cause::Call(Channel::Ok) => None,
                Cause::Commit(_, value) => Some(value),
                _ => panic!("unexpected tail"),
            };
            outcomes.insert(applied);
            let state = &edge.after;
            assert_eq!(
                state.machine_states[local][0],
                u8::from(applied.unwrap_or(true))
            );
            assert_eq!(state.machine_states[other][0], u8::from(write));
            assert_eq!(state.machine_states[unchanged][0], 0);
            assert_eq!(state.partition_obligations, u64::from(!write));
        }
        assert_eq!(outcomes, [None, Some(false), Some(true)].into());
        for probe in [
            Probe::Machine(unchanged),
            if write {
                Probe::Machine(other)
            } else {
                Probe::Obligation(0)
            },
        ] {
            let expected = if matches!(probe, Probe::Machine(_)) {
                "machine_delta"
            } else {
                "obligation_delta"
            };
            let (prefix, reason) = super::bounds::exercise_probe(&a, probe);
            assert!(prefix.events.rejected.as_ref().unwrap().pending_hits > 0);
            assert_eq!(reason, expected);
        }
    }
}
