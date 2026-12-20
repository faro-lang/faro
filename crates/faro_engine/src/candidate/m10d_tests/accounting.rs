//! Exercise real charged actor operations at their first denial.
use super::reentrancy::{assess, checked};
use crate::candidate::{
    ClaimRequest, ProofOptions, Scope,
    evidence::{Inputs, Reason, Status},
    inspection::Capability,
    operational::{
        events::Cause,
        values::{Tuple, Value},
    },
};
use crate::check::e3::model::operational::Channel;

pub(super) fn cutoffs() {
    keyed(true);
    keyed(false);
    seeds();
    rejected();
    projected_rejections();
    wide_seed();
}

fn keyed(split: bool) {
    let args = if split {
        "account:Uuid, id:Uuid"
    } else {
        "id:Uuid"
    };
    let input = checked(&format!(
        r"
component gateway {{
 [external:[psp],idempotent_by:[id],relaxed_by:[r],retry_effect:suppress(keys:[id],resources:[psp],relaxed_by:r)]
 port charge(id:Uuid) {{returns {{ok:void,env_err:['Timeout']}}}}
}}
[deps:[gateway]] component worker {{
 port pay({args},n:Int(0..2047))
 port change()
 machine X {{'Open' -> 'Done' on change}}
}}
[check:on_flow_exit] invariant finished {{worker.X.state == 'Done'}}
[enforces:[finished]] flow f for worker.pay {{
 concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}}
 steps {{s:gateway.charge(id:input.id) retry(on:['Timeout'],max_attempts:2) catch {{'Timeout'=>return ok()}} return ok()}}
}}"
    ));
    let p = assess(&input);
    let r = p.operational.as_ref().unwrap();
    assert_eq!(check("synthetic", r).1, 0);
    let (entry, l) = r.ledgers.first_key_value().unwrap();
    assert_eq!(l.descriptors, 1);
    // The denial is represented by its first charged source row plus
    // the structural cursor into the unresolved group or disposition.
    assert!(r.omissions.iter().any(|(_, at, reason)| at.actor == Some(0)
        && at.node == Some(0)
        && *reason == Reason::ProofBudget("operation", 4097, 4096)));
    let initial = &r.events.states[&((entry.clone(), entry.clone()), 0)];
    assert_eq!(initial.actors[0].attempt, 1);
    let cut = &l.denied[0];
    assert_eq!(cut.reason, Reason::ProofBudget("operation", 4097, 4096));
    let mut edges = r.events.edges.iter().filter(|e| e.parent == 0);
    let ok = edges.next().unwrap();
    assert_eq!(ok.cause, Cause::Call(Channel::Ok));
    assert_eq!(ok.operands.as_ref().unwrap().worlds.len(), 2048);
    assert_eq!(ok.charges[2] + ok.charges[4], 4096);
    assert!(
        p.outcomes
            .values()
            .any(|o| o.status == Status::Violated && !o.witnesses.is_empty())
    );
    assert!(
        r.runs
            .values()
            .next()
            .unwrap()
            .traces
            .iter()
            .any(|t| t.code == "E_INVARIANT_VIOLATED")
    );
    if split {
        // Two UUID equivalence classes times 2,048 integers. The charged
        // success channel and 4,095 typed rows fund the first key only.
        assert_eq!(l.seed_assignments, 4096);
        assert_eq!(
            (cut.kind, &cut.position[..], cut.end),
            ("retry_key", &[0, 0, 1, 2048, 2048][..], 4096)
        );
        assert_eq!(ok.charges, [0, 0, 1, 0, 4095]);
    } else {
        // One UUID class, 2,048 rows in each channel. Only the additional
        // applied effect is denied, preserving the rollback retry.
        assert_eq!(l.seed_assignments, 2048);
        assert_eq!(
            (cut.kind, &cut.position[..], cut.end),
            ("applied", &[0, 1, 0, 1][..], 2)
        );
        let rollback = edges.next().unwrap();
        assert_eq!(rollback.applied, Some(false));
        assert_eq!(rollback.charges, [0, 0, 2, 0, 4094]);
    }
    assert!(edges.next().is_none());
}
fn seeds() {
    let input = checked(
        "component c {port run(n:Int(0..3)) port tick()} flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}",
    );
    let row = |i| vec![Tuple::from([("n".into(), Value::Int(i))])];
    let p = input
        .assess_with(
            &Scope::Full,
            &ClaimRequest::All,
            ProofOptions {
                max_states: 1,
                ..ProofOptions::default()
            },
            Capability::Actors,
            Inputs {
                seed: Some(row(0)),
                additional_seeds: vec![row(1), row(2), row(3)],
                ..Inputs::default()
            },
        )
        .unwrap()
        .raw;
    let r = p.operational.as_ref().unwrap();
    assert_eq!(check("synthetic", r).1, 0);
    let l = r.ledgers.values().next().unwrap();
    let cut = &l.denied[0];
    assert_eq!(cut.reason, Reason::ProofBudget("max_states", 2, 1));
    assert_eq!(
        (cut.kind, &cut.position[..], cut.end),
        ("root", &[0, 0, 1, 1][..], 4)
    );
    assert_eq!(
        (l.root_allocations, l.descriptors, l.seed_assignments),
        (1, 2, 1)
    );
}

use super::records::{Fields, array, name, object};
use crate::{
    candidate::{
        DeclId,
        operational::{
            events::Edge,
            limits::{self, EntryLedger, Segment},
            report::Report,
        },
    },
    check::e3::explore::{ActorPc, policies::Action},
    query::json_str as q,
};
use std::collections::BTreeMap;

fn numbers(values: &[usize]) -> String {
    array(values.iter().map(usize::to_string))
}

fn snapshot(id: &DeclId, l: &EntryLedger) -> String {
    let optional = |v: Option<usize>| v.map_or_else(|| "null".into(), |x| x.to_string());
    let segments = array(l.segments.iter().map(|s| {
        array([
            q(&name(&s.peer)),
            optional(s.node),
            optional(s.actor),
            numbers(&s.start),
            numbers(&s.finish),
            numbers(&s.branches),
        ])
    }));
    let denied = array(l.denied.iter().map(|s| {
        let Reason::ProofBudget(dim, n, limit) = s.reason else {
            panic!("cap")
        };
        array([
            s.segment.to_string(),
            q(s.kind),
            numbers(&s.position),
            s.end.to_string(),
            q(dim),
            n.to_string(),
            limit.to_string(),
            numbers(&s.at),
        ])
    }));
    object(&Fields::from([
        ("entry", q(&name(id))),
        ("totals", numbers(&l.balances())),
        ("before", numbers(&l.validation_in)),
        ("after", numbers(&l.validation_out)),
        ("recharged", l.recharged.to_string()),
        ("validations", l.validations.to_string()),
        ("segments", segments),
        ("denied", denied),
    ]))
}

/// Reconstruct paid attempts from the scheduled parent and its fixed
/// policies, before looking at the observer's per-step charge vector.
#[allow(clippy::too_many_lines)]
fn parent(r: &Report, entry: &DeclId, s: &Segment, edges: &[&Edge], cut: bool, primary: bool) {
    let family = (entry.clone(), s.peer.clone());
    let [
        descriptor,
        timers,
        crash,
        locks,
        channels,
        transfers,
        groups,
        applied,
        writers,
    ] = s.branches;
    let Some(node) = s.node else {
        assert_eq!(s.branches.iter().sum::<usize>(), descriptor);
        return;
    };
    let states = edges
        .iter()
        .filter(|e| !e.merged && e.destination.is_some())
        .count();
    assert_eq!(states, s.finish[4] - s.start[4]);
    let model = r.runs[&family].admission.as_ref().unwrap();
    let policy = &r.directions.policies[&family];
    let parent = &r.events.states[&(family.clone(), node)];
    let Some(actor) = s.actor else {
        let full = policy
            .timers
            .iter()
            .map(|t| model.machines[t.machine].instances)
            .sum::<usize>();
        assert!(timers <= full);
        if !cut {
            assert_eq!(timers, full);
        }
        return;
    };
    let active = &parent.actors[actor];
    let ActorPc::Step(pc) = active.pc else {
        panic!("inactive actor")
    };
    let owner = &policy.actors[usize::from(active.flow_idx)];
    let step = &owner.steps[usize::from(pc)];
    let port = &model.ports[step.port];
    let cells = &r.states[&(family.clone(), node)][actor];
    let wait = r
        .events
        .waits
        .get(&(family.clone(), node))
        .and_then(|v| v.iter().find(|w| w.actor == actor));
    let expected = step
        .actions
        .iter()
        .enumerate()
        .take_while(|(i, _)| wait.is_none_or(|w| *i <= w.ordinal))
        .filter(|(i, a)| {
            if *i < active.cursor.unwrap_or_default() {
                return false;
            }
            match a {
                Action::Transaction(..) => false,
                Action::Scope(_, lock) => {
                    let prior = step.actions[..*i]
                        .iter()
                        .filter(|action| matches!(action,Action::Scope(_,other) if other==lock))
                        .count();
                    !parent.locks[*lock].is_some_and(|(holder, _, depth)| {
                        usize::from(holder) == actor && usize::from(depth) > prior
                    })
                }
                Action::Port(_) | Action::Schema(_) => true,
            }
        })
        .count();
    let rows = s.finish[2] - s.start[2];
    let charges = [
        locks,
        crash,
        channels + transfers + groups,
        applied + writers,
        rows,
    ];
    assert_eq!(
        r.events
            .charges
            .get(&(family, node, actor))
            .copied()
            .unwrap_or_default(),
        charges
    );
    assert_eq!(
        edges.iter().filter(|e| e.cause == Cause::Fault).count(),
        crash
    );
    assert!(edges.iter().filter(|e| e.applied == Some(true)).count() <= applied);
    assert!(
        edges
            .iter()
            .filter(|e| matches!(e.cause, Cause::Commit(..)))
            .count()
            <= writers
    );
    assert!(locks <= expected);
    if !cut {
        assert_eq!(crash, usize::from(owner.crash));
        if wait.is_some() || channels > 0 {
            assert_eq!(locks, expected);
        }
    }
    if wait.is_some() {
        assert_eq!(channels + transfers + groups + applied + writers + rows, 0);
    }
    if primary {
        assert!(!cut);
        assert_eq!(
            channels,
            if wait.is_some() {
                0
            } else {
                1 + port.logic_err.len() + port.env_err.len()
            }
        );
        assert_eq!(rows, channels * (cells.len() - 1));
        assert_eq!(
            applied,
            edges.iter().filter(|e| e.applied == Some(true)).count()
        );
        let origins = edges
            .iter()
            .filter(|e| {
                e.cause == Cause::Call(Channel::Ok) && e.after.actors[actor].active_tx.is_none()
            })
            .filter_map(|e| e.staged.as_ref())
            .map(|tx| tx.origins.len())
            .sum::<usize>();
        assert_eq!(writers, 2 * origins);
    }
}

/// Each vector is derived from the declarations and scheduling choices,
/// independently of the records. The last two columns count seed and
/// additional typed rows, respectively.
fn hand(id: &str, entry: &DeclId) -> Option<([usize; 9], usize, usize)> {
    Some(match id {
        "bounds.work_plain" | "bounds.solver" => ([1, 0, 0, 0, 1, 0, 0, 0, 0], 1, 0),
        "bounds.work_lock" => ([1, 0, 0, 1, 1, 0, 0, 0, 0], 1, 0),
        "bounds.work_crash" => ([1, 0, 1, 0, 1, 0, 0, 0, 0], 1, 0),
        // Singleton, then both serial orders of the pair.
        "bounds.work_pair" => ([2, 0, 0, 0, 1 + 2 * 2, 0, 0, 0, 0], 3, 0),
        // One timer at all four combinations of live/done and Open/Done.
        "bounds.work_timer" => ([1, 4, 0, 0, 2, 0, 0, 0, 0], 1, 0),
        // One successful acquisition and one refused nested take.
        "waits.self" => ([1, 0, 0, 2, 1, 0, 0, 0, 0], 1, 0),
        // The mixed family has ten takes: two for f first, two
        // g-first opportunities, the partial pair, a blocked retry,
        // two fresh takes after g exits, and one saved-cursor resume.
        // Its eight calls plus the self family (five f or ten g calls).
        "waits.partial" => {
            let (own_takes, own_calls) = if entry.name() == "f" {
                (10, 5)
            } else {
                (7, 10)
            };
            ([3, 0, 0, 10 + own_takes, 8 + own_calls, 0, 0, 0, 0], 5, 0)
        }
        // Both views select a witness from the same complete traversal.
        // First and choose each have two input rows, followed by one
        // second-write and two tail visits. The two tails retain 1+3 tags.
        "commit.bypass" | "commit.through" => {
            ([1, 0, 5, 2, 2 + 1 + 3 + 2, 1, 0, 0, 2 * (1 + 3)], 2, 3)
        }
        // Two writes, each with a Busy channel, then a read tail.
        // Crash is possible at all three PCs. Each staged origin forks twice.
        "commit.origins" => ([1, 0, 3, 2, 2 + 2 + 1, 0, 0, 0, 2 * 2], 1, 0),
        "controls.step_direct_omit" => ([1, 0, 0, 0, 2 * 2, 0, 0, 0, 0], 1, 0),
        // Two UUID classes. Both timeout dispositions reach attempt 2.
        // Active suppression removes only its already-applied branch.
        "controls.debit_inline_inactive_debit_once_baseline"
        | "controls.debit_inline_port_debit_once_baseline" => {
            ([1, 0, 3, 0, 2 * 3, 0, 0, 3, 0], 2, 6)
        }
        "controls.debit_inline_active_debit_once_baseline" => {
            ([1, 0, 3, 0, 2 * 3, 0, 0, 2, 0], 2, 6)
        }
        "isolation.full" | "actors.cold" | "actors.reverse" | "actors.refreshed" => {
            // Ledger per entry: singleton, self pair, mixed pair. Per pair
            // there are 4,4,2 read attempts after 0,1,2 completed calls and
            // 4,8,6 writes after 1,2,3. A crash ends only the selected slot.
            let reads = 1 + 2 * (4 + 4 + 2);
            let writes = 1 + 2 * (4 + 8 + 6);
            (
                [3, 0, reads + writes, writes, reads + writes, 0, 0, 0, 0],
                5,
                0,
            )
        }
        _ => return None,
    })
}

/// With one state of capacity the singleton alone enters. Admission
/// charges the self pair and peer descriptor before each room check.
/// The sole paid call still reaches validation on a capped destination.
fn early_cap(l: &EntryLedger) {
    assert_eq!(l.balances(), [3, 4, 0, 1, 1, 0]);
    assert_eq!(l.segments.len(), 4);
    assert_eq!(l.denied.len(), 3);
    for (d, (segment, kind, position, end, at)) in l.denied.iter().zip([
        (0, "root", &[0, 1, 0, 1][..], 2, [2, 2, 0, 1, 1, 0]),
        (1, "families", &[0][..], 1, [3, 3, 0, 1, 1, 0]),
        (3, "destination", &[0, 0, 0, 0][..], 1, [3, 4, 0, 1, 1, 0]),
    ]) {
        assert_eq!(
            (d.segment, d.kind, d.position.as_slice(), d.end, d.at),
            (segment, kind, position, end, at)
        );
        assert_eq!(d.reason, Reason::ProofBudget("max_states", 2, 1));
    }
}

pub(super) fn check(id: &str, r: &Report) -> (String, usize) {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for e in &r.events.edges {
        let actor = (!matches!(e.cause, Cause::Timer(..))).then_some(e.actor);
        groups
            .entry((&e.family.0, &e.family.1, e.parent, actor))
            .or_default()
            .push(e);
    }
    let mut suffix = 0;
    let mut entries = vec![];
    for (entry, l) in &r.ledgers {
        if id == "directions.early_cap" && r.directions.entries.contains_key(entry) {
            early_cap(l);
        }
        let expected = hand(id, entry).filter(|_| r.directions.entries.contains_key(entry));
        for (family, roots) in &r.directions.roots {
            if &family.0 != entry {
                continue;
            }
            for (_, slots, _) in roots {
                let table = &r.directions.policies[family];
                let model = r.runs[family].admission.as_ref().unwrap();
                let w = table.width(model, slots);
                let n = slots.len();
                match id {
                    "commit.origins" => {
                        assert_eq!((w.origins, w.snapshot, w.staged, w.cursor), (2, 2, 2, 2));
                    }
                    "actors.cold" | "isolation.full" => assert_eq!(
                        (w.origins, w.snapshot, w.staged, w.cursor),
                        (0, n, n, 2 * n)
                    ),
                    "waits.self" => assert_eq!(w.cursor, 2),
                    "controls.debit_inline_active_debit_once_baseline" => assert_eq!(w.key, 1),
                    _ => {}
                }
            }
        }
        let mut totals = [0usize; limits::BRANCHES];
        let mut last = [0; 6];
        assert_eq!(l.validation_in, l.validation_out);
        for (i, s) in l.segments.iter().enumerate() {
            assert_eq!(s.start, last);
            last = s.finish;
            let branches = s.branches.iter().sum::<usize>();
            assert_eq!(branches, s.finish[1] - s.start[1]);
            assert_eq!(s.branches[0], s.finish[0] - s.start[0]);
            for (dest, n) in totals.iter_mut().zip(s.branches) {
                *dest += n;
            }
            let mut cut = false;
            for d in l.denied.iter().filter(|d| d.segment == i) {
                cut = true;
                let Reason::ProofBudget(k, n, max) = d.reason else {
                    unreachable!()
                };
                assert!(d.position.last().unwrap() < &d.end);
                assert_eq!(n, max + 1);
                suffix += match k {
                    "entry" | "operation" => (1..=3).map(|j| s.finish[j] - d.at[j]).sum::<usize>(),
                    "max_states" => s.finish[4] - d.at[4],
                    "queries" => s.finish[5] - d.at[5],
                    _ => 0,
                };
            }
            let edges = s
                .node
                .and_then(|n| groups.remove(&(entry, &s.peer, n, s.actor)))
                .unwrap_or_default();
            parent(r, entry, s, &edges, cut, expected.is_some());
        }
        assert_eq!(last, l.balances());
        if let Some((branches, seeds, typed)) = expected {
            assert_eq!(totals, branches, "{id} {}", name(entry));
            assert_eq!((l.seed_assignments, l.typed), (seeds, typed));
        }
        entries.push(snapshot(entry, l));
    }
    assert!(groups.is_empty());
    (array(entries), suffix)
}

fn wide_seed() {
    // Two equality classes for b relative to a, each with a full
    // 4,096-value integer product. Only the first class fits.
    let a=checked("component c {port run(a:Uuid,b:Uuid,n:Int(0..4095)) port tick()}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}");
    let p = assess(&a);
    let r = p.operational.as_ref().unwrap();
    let (entry, l) = r.ledgers.iter().find(|(_, l)| l.descriptors > 0).unwrap();
    assert_eq!(l.seed_prefixes, [4096]);
    assert_eq!(
        l.seed_stops,
        [(0, 0, 0, 4096, Reason::ProofBudget("operation", 4097, 4096))]
    );
    let reached = &r.states[&((entry.clone(), entry.clone()), 0)][0];
    assert_eq!(reached.len(), 4096);
    assert!(
        reached
            .iter()
            .all(|world| world.inputs["a"] == world.inputs["b"])
    );
}

fn projected_rejections() {
    use crate::candidate::operational::events::Probe;
    let observed = "component c {port run() port tick(){returns {ok:Int(0..4096)} ensures:false}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:let n=c.tick() return ok()}}";
    // A lone SAT representative settles the observer-free projection.
    // The disabled machine transition excludes the successful channel.
    let unobserved = "datastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}
component c {port run() [writes:[db.t]] port change()
 [stored_in:db.t.status,states:['Open','Done']] machine M {'Open' -> 'Done' on change 'Done' -> 'Open' on tick}
 [writes:[db.t]] port tick(){returns {ok:Int(0..4096)}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:let n=c.tick() return ok()}}";
    let split = observed.replace("return ok()", "if n == 0 {return ok()} else {return ok()}");
    for (source, closure, count) in [
        (observed, "wrong_exhaustion", 1),
        (split.as_str(), "wrong_exhaustion", 2),
        (unobserved, "wrong_observer_free", 1),
    ] {
        let input = checked(source);
        let baseline = assess(&input);
        let report = baseline.operational.as_ref().unwrap();
        if report.backend().0 == "none" {
            assert!(
                report
                    .omissions
                    .iter()
                    .any(|(_, s, reason)| s.node.is_some()
                        && *reason == Reason::MissingEvidence("solver"))
            );
            assert!(report.hit_sites.iter().all(|(s, _)| s.node.is_none()));
            continue;
        }
        assert!(
            report.hit_sites.iter().any(|(s, _)| s.node.is_some()),
            "{source}: {:?}",
            report.omissions
        );
        let ledger = report
            .ledgers
            .values()
            .find(|l| l.descriptors != 0)
            .unwrap();
        assert_eq!(ledger.constructed, count);
        assert_eq!(ledger.recharged, 0);
        for (probe, reason) in [
            (Probe::DropRepresentative, "missing_representative"),
            (Probe::ChangeRepresentative, "wrong_representative"),
            (Probe::ChangeCompletion, closure),
        ] {
            reject(source, probe, None, reason, 1);
        }
    }
}

fn rejected() {
    use crate::candidate::operational::events::Probe;
    let basic="component c {port run(flag:Bool) port tick()}
flow f for c.run {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}";
    let pin = |v| Tuple::from([("flag".to_owned(), Value::Bool(v))]);
    reject(basic, Probe::SeedBool, None, "root_input", 0);
    reject(
        basic,
        Probe::SwappedPins,
        Some(vec![pin(false), pin(true)]),
        "root_pin",
        1,
    );
    let invocation = |declaration: &str, call: &str| {
        format!("component c {{port run() {declaration}}}
flow f for c.run {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}} steps {{s:{call} return ok()}}}}")
    };
    reject(
        &invocation("port tick(x:Int(1..1))", "c.tick(0)"),
        Probe::Argument,
        None,
        "rejected_tuple",
        1,
    );
    reject(
        &invocation(
            "port tick(x:Int(0..1)){requires: input.x == 1}",
            "c.tick(0)",
        ),
        Probe::Precondition,
        None,
        "wrong_precondition",
        1,
    );
    reject(
        &invocation(
            "port tick(){requires: c.X.state == 'Done'} port change() [states:['Open','Done']] machine X {'Open' -> 'Done' on change}",
            "c.tick()",
        ),
        Probe::Precondition,
        None,
        "wrong_precondition",
        1,
    );
    reject(
        &invocation("port tick(){returns {ok:void when false}}", "c.tick()"),
        Probe::Impossible,
        None,
        "missing_channel",
        1,
    );
    let database = "datastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}";
    let no_ok = invocation(
        "[writes:[db.t]] port tick(){returns {ok:void when false,logic_err:['No' when false],env_err:['Busy']}}",
        "c.tick() catch {'No'=>return ok() 'Busy'=>return ok()}",
    );
    reject(
        &format!("{database} {no_ok}"),
        Probe::NonTotal,
        None,
        "wrong_permission",
        1,
    );
}

fn reject(
    source: &str,
    probe: crate::candidate::operational::events::Probe,
    seed: Option<Vec<Tuple>>,
    why: &str,
    roots: usize,
) {
    let input = checked(source);
    let rejected = std::rc::Rc::new(std::cell::RefCell::new(None));
    let err = input
        .assess_with(
            &Scope::Full,
            &ClaimRequest::All,
            ProofOptions::default(),
            Capability::Actors,
            Inputs {
                seed,
                probe: Some(probe),
                rejected: Some(rejected.clone()),
                ..Inputs::default()
            },
        )
        .err()
        .expect("invalid proposal supplied verdict");
    let report = rejected.take().unwrap();
    assert_eq!(err.code, why);
    assert_eq!(report.events.invalid, Some(why));
    assert!(report.results.is_empty());
    assert_eq!(report.events.roots, roots);
    assert!(report.events.edges.is_empty());
    assert!(report.hit_sites.iter().all(|(s, _)| s.node.is_none()));
    assert!(report.runs.values().all(|run| run.audit.hits.is_empty()));
}
