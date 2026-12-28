//! Local lineage controls over paid observations, before terminal selection.
use super::{
    ClaimRequest, Comparison, Grants, Intent, ProofOptions, Scope, Selection, Snapshot, analyze,
    cases,
};
use crate::candidate::{
    evidence::{Inputs, Reason, Status},
    inspection::Capability,
    operational::{
        events::Cause,
        replay::{Cursor, Relation, Step, checked},
        report::Report,
        values::{Tuple, Value},
    },
};
use crate::check::e3::{
    explore::{
        ActorPc, ExitKind,
        operational::replay::{
            Action,
            hits::{Fact, Resources, Stage},
        },
    },
    model::operational::Channel,
};

pub(super) fn lineage(base: &Snapshot) {
    for id in ["lineage", "generation", "duplicate"] {
        let input = analyze(cases::fixture(base, id).expect("frozen world input"));
        let assessment = input
            .assess_with(
                &Scope::Full,
                &ClaimRequest::All,
                ProofOptions::default(),
                Capability::Effects,
                Inputs {
                    operational_grants: Some(Grants::uniform(Scope::Full)),
                    intent: Intent::request(id, Comparison::Proof, Selection::All, vec![]),
                    lineage: true,
                    ..Inputs::default()
                },
            )
            .unwrap_or_else(|e| panic!("lineage {id}: {e:?}"));
        let report = assessment.raw.operational.as_ref().unwrap();
        let relation = checked(report).unwrap();
        let expected = if id == "generation" {
            Status::Unknown
        } else {
            Status::Proved
        };
        assert_eq!(assessment.raw.status, expected, "{id}");
        assert_eq!(report.runs.len(), 1);
        assert!(report.ledgers.values().all(|l| l.denied.is_empty()));
        match id {
            "lineage" => rollback(&relation),
            "generation" => history(&relation, report),
            "duplicate" => reuse(&relation, report),
            _ => unreachable!(),
        }
    }
}

fn one<T>(mut choices: impl Iterator<Item = T>) -> T {
    let choice = choices.next().expect("required local row");
    assert!(choices.next().is_none(), "ambiguous row");
    choice
}
fn action<'a>(
    cursor: &Cursor<'a>,
    actor: usize,
    name: &str,
    channel: &Channel,
    result: &Value,
) -> Step<'a> {
    one(cursor.choices().into_iter().filter(|s| {
        let Action::Edge(_, edge) = &s.link.action else {
            return false;
        };
        let row = s.row.as_ref().unwrap();
        edge.actor == actor
            && edge.trace.step == name
            && edge.cause == Cause::Call(channel.clone())
            && &row.grouped.binding.result == result
    }))
}
fn advance<'a>(
    cursor: &Cursor<'a>,
    name: &str,
    channel: &Channel,
    result: &Value,
) -> (Step<'a>, Cursor<'a>) {
    let step = action(cursor, 0, name, channel, result);
    let next = cursor.step(&step).expect("exact predecessor");
    (step, next)
}
fn logic(tag: &str) -> Channel {
    Channel::Logic(format!("'{tag}'"))
}

fn rollback(relation: &Relation<'_>) {
    let (root, _) = one(relation.roots());
    assert!(relation.start(root, &vec![Tuple::new()]).is_none());
    let [low, high] = [false, true].map(|flag| {
        let input = Tuple::from([("flag".into(), Value::Bool(flag))]);
        let start = relation.start(root, &vec![input.clone()]).unwrap();
        let (p, bound) = advance(&start, "p", &Channel::Ok, &Value::Bool(flag));
        let copy = p.row.as_ref().unwrap();
        assert_eq!(copy.grouped.binding.actuals, input);
        assert!(copy.grouped.binding.normal);
        assert_eq!(copy.grouped.output.locals["x"], Value::Bool(flag));
        let (q, rolled) = advance(&bound, "q", &logic("Rollback"), &Value::Void);
        let erased = q.row.as_ref().unwrap();
        assert!(q.link.route.as_ref().unwrap().rollback);
        assert_eq!(erased.grouped.input, copy.advanced);
        assert_eq!(erased.grouped.output.locals["x"], Value::Bool(flag));
        assert!(erased.transferred.locals.is_empty() && erased.advanced.locals.is_empty());
        assert_eq!(erased.advanced.inputs, input);
        assert_eq!(erased.advanced.invocation, copy.grouped.input.invocation);
        assert!(rolled.at().actors[0].actor.active_tx.is_none());
        let (tail, done) = advance(&rolled, "tail", &Channel::Ok, &Value::Void);
        let last = &done.at().actors[0];
        assert_eq!(last.ordinal, None);
        assert_eq!(last.actor.pc, ActorPc::Done(ExitKind::Ok));
        assert_eq!(last.world.inputs, input);
        assert_eq!(last.world, tail.row.as_ref().unwrap().advanced);
        assert!(done.at().key.bindings[0].is_empty());
        assert!(done.choices().is_empty());
        (start, p, bound, q, rolled, tail)
    });
    let (start, p, bound, q, rolled, tail) = low;
    let (other, other_p, _, other_q, other_rolled, other_tail) = high;
    assert_eq!(start.at().key, other.at().key);
    assert_ne!(start.at().actors[0].ordinal, other.at().actors[0].ordinal);
    assert_eq!(rolled.at().key.state, other_rolled.at().key.state);
    assert_eq!(tail.after.key, other_tail.after.key);
    assert_ne!(tail.after.actors[0].world, other_tail.after.actors[0].world);
    assert!(start.step(&other_p).is_none());
    assert!(bound.step(&other_q).is_none());
    assert!(rolled.step(&other_tail).is_none());

    let mut exchanged = p.clone();
    exchanged.seed = other_p.seed;
    assert!(start.step(&exchanged).is_none());
    let mut argument = p.clone();
    argument
        .row
        .as_mut()
        .unwrap()
        .grouped
        .binding
        .actuals
        .clone_from(&other_p.row.as_ref().unwrap().grouped.binding.actuals);
    assert!(start.step(&argument).is_none());
    let mut ordinal = p;
    ordinal.row.as_mut().unwrap().grouped.binding.source =
        other_p.row.as_ref().unwrap().grouped.binding.source;
    assert!(start.step(&ordinal).is_none());
    let mut splice = q;
    splice.row = other_q.row;
    assert!(bound.step(&splice).is_none());
    let mut pre_clear = tail;
    pre_clear.after.actors = other_tail.after.actors;
    assert!(rolled.step(&pre_clear).is_none());
}

fn history(relation: &Relation<'_>, report: &Report) {
    let (root, _) = one(relation.roots());
    let start = relation.start(root, &vec![Tuple::new()]).unwrap();
    let (never, first) = advance(&start, "a", &Channel::Ok, &Value::Bool(false));
    assert_eq!(
        never.row.as_ref().unwrap().advanced.history["b"],
        Value::Skipped
    );
    let (supported, done) = advance(&first, "d", &Channel::Ok, &Value::Void);
    assert_eq!(done.at().actors[0].actor.pc, ActorPc::Done(ExitKind::Ok));

    let (_, produce) = advance(&start, "a", &Channel::Ok, &Value::Bool(true));
    let (_, again) = advance(&produce, "b", &logic("Bad"), &Value::Void);
    assert_eq!(again.at().actors[0].actor.pc, ActorPc::Step(0));
    let bad = Value::Tag("'Bad'".into());
    assert_eq!(again.at().actors[0].world.history["b"], bad);
    let (bypass, missing) = advance(&again, "a", &Channel::Ok, &Value::Bool(false));
    let row = bypass.row.as_ref().unwrap();
    assert_eq!(row.transferred.history["b"], bad);
    assert!(!row.advanced.history.contains_key("b"));
    // The actor remembers its last physical outcome independently of the
    // ambiguous reaching definition in the typed world.
    assert_eq!(
        first.at().actors[0].actor.pc,
        missing.at().actors[0].actor.pc
    );
    assert_eq!(
        first.at().key.state.machine_states,
        missing.at().key.state.machine_states
    );
    assert!(first.at().actors[0].actor.tracked_outcomes.is_empty());
    assert_eq!(
        missing.at().actors[0].actor.tracked_outcomes,
        [(1, "'Bad'".to_owned())]
    );
    assert!(missing.choices().is_empty());
    assert!(report.omissions.iter().any(|(_, site, reason)| {
        site.family.as_ref() == Some(&missing.at().node.0)
            && site.node == Some(missing.at().node.1)
            && site.actor == Some(0)
            && site.step.as_ref().is_some_and(|id| id.name() == "d")
            && *reason == Reason::MissingEvidence("binding")
    }));
    assert!(missing.step(&supported).is_none());
    assert!(again.step(&never).is_none());
    // Return through a distinct edge to the same full Key. The old suffix
    // is locally enabled, but its designated predecessor is different.
    let (_, repeat) = advance(&again, "a", &Channel::Ok, &Value::Bool(true));
    let (merged, joined) = advance(&repeat, "b", &logic("Bad"), &Value::Void);
    assert!(matches!(&merged.link.action,Action::Edge(_,edge) if edge.merged));
    assert_eq!(joined.at().key, again.at().key);
    assert_eq!(joined.at().actors, again.at().actors);
    assert!(joined.step(&bypass).is_none());
    let (same, _) = advance(&joined, "a", &Channel::Ok, &Value::Bool(false));
    assert_eq!(same.row, bypass.row);
    for stale in [bad, Value::Skipped] {
        let mut substituted = bypass.clone();
        substituted
            .row
            .as_mut()
            .unwrap()
            .advanced
            .history
            .insert("b".into(), stale);
        assert!(again.step(&substituted).is_none());
    }
}

fn deliver<'a>(cursor: &Cursor<'a>, channel: usize) -> (Step<'a>, Cursor<'a>) {
    let step = one(cursor.choices().into_iter().filter(|s| {
        matches!(&s.link.action, Action::Delivery(_, d)
            if d.channel == channel && d.accepted && d.input.is_empty())
    }));
    let next = cursor.step(&step).expect("checked dispatch");
    (step, next)
}
fn reuse(relation: &Relation<'_>, report: &Report) {
    let (ready, _) = one(relation.roots().filter(|(_, r)| r.descriptor.2));
    let model = report.runs[&ready.0].admission.as_ref().unwrap();
    let slot = model.source.as_ref().unwrap().slot_machine_idx;
    let log = one((0..model.machines.len()).filter(|&i| i != slot));
    assert_eq!(model.machines[log].counters[0].name, "writes");
    let start = relation.start(ready, &vec![]).unwrap();
    let (initial, first) = deliver(&start, 0);
    assert_eq!(initial.link.actors, [None]);
    assert_eq!(first.at().actors[0].generation, 0);
    let first_delivery = first.at().actors[0].delivery.as_ref().unwrap();
    assert_eq!((first_delivery.slot, first_delivery.wave), (0, 0));

    let (_, claimed) = advance(&first, "route", &Channel::Ok, &Value::Void);
    let (_, appended) = advance(&claimed, "append", &Channel::Ok, &Value::Void);
    let (old_exit, closed) = advance(&appended, "done", &Channel::Ok, &Value::Void);
    assert_eq!(closed.at().actors[0].ordinal, None);
    assert_eq!(closed.at().key.state.partition_obligations, 0);
    assert_eq!(closed.at().key.state.machine_counters[log][0], [1]);
    let (reuse, second) = deliver(&closed, 2);
    assert_eq!(reuse.link.actors, [None]);
    assert_eq!(second.at().actors[0].generation, 1);
    let next_delivery = second.at().actors[0].delivery.as_ref().unwrap();
    assert_eq!((next_delivery.slot, next_delivery.wave), (0, 1));
    assert_eq!(second.at().key.state.machine_counters[slot][0], [1]);
    assert_ne!(first_delivery.event, next_delivery.event);
    let (_, duplicate) = advance(&second, "route", &logic("Duplicate"), &Value::Void);
    let (new_exit, done) = advance(&duplicate, "done", &Channel::Ok, &Value::Void);
    assert_eq!(done.at().actors[0].ordinal, None);
    assert_eq!(done.at().actors[0].generation, 1);
    assert_eq!(done.at().actors[0].actor.pc, ActorPc::Done(ExitKind::Ok));
    assert_eq!(
        old_exit.after.actors[0].actor,
        new_exit.after.actors[0].actor
    );
    assert_eq!(
        old_exit.after.key.state.machine_counters,
        new_exit.after.key.state.machine_counters
    );
    assert!(duplicate.step(&old_exit).is_none());
    let mut stale = new_exit.clone();
    stale.before.actors[0].generation = 0;
    assert!(duplicate.step(&stale).is_none());
    let mut wave = new_exit.clone();
    wave.before.actors[0].delivery.as_mut().unwrap().wave = 0;
    assert!(duplicate.step(&wave).is_none());
    let mut replacement = reuse;
    replacement.after.actors[0].clone_from(&first.at().actors[0]);
    assert!(closed.step(&replacement).is_none());

    // A second concurrent invocation reuses the source slot but not the actor.
    let (concurrent, both) = deliver(&first, 2);
    assert_eq!(concurrent.link.actors, [Some(0), None]);
    assert_eq!(both.at().actors[0], first.at().actors[0]);
    assert_eq!(both.at().actors[1].generation, 0);
    assert_eq!(both.at().actors[1].delivery.as_ref().unwrap().wave, 1);
    let claim = action(&both, 1, "route", &Channel::Ok, &Value::Void);
    let moved = both.step(&claim).unwrap();
    assert_eq!(moved.at().actors[0], both.at().actors[0]);
    assert_eq!(moved.at().canonical, [0, 1]);
    let other = action(&both, 0, "route", &Channel::Ok, &Value::Void);
    let reordered = both.step(&other).unwrap();
    assert_eq!(reordered.at().canonical, [1, 0]);
    let mut swapped = claim;
    swapped.before.actors.swap(0, 1);
    assert!(both.step(&swapped).is_none());
}

use super::{Analysis, Case, INVALID, Inspection, RequestError, UNRESOLVED, mutants};
use crate::candidate::{
    calls::domains::Domain,
    inspection::{
        Assessment, COMPILES, EXPLORES, FileRights, LOOKUPS, SPAWN_ATTEMPTS,
        operations::{
            changes::Replay,
            paths::{self as projection, Segment},
        },
    },
    operational::{
        mutation::{self, Rejection, Variant},
        replay::{Execution, PathCase, Script, check},
    },
};
use crate::check::e3::{
    explore::operational::replay::{Call, Directive, Expected, Next, Operation},
    model::CompiledInvTrigger as When,
};
use std::rc::Rc;

/// Only these frozen cases may be requested through the caller-facing wrapper.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Registered {
    Timeout,
    Remote,
    Decline,
    Success,
    Busy,
    Merged,

    Unready,
    Rollback,
    History,
    Slot,
    Masked,
    Split,
    Joint,
}
const PATHS: &[(&str, Registered)] = &[
    ("path.checkout.timeout", Registered::Timeout),
    ("path.checkout.remote", Registered::Remote),
    ("path.checkout.decline", Registered::Decline),
    ("path.checkout.success", Registered::Success),
    ("path.busy", Registered::Busy),
    ("path.busy.merge", Registered::Merged),
    ("path.unready", Registered::Unready),
    ("path.rollback", Registered::Rollback),
    ("path.history", Registered::History),
    ("path.slot", Registered::Slot),
    ("path.masked", Registered::Masked),
    ("path.split", Registered::Split),
    ("joint.full", Registered::Joint),
];
pub(super) fn designated(id: &str) -> Option<Registered> {
    PATHS.iter().find(|r| r.0 == id).map(|p| p.1)
}
impl Registered {
    pub(super) const fn asset(self) -> &'static str {
        match self {
            Self::Timeout | Self::Remote | Self::Decline | Self::Success => "checkout.valid",
            Self::Busy | Self::Merged | Self::Unready => "reaper",
            Self::Rollback => "lineage",
            Self::History => "generation",
            Self::Slot => "duplicate",
            Self::Masked | Self::Split => "pay.inline",
            Self::Joint => "joint",
        }
    }
    fn scripts(self) -> Vec<Script> {
        vec![match self {
            Self::Timeout | Self::Remote | Self::Decline | Self::Success => checkout(self),
            Self::Busy | Self::Merged | Self::Unready => reaper(self),
            Self::Rollback => return vec![rolled(false), rolled(true)],
            Self::History => producer(false),
            Self::Slot => duplicate("slot"),
            Self::Masked => payment("pay.inline", "masked"),
            Self::Split => payment("pay.inline", "split"),
            Self::Joint => joint_script(),
        }]
    }
}
/// Reject missing, repeated and exchanged descriptors before resolving any binding.
pub(super) fn authorize(case: &Case) -> Result<(), RequestError> {
    let path = designated(case.id).ok_or(INVALID)?;
    if case.paths.as_slice() != [path]
        || case.options != ProofOptions::default()
        || case.origin != Comparison::Proof
        || case.request != ClaimRequest::All
        || case.selection != Selection::All
        || !case.lifts.is_empty()
        || !case.changes.is_empty()
        || case.mutation.is_some()
    {
        return Err(INVALID);
    }
    Ok(())
}
fn uuid() -> Value {
    Value::Opaque(Domain::Opaque(None), 0)
}
fn state(machines: &[&'static str], obligations: &[&'static str]) -> Expected {
    Expected {
        resources: Resources::default(),
        machines: machines.iter().map(|&name| (name, vec![])).collect(),
        open: obligations.iter().map(|&name| (Some(0), name)).collect(),
        source: None,
    }
}
fn call(name: &'static str, port: &'static str, next: Next) -> Call {
    Call {
        aborted: false,
        ready: None,
        staged: None,
        suppressed: vec![],
        name,
        port,
        args: Tuple::new(),
        value: Value::Void,
        channel: Channel::Ok,
        attempt: 1,
        local: vec![],
        remote: vec![],
        key: vec![],
        guard: None,
        next,
    }
}
fn action_at(actor: usize, call: Call, after: Expected) -> Directive {
    Directive {
        actor,
        generation: 0,
        action: Operation::Call(Box::new(call)),
        after,
    }
}
fn pay(channel: Channel, attempt: u8, next: Next, remote: bool, total: u8) -> Call {
    Call {
        args: Tuple::from([
            ("id".into(), uuid()),
            ("amount_cents".into(), Value::Int(100)),
        ]),
        local: vec![channel == Channel::Ok],
        remote: vec![("psp", remote, total)],
        channel,
        attempt,
        ..call("s4_charge_payment", "charge", next)
    }
}
fn checkout(which: Registered) -> Script {
    let name = match which {
        Registered::Timeout => "checkout.timeout",
        Registered::Remote => "checkout.remote",
        Registered::Decline => "checkout.decline",
        Registered::Success => "checkout.success",
        _ => unreachable!(),
    };
    let basket = Tuple::from([
        ("order_id".into(), uuid()),
        ("verified".into(), Value::Bool(true)),
        ("tier".into(), Value::Tag("'STANDARD'".into())),
        ("discount_pct".into(), Value::Int(0)),
        ("promo_pct".into(), Value::Int(0)),
        ("subtotal_cents".into(), Value::Int(100)),
        ("total_cents".into(), Value::Int(100)),
    ]);
    let retry = matches!(which, Registered::Timeout | Registered::Remote);
    let debited = which == Registered::Remote;
    let stock = "StockObligation";
    let charge = "ChargeObligation";
    let mut actions = vec![action_at(
        0,
        call(
            "s3_reserve_stock",
            "reserveStock",
            Next::Step("s4_charge_payment", 1),
        ),
        state(&["Held", "Uncharged"], &[stock]),
    )];
    let mut leaks = vec![];
    if which == Registered::Success {
        actions.push(action_at(
            0,
            pay(Channel::Ok, 1, Next::Exit(ExitKind::Ok), true, 1),
            state(&["Held", "Captured"], &[stock, charge]),
        ));
        leaks.extend([charge, stock]);
    } else {
        let mut open = vec![stock];
        if retry {
            open.push(charge);
            leaks.push(charge);
            actions.push(action_at(
                0,
                pay(
                    Channel::Environment("'GatewayTimeout'".into()),
                    1,
                    Next::Step("s4_charge_payment", 2),
                    debited,
                    u8::from(debited),
                ),
                state(&["Held", "Uncharged"], &open),
            ));
        }
        actions.push(action_at(
            0,
            pay(
                logic("CardDeclined"),
                1 + u8::from(retry),
                Next::Step("c1_release_stock", 1),
                false,
                u8::from(debited),
            ),
            state(&["Held", "Uncharged"], &open),
        ));
        let exit = Next::Exit(ExitKind::LogicErr("'CheckoutAborted'".into()));
        actions.push(action_at(
            0,
            Call {
                guard: Some(false),
                ..call("c1_release_stock", "releaseStock", exit)
            },
            state(&["Released", "Uncharged"], &leaks),
        ));
    }
    Script {
        name,
        entry: "checkout_flow",
        peer: "checkout_flow",
        seed: vec![basket],
        ready: false,
        initial: state(&["Free", "Uncharged"], &[]),
        actions,
        property: "no_unhandled_actor_obligations",
        when: When::FlowExit,
        failed: !leaks.is_empty(),
        leaks,
    }
}
fn reaper(which: Registered) -> Script {
    let (name, warming, right) = match which {
        Registered::Busy => ("busy", false, false),
        Registered::Merged => ("busy.merge", false, true),
        Registered::Unready => ("unready", true, false),
        _ => unreachable!(),
    };
    let at = |tag| state(&[tag], &[]);
    let start = Call {
        value: Value::Bool(warming),
        guard: Some(warming),
        ..call(
            "s",
            "choose",
            Next::Step(if warming { "w" } else { "a" }, 1),
        )
    };
    let mut actions = vec![action_at(0, start, at("ReadyIdle"))];
    if warming {
        actions.push(action_at(
            0,
            call("w", "warm", Next::Step("o", 1)),
            at("Warming"),
        ));
        actions.push(action_at(
            0,
            call("o", "observe", Next::Exit(ExitKind::Ok)),
            at("ObservedUnready"),
        ));
    } else {
        let via = if right { "right" } else { "left" };
        actions.push(action_at(
            0,
            call("a", "check_ready", Next::Step("j", 1)),
            at("ReadyIdle"),
        ));
        actions.push(action_at(
            1,
            call("b", "begin_turn", Next::Exit(ExitKind::Ok)),
            at("Busy"),
        ));
        let fork = Call {
            channel: if right {
                logic("Alternate")
            } else {
                Channel::Ok
            },
            ..call("j", "fork", Next::Step(via, 1))
        };
        actions.push(action_at(0, fork, at("Busy")));
        actions.push(action_at(
            0,
            call(via, "delay", Next::Step("e", 1)),
            at("Busy"),
        ));
        actions.push(action_at(
            0,
            call("e", "stop_and_remove_agent", Next::Exit(ExitKind::Ok)),
            at("EvictedWhileBusy"),
        ));
    }
    Script {
        name,
        entry: "reap",
        peer: "turn",
        seed: vec![Tuple::new(), Tuple::new()],
        ready: false,
        initial: at("ReadyIdle"),
        actions,
        property: "safe",
        when: When::Always,
        failed: true,
        leaks: vec![],
    }
}
fn source(
    generated: bool,
    tag: &'static str,
    attempt: i8,
    pending: bool,
    active: bool,
) -> Expected {
    let mut machines = vec![(tag, vec![attempt])];
    if generated {
        machines.push(("Idle", vec![0]));
    }
    Expected {
        resources: Resources::default(),
        machines,
        open: if pending {
            vec![(None, "Pending")]
        } else {
            vec![]
        },
        source: Some((
            u16::from(attempt > 0),
            0,
            0,
            u8::from(active),
            u8::from(pending),
        )),
    }
}
fn ack(analysis: &Analysis, generated: bool, changed: bool) -> Script {
    let (name, entry, step, initial, active, end, property) = if generated {
        (
            if changed {
                "generated"
            } else {
                "transport.ack"
            },
            "process_order",
            "handle_msg",
            "Queued",
            "Delivering",
            "Acked",
            "NoSilentDrop",
        )
    } else {
        (
            if changed { "one.leak" } else { "one" },
            "process",
            "finish",
            "Ready",
            "Active",
            "Done",
            "no_pending",
        )
    };
    let mut message = Tuple::new();
    let mut operation = call(step, "ack", Next::Exit(ExitKind::Ok));
    if generated {
        // Resolve the nominal payload from the checked source, never a proof sample.
        let input = analysis.result.as_ref().unwrap();
        let owner = &one(input
            .lowered
            .products
            .iter()
            .filter(|(id, _)| id.name() == "OrderCreated"))
        .1
        .payload_id;
        let payload = Value::Record(Tuple::from([("order_id".into(), uuid())]));
        message.insert(
            "msg".into(),
            Value::Distinct(owner.clone(), Box::new(payload)),
        );
        operation.remote.push(("message_broker", true, 1));
    }
    Script {
        name,
        entry,
        peer: entry,
        seed: vec![],
        ready: true,
        initial: source(generated, initial, 0, false, false),
        actions: vec![
            Directive {
                actor: 0,
                generation: 0,
                action: Operation::Spawn("inbox", 0, message),
                after: source(generated, active, 1, true, true),
            },
            action_at(0, operation, source(generated, end, 1, changed, false)),
        ],
        property,
        when: When::Quiescence,
        failed: changed,
        leaks: if changed { vec!["Pending"] } else { vec![] },
    }
}

fn exercise<'a>(input: &'a Analysis, parent: &Assessment<'_>, script: Script) -> Execution<'a> {
    let variant = &mutation::trace(&parent.raw).unwrap().variant;
    let n = script.actions.len();
    let name = script.name;
    let path = PathCase::bind(&variant.grants, variant, script).unwrap();
    let work = EXPLORES.get();
    let execution = check(input, variant, &path)
        .unwrap_or_else(|e| panic!("required replay {name} failed: {e:?}"));
    assert!(EXPLORES.get() > work);
    assert_eq!(execution.work, n);
    assert!(
        execution.same_parent(parent),
        "observer changed {name} parent"
    );
    let after = variant.assess(input).unwrap();
    assert!(
        execution.same_parent(&after),
        "observer changed following {name} assessment"
    );
    assert!(
        after
            .raw
            .operational
            .as_ref()
            .unwrap()
            .bindings
            .as_ref()
            .unwrap()
            .lineage
            .is_none()
    );
    for scope in [
        Scope::Full,
        Scope::Public,
        Scope::Local(execution.record.family.0.namespace.join("::")),
    ] {
        let grants = Grants::uniform(scope);
        let view = |p: &Assessment<'_>| {
            p.projected(&grants, &Selection::All)
                .unwrap()
                .priced(usize::MAX)
                .unwrap()
        };
        let first = view(parent);
        assert_eq!(first, view(&execution.proof));
        assert_eq!(first, view(&after));
    }
    assert_eq!(
        execution.record.fingerprint,
        crate::catalog::sha256_hex(&execution.record.bytes)
    );
    execution
}
fn replay_view(execution: &Execution<'_>, grants: &Grants) -> Inspection {
    let v = projection::replay(execution, grants, &Selection::All)
        .expect("authorized replay projection");
    assert_eq!(v.details.summary.unwrap().replay, Replay::Checked);
    if grants == &Grants::uniform(Scope::Full) {
        assert_eq!(v.details.replay.len(), execution.work + 1);
        assert!(matches!(
            v.details.replay.last(),
            Some(Segment::Terminal { .. })
        ));
    }
    v
}

pub(super) fn acknowledge(
    old: (&Analysis, &Assessment<'_>),
    new: (&Analysis, &Assessment<'_>),
    generated: bool,
) {
    let before = exercise(old.0, old.1, ack(old.0, generated, false));
    let after = exercise(new.0, new.1, ack(new.0, generated, true));
    let a = &before.record;
    let b = &after.record;
    assert_ne!(a, b);
    assert_ne!(a.fingerprint, b.fingerprint);
    assert_eq!(a.root, b.root);
    assert_eq!(a.steps[0], b.steps[0]);
    assert_eq!(
        a.steps[1].key.state.machine_states,
        b.steps[1].key.state.machine_states
    );
    assert_eq!(before.terminal.state.partition_obligations, 0);
    assert_eq!(after.terminal.state.partition_obligations, 1);
    assert_eq!(before.terminal.trigger, When::Quiescence);
    assert!(before.terminal.facts.iter().all(|f| f.holds));
    assert!(after.simultaneous(&after));
    assert!(!before.simultaneous(&after));
    assert!(
        after
            .terminal
            .facts
            .iter()
            .filter_map(Fact::failure)
            .eq(["E_INVARIANT_VIOLATED", "E_OBLIGATION_LEAK"])
    );
    let full = Grants::uniform(Scope::Full);
    for execution in [&before, &after] {
        let projected = replay_view(execution, &full);
        let v = projected.clone().priced(usize::MAX).unwrap();
        assert_eq!(projected.clone().priced(v.cost).unwrap(), v);
        let partial = projected.clone().priced(v.cost - 1).unwrap();
        assert!(partial.truncated && partial.details.replay.len() < v.details.replay.len());
        assert_eq!(partial.details.summary, v.details.summary);
        assert_eq!(
            projected
                .clone()
                .priced(v.summary_cost - 1)
                .unwrap_err()
                .code,
            "E_BUDGET"
        );
        let summary = projected.priced(v.summary_cost).unwrap();
        assert!(summary.truncated && summary.details.replay.is_empty());
        assert_eq!(summary.details.summary, v.details.summary);
        assert!(matches!(v.details.replay[0], Segment::Delivery(_)));
        assert!(matches!(v.details.replay[1], Segment::Event(_)));
        let Segment::Terminal { holds, leaked, .. } = v.details.replay.last().unwrap() else {
            panic!("terminal")
        };
        assert_eq!(!*holds, execution.simultaneous(execution));
        assert_eq!(leaked.len(), usize::from(!*holds));
        let limited = replay_view(execution, &Grants::uniform(Scope::Public))
            .priced(usize::MAX)
            .unwrap();
        assert!(
            limited.restricted && !format!("{limited:?}").contains(&execution.record.fingerprint)
        );
    }
    // Preserve the request for the changed operand. A replay without its
    // plan must fail before any build, even on byte-identical generated input.
    let path = PathCase::bind(&full, &b.variant, ack(new.0, generated, true)).unwrap();
    let initial = counts();
    assert!(matches!(
        check(new.0, &a.variant, &path),
        Err(Rejection::Context)
    ));
    let mut stale = (*b.variant).clone();
    stale.request = if matches!(stale.request, ClaimRequest::All) {
        ClaimRequest::Claims(vec![super::Probe::new(
            &b.family.0.namespace.join("::"),
            b.family.0.name(),
        )])
    } else {
        ClaimRequest::All
    };
    assert!(matches!(
        check(new.0, &stale, &path),
        Err(Rejection::Context)
    ));
    assert_eq!(initial, counts());
}
pub(super) fn counts() -> [usize; 4] {
    [
        LOOKUPS.get(),
        COMPILES.get(),
        EXPLORES.get(),
        SPAWN_ATTEMPTS.get(),
    ]
}
fn tamper(input: &Analysis, variant: &Rc<Variant>) {
    let original = checkout(Registered::Timeout);
    let bind = |spec| PathCase::bind(&variant.grants, variant, spec).unwrap();
    let path = bind(original.clone());
    let before = counts();
    let mut changed = (**variant).clone();
    changed.requested.max_states -= 1;
    assert!(matches!(
        check(input, &changed, &path),
        Err(Rejection::Context)
    ));
    let mut limited = (**variant).clone();
    limited.grants.files.3 = FileRights::Only(std::collections::BTreeSet::new());
    assert!(matches!(
        check(input, &limited, &path),
        Err(Rejection::Authority)
    ));
    let mut overlong = original.clone();
    overlong.actions.resize(
        variant.requested.max_trace_steps + 1,
        original.actions[0].clone(),
    );
    assert!(matches!(
        PathCase::bind(&variant.grants, variant, overlong),
        Err(Rejection::Context)
    ));
    assert_eq!(before, counts());
    for change in [
        "drop",
        "surplus",
        "key",
        "fault",
        "guard",
        "trigger",
        "ordering",
        "seed",
        "assignment",
    ] {
        let mut bad = original.clone();
        let Operation::Call(payment) = &mut bad.actions[1].action else {
            panic!("payment")
        };
        match change {
            "drop" => {
                bad.actions.remove(0);
            }
            "surplus" => bad.actions.push(original.actions[3].clone()),
            "key" => payment.key.push(uuid()),
            "fault" => payment.channel = logic("CardDeclined"),
            "guard" => {
                let Operation::Call(release) = &mut bad.actions[3].action else {
                    panic!("release")
                };
                release.guard = Some(true);
            }
            "trigger" => bad.when = When::Quiescence,
            "ordering" => bad.actions.swap(1, 2),
            "seed" => bad.ready = true,
            "assignment" => {
                bad.seed[0].insert("verified".into(), Value::Bool(false));
            }
            _ => unreachable!(),
        }
        let work = EXPLORES.get();
        let failure = check(input, variant, &bind(bad));
        assert!(
            matches!(failure, Err(Rejection::Site | Rejection::Operand)),
            "{change}"
        );
        assert!(EXPLORES.get() > work);
    }
}
fn checked_checkout(input: &Analysis, group: &[Execution<'_>]) {
    let [timeout, remote, decline, success] = group else {
        panic!("checkout registry")
    };
    assert!(
        timeout.simultaneous(timeout)
            && remote.simultaneous(remote)
            && success.simultaneous(success)
    );
    assert!(!decline.simultaneous(decline) && decline.terminal.facts.iter().all(|f| f.holds));
    assert_eq!(timeout.terminal.state, remote.terminal.state);
    assert_ne!(timeout.record.fingerprint, remote.record.fingerprint);
    assert_ne!(timeout.record.steps[1], remote.record.steps[1]);
    assert!(!timeout.simultaneous(remote) && !remote.simultaneous(success));
    for e in [timeout, remote, decline] {
        let exit = e.record.steps.last().unwrap().row.as_ref().unwrap();
        assert_eq!(
            exit.grouped.input.history["c2_refund_payment"],
            Value::Skipped
        );
        let failed = e
            .terminal
            .facts
            .iter()
            .filter_map(Fact::failure)
            .collect::<Vec<_>>();
        assert_eq!(
            failed,
            if e.work == 4 {
                vec!["E_INVARIANT_VIOLATED", "E_OBLIGATION_LEAK"]
            } else {
                vec![]
            }
        );
    }
    assert!(success.terminal.facts.iter().filter_map(Fact::failure).eq([
        "E_INVARIANT_VIOLATED",
        "E_OBLIGATION_LEAK",
        "E_OBLIGATION_LEAK"
    ]));
    tamper(input, &timeout.record.variant);
}
fn checked_reaper(input: &Analysis, group: &[Execution<'_>]) {
    let [busy, merged, unready] = group else {
        panic!("reaper registry")
    };
    assert_eq!(busy.terminal, merged.terminal);
    assert_ne!(busy.record, merged.record);
    assert_ne!(busy.terminal.state, unready.terminal.state);
    // Arm zero is also used for unconditional transfers. The call must
    // independently bind the true guard, even when the arm still matches.
    let variant = &unready.record.variant;
    let mut omitted = reaper(Registered::Unready);
    let Operation::Call(start) = &mut omitted.actions[0].action else {
        panic!("guarded reaper")
    };
    assert_eq!(start.guard.take(), Some(true));
    let path = PathCase::bind(&variant.grants, variant, omitted).unwrap();
    let work = EXPLORES.get();
    assert!(matches!(check(input, variant, &path), Err(Rejection::Site)));
    assert!(EXPLORES.get() > work);
    assert_eq!(busy.record.steps[4].key, merged.record.steps[4].key);
    assert_ne!(busy.record.steps[4].link, merged.record.steps[4].link);
    assert!(matches!(&merged.record.steps[4].link.action,Action::Edge(_,e) if e.merged));
    let r = busy.proof.raw.operational.as_ref().unwrap();
    let audit = &r.runs[&busy.record.family].audit;
    let key = busy.record.target.operation().kernel_key();
    let first = audit
        .validated
        .iter()
        .find(|(h, _, _)| h.invariant.as_deref() == Some(key.as_str()))
        .unwrap();
    assert_eq!(first.0.node, unready.terminal.node);
    assert_ne!(first.0.node, busy.terminal.node);
    assert!(
        busy.terminal
            .facts
            .iter()
            .any(|f| f.name == key && !f.holds)
    );
}

fn rolled(flag: bool) -> Script {
    let empty = || state(&[], &[]);
    let mut s = ordinary(
        if flag {
            "rollback.true"
        } else {
            "rollback.false"
        },
        "Safety",
        empty(),
        false,
    );
    s.when = When::FlowExit;
    let input = Tuple::from([("flag".into(), Value::Bool(flag))]);
    s.seed = vec![input.clone()];
    let tx = Resources {
        tx: Some(Stage::Enter),
        ..Resources::default()
    };
    let mut inside = empty();
    inside.resources = tx.clone();
    s.actions = vec![
        action_at(
            0,
            Call {
                args: input,
                value: Value::Bool(flag),
                ready: Some(tx.clone()),
                staged: Some(Stage::Enter),
                ..call("p", "copy", goto("q"))
            },
            inside,
        ),
        action_at(
            0,
            Call {
                aborted: true,
                channel: logic("Rollback"),
                local: vec![false],
                ready: Some(Resources {
                    rows: vec!["db.t"],
                    ..tx
                }),
                ..call("q", "fail", goto("tail"))
            },
            empty(),
        ),
        action_at(0, call("tail", "done", complete()), empty()),
    ];
    s
}
fn producer(stale: bool) -> Script {
    let empty = || state(&[], &[]);
    let mut s = ordinary(
        if stale {
            "history.stale"
        } else {
            "history.never"
        },
        "Safety",
        empty(),
        false,
    );
    s.when = When::FlowExit;
    let choose = |take| {
        action_at(
            0,
            Call {
                value: Value::Bool(take),
                guard: Some(take),
                ..call("a", "choose", goto(if take { "b" } else { "d" }))
            },
            empty(),
        )
    };
    if stale {
        s.actions.push(choose(true));
        s.actions.push(action_at(
            0,
            Call {
                channel: logic("Bad"),
                ..call("b", "produce", goto("a"))
            },
            empty(),
        ));
    }
    s.actions.push(choose(false));
    s.actions.push(action_at(
        0,
        Call {
            guard: Some(false),
            ..call("d", "observe", complete())
        },
        empty(),
    ));
    s
}
/// Only a matched descriptor and a complete parent may enter this projection.
pub(super) fn inspect(
    input: &Analysis,
    parent: &Assessment<'_>,
    case: &Case,
    grants: &Grants,
    journal: &mut super::records::Journal,
) -> Result<Inspection, RequestError> {
    authorize(case)?;
    let path = designated(case.id).ok_or(INVALID)?;
    let group = path
        .scripts()
        .into_iter()
        .map(|s| exercise(input, parent, s))
        .collect::<Vec<_>>();
    match (path, group.as_slice()) {
        (Registered::Rollback, [first, second]) => {
            assert_ne!(first.record.seed, second.record.seed);
            assert_eq!(first.terminal.state, second.terminal.state);
            assert_ne!(first.record.fingerprint, second.record.fingerprint);
            for execution in [first, second] {
                let record = &execution.record;
                let [initial, rollback, tail] = record.steps.as_slice() else {
                    panic!("rollback steps")
                };
                assert_ne!(initial.actors[0].ordinal, None);
                assert!(rollback.link.route.as_ref().unwrap().rollback);
                assert!(rollback.actors[0].world.locals.is_empty());
                assert_eq!(tail.actors[0].world.inputs, record.seed[0]);
                assert_eq!(tail.actors[0].ordinal, None);
            }
        }
        (Registered::History, [e]) => {
            assert_eq!(e.proof.raw.status, Status::Unknown);
            let report = e.proof.raw.operational.as_ref().ok_or(INVALID)?;
            history(&checked(report).ok_or(INVALID)?, report);
            let v = &e.record.variant;
            let stale = PathCase::bind(grants, v, producer(true)).map_err(|_| INVALID)?;
            let n = EXPLORES.get();
            let rejection = check(input, v, &stale)
                .err()
                .expect("stale invocation rejected");
            assert!(matches!(rejection, Rejection::Site));
            journal.stale(rejection);
            assert!(EXPLORES.get() > n);
        }
        (Registered::Slot, [e]) => {
            let r = e.proof.raw.operational.as_ref().ok_or(INVALID)?;
            reuse(&checked(r).ok_or(INVALID)?, r);
        }
        (_, [_]) => {}
        _ => return Err(INVALID),
    }
    let mut views = group.iter().map(|execution| replay_view(execution, grants));
    let mut joined = views.next().ok_or(INVALID)?;
    for v in views {
        joined.details.replay.extend(v.details.replay);
    }
    for execution in group {
        journal.replay(execution);
    }
    Ok(joined)
}

/// Return only a pre-registered descriptor. A skipped reserve admits no call.
pub(super) fn mutation_path(
    input: &Analysis,
    asset: &'static str,
    changed: bool,
) -> Option<Script> {
    Some(match asset {
        "transport.ack" | "ack.incremental" => ack(input, true, changed),
        "one" | "one.leak" => ack(input, false, changed),
        "held.skip" | "held.loose.skip" => return None,
        _ => authored(asset),
    })
}
pub(super) fn executions(base: &Snapshot) {
    mutants::replays(base);
    extras(base);
    payments(base);
    lift_paths(base);
    for &(id, path) in PATHS {
        let mut case = Case {
            id,
            mutation: None,
            paths: vec![path],
            request: ClaimRequest::All,
            selection: Selection::All,
            changes: vec![],
            lifts: vec![],
            origin: Comparison::Proof,
            options: ProofOptions::default(),
            budget: usize::MAX,
        };
        let source = cases::fixture(base, path.asset()).unwrap();
        let before = counts();
        assert_eq!(
            super::run_case(source.clone(), Scope::Public, &case),
            Err(UNRESOLVED)
        );
        case.paths.push(path);
        assert_eq!(
            super::run_case(source.clone(), Scope::Full, &case),
            Err(INVALID)
        );
        case.paths.clear();
        assert_eq!(
            super::run_case(source.clone(), Scope::Full, &case),
            Err(INVALID)
        );
        case.paths.push(if path == Registered::Busy {
            Registered::Timeout
        } else {
            Registered::Busy
        });
        assert_eq!(
            super::run_case(source.clone(), Scope::Full, &case),
            Err(INVALID)
        );
        assert_eq!(before, counts());
        case.paths = vec![path];
        let row = super::run_case(source, Scope::Full, &case)
            .unwrap_or_else(|e| panic!("registered path {id} {e:?}"));
        assert_eq!(row.outcome.replay, Replay::Checked);
        let v = row.inspection;
        assert!(!v.truncated);
        assert_eq!(
            v.details
                .replay
                .iter()
                .filter(|s| matches!(s, Segment::Terminal { .. }))
                .count(),
            if path == Registered::Rollback { 2 } else { 1 }
        );
    }
    // Cross-path comparisons share a single parent, distinct from the
    // individual, explicitly identified retrievals above.
    for (asset, paths) in [
        (
            "checkout.valid",
            vec![
                Registered::Timeout,
                Registered::Remote,
                Registered::Decline,
                Registered::Success,
            ],
        ),
        (
            "reaper",
            vec![Registered::Busy, Registered::Merged, Registered::Unready],
        ),
    ] {
        let input = analyze(cases::fixture(base, asset).unwrap());
        let parent = direct(&input, asset, vec![]);
        let group = paths
            .into_iter()
            .flat_map(Registered::scripts)
            .map(|s| exercise(&input, &parent, s))
            .collect::<Vec<_>>();
        if asset == "reaper" {
            checked_reaper(&input, &group);
        } else {
            checked_checkout(&input, &group);
        }
    }
}

fn complete() -> Next {
    Next::Exit(ExitKind::Ok)
}
fn goto(label: &'static str) -> Next {
    Next::Step(label, 1)
}
fn counter(tag: &'static str, n: i8) -> Expected {
    Expected {
        machines: vec![(tag, vec![n])],
        ..state(&[], &[])
    }
}
fn ordinary(name: &'static str, property: &'static str, initial: Expected, failed: bool) -> Script {
    Script {
        name,
        entry: "f",
        peer: "f",
        ready: false,
        initial,
        seed: vec![Tuple::new()],
        actions: vec![],
        property,
        when: When::Always,
        failed,
        leaks: vec![],
    }
}
pub(super) fn held(name: &'static str) -> Script {
    let mut s = ordinary(name, "once", counter("Free", 0), name == "held.two");
    s.actions.push(action_at(
        0,
        call("a", "reserve", goto("b")),
        counter("Held", 0),
    ));
    s.actions.push(action_at(
        0,
        call("b", "charge", complete()),
        counter("Held", if name.ends_with("two") { 2 } else { 1 }),
    ));
    s
}
fn confirm(name: &'static str) -> Script {
    let mut s = ordinary(
        name,
        "confirmed",
        state(&["Draft", "Absent"], &[]),
        name != "confirm",
    );
    s.when = When::Quiescence;
    let receipt = if s.failed { "Absent" } else { "Sent" };
    s.actions.push(action_at(
        0,
        call("a", "finish", complete()),
        state(&["Committed", receipt], &[]),
    ));
    s
}
fn pop(name: &'static str) -> Script {
    let mut s = ordinary(name, "closed", state(&[], &[]), name != "pop");
    s.when = When::FlowExit;
    if s.failed {
        s.leaks.push("Frame");
    }
    s.actions.push(action_at(
        0,
        call("a", "push", goto("b")),
        state(&[], &["Frame"]),
    ));
    s.actions.push(action_at(
        0,
        call("b", "pop", complete()),
        state(&[], &s.leaks),
    ));
    s
}
fn cleanup(name: &'static str) -> Script {
    let mut s = ordinary(name, "clear", state(&["Free"], &[]), name != "cleanup");
    let stock = "StockObligation";
    let debit = "ChargeObligation";
    s.when = When::FlowExit;
    let held = || state(&["Held"], &[stock]);
    let open = || state(&["Held"], &[stock, debit]);
    s.actions
        .push(action_at(0, call("s", "reserve", goto("pay")), held()));
    let failure = |attempt, channel, next| Call {
        attempt,
        channel,
        remote: vec![("psp", false, 0)],
        ..call("pay", "charge", next)
    };
    s.actions.push(action_at(
        0,
        failure(
            1,
            Channel::Environment("'GatewayTimeout'".into()),
            Next::Step("pay", 2),
        ),
        open(),
    ));
    s.actions.push(action_at(
        0,
        failure(
            2,
            logic("CardDeclined"),
            goto(if s.failed { "release" } else { "cleanup" }),
        ),
        open(),
    ));
    if s.failed {
        s.leaks.push(debit);
    } else {
        s.actions.push(action_at(
            0,
            call("cleanup", "clean", goto("release")),
            held(),
        ));
    }
    s.actions.push(action_at(
        0,
        call("release", "release", complete()),
        state(&["Released"], &s.leaks),
    ));
    s
}
fn duplicate(name: &'static str) -> Script {
    let bypass = name == "duplicate.bypass";
    let mut s = ordinary(name, "once", state(&[], &[]), bypass);
    s.entry = "process";
    s.peer = "process";
    s.ready = true;
    s.seed.clear();
    let at = |event: bool, second: bool, writes: i8, live: bool| {
        let mut v = source(
            false,
            if event { "Active" } else { "Ready" },
            i8::from(event),
            !second && live,
            live,
        );
        v.machines.push((
            if bypass || writes == 0 && !live || !event {
                "New"
            } else {
                "Seen"
            },
            vec![writes],
        ));
        v.source.as_mut().unwrap().1 = u8::from(second);
        v
    };
    s.initial = at(false, false, 0, false);
    for second in [false, true] {
        let generation = usize::from(second);
        let mut after = at(true, second, i8::from(second), true);
        if !second {
            after.machines[1].0 = "New";
        }
        s.actions.push(Directive {
            actor: 0,
            generation,
            action: Operation::Spawn("inbox", generation * 2, Tuple::new()),
            after,
        });
        let mut next = |c, state| {
            s.actions.push(Directive {
                generation,
                ..action_at(0, c, state)
            });
        };
        if !bypass {
            let route = Call {
                channel: if second {
                    logic("Duplicate")
                } else {
                    Channel::Ok
                },
                ..call(
                    "route",
                    "claim",
                    goto(if second { "done" } else { "append" }),
                )
            };
            next(route, at(true, second, i8::from(second), true));
        }
        let count = 1 + i8::from(second && bypass);
        if !second || bypass {
            next(
                call("append", "append", goto("done")),
                at(true, second, count, true),
            );
        }
        next(
            call("done", "finish", complete()),
            at(true, second, count, false),
        );
    }
    s
}
fn cache(name: &'static str) -> Script {
    let mut s = ordinary(name, "one_store", counter("Cold", 0), name != "cache");
    let digest = Tuple::from([("digest".into(), Value::Int(7))]);
    s.seed = vec![digest.clone(); 2];
    let protected = !s.failed;
    let resources = |actor| Resources {
        gate: protected.then_some(actor),
        ..Resources::default()
    };
    let guarded = |actor, c| Call {
        args: digest.clone(),
        ready: Some(resources(actor)),
        ..c
    };
    let test = |actor| {
        action_at(
            usize::from(actor),
            guarded(actor, call("t", "test", goto("w"))),
            Expected {
                resources: resources(actor),
                ..counter("Cold", 0)
            },
        )
    };
    let store = |actor, count| {
        action_at(
            usize::from(actor),
            guarded(actor, call("w", "store", complete())),
            counter("Warm", count),
        )
    };
    s.actions.push(test(0));
    if s.failed {
        s.actions.push(test(1));
    }
    s.actions.push(store(0, 1));
    if s.failed {
        s.actions.push(store(1, 2));
    } else {
        let hit = Call {
            channel: logic("WarmHit"),
            ..call("t", "test", complete())
        };
        s.actions
            .push(action_at(1, guarded(1, hit), counter("Warm", 1)));
    }
    s
}
fn stamp(name: &'static str) -> Script {
    let mut s = ordinary(name, "one_write", counter("Zero", 0), name != "stamp");
    s.seed.push(Tuple::new());
    let zero = Value::Tag("'Zero'".into());
    for actor in 0..2 {
        let read = Call {
            value: zero.clone(),
            ..call("r", "read_stamp", goto("w"))
        };
        s.actions.push(action_at(actor, read, counter("Zero", 0)));
    }
    for actor in 0..2 {
        let stale = actor == 1 && !s.failed;
        let update = Call {
            channel: if stale { logic("Stale") } else { Channel::Ok },
            args: Tuple::from([("expected".into(), zero.clone())]),
            ..call("w", "update", complete())
        };
        s.actions.push(action_at(
            actor,
            update,
            counter("Changed", 1 + i8::from(actor == 1 && !stale)),
        ));
    }
    s
}
fn enqueue(name: &'static str) -> Script {
    let active = || state(&["Active", "Empty"], &[]);
    let mut s = ordinary(name, "queued", active(), name != "enqueue");
    let resources = |stage, both| Resources {
        gate: None,
        tx: Some(stage),
        rows: if both {
            vec!["User", "Outbox"]
        } else {
            vec!["User"]
        },
    };
    let staged = || Expected {
        resources: resources(Stage::Rotated, false),
        ..active()
    };
    let rotate = Call {
        local: vec![true],
        ready: Some(resources(Stage::Enter, false)),
        staged: Some(Stage::Rotated),
        ..call("a", "rotate", goto("b"))
    };
    s.actions.push(action_at(0, rotate, staged()));
    let inspect = Call {
        ready: Some(resources(Stage::Rotated, false)),
        staged: Some(Stage::Rotated),
        ..call("b", "inspect", goto("q"))
    };
    let result = if s.failed {
        state(&["Rotated", "Empty"], &[])
    } else {
        staged()
    };
    s.actions.push(action_at(0, inspect, result));
    if !s.failed {
        let put = Call {
            local: vec![true],
            ready: Some(resources(Stage::Rotated, true)),
            staged: Some(Stage::Queued),
            ..call("q", "enqueue", complete())
        };
        s.actions
            .push(action_at(0, put, state(&["Rotated", "Queued"], &[])));
    }
    s
}
fn authored(name: &'static str) -> Script {
    match name {
        "held" | "held.two" | "held.loose" | "held.loose.two" => held(name),
        "confirm" | "confirm.remove" | "confirm.self" => confirm(name),
        "pop" | "pop.leak" => pop(name),
        "cleanup" | "cleanup.decline" => cleanup(name),
        "duplicate" | "duplicate.bypass" => duplicate(name),
        "cache" | "cache.drop" => cache(name),
        "stamp" | "stamp.blind" => stamp(name),
        "enqueue" | "enqueue.move" => enqueue(name),
        _ => panic!("unregistered source {name}"),
    }
}

pub(super) fn source_path(variant: &Rc<Variant>, name: &'static str) -> PathCase {
    PathCase::bind(&variant.grants, variant, authored(name)).unwrap()
}
pub(super) fn precondition(input: &Analysis, parent: &Assessment<'_>, name: &'static str) {
    let variant = &mutation::trace(&parent.raw).unwrap().variant;
    crate::candidate::operational::replay::requires_held(input, variant, &counter("Free", 0))
        .expect("paid precondition failure");
    let mut invalid = held(name);
    invalid.actions.remove(0);
    invalid.failed = false;
    let fake = PathCase::bind(&variant.grants, variant, invalid).unwrap();
    assert!(
        check(input, variant, &fake).is_err(),
        "no legal skipped charge"
    );
}
pub(super) fn source_case<'a>(
    input: &'a Analysis,
    parent: &Assessment<'_>,
    name: &'static str,
) -> Execution<'a> {
    let spec = authored(name);
    let fail = spec.failed;
    let when = spec.when.clone();
    let execution = exercise(input, parent, spec);
    let r = &execution.record;
    let report = execution.proof.raw.operational.as_ref().unwrap();
    let model = report.runs[&r.family].admission.as_ref().unwrap();
    let target = r.target.operation().kernel_key();
    let got = r
        .steps
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            s.checks
                .iter()
                .any(|p| p.trigger == when && p.facts.iter().any(|f| f.name == target && !f.holds))
                .then_some(i)
        })
        .collect::<Vec<_>>();
    let last = r.steps.len() - 1;
    let expected = if !fail {
        vec![]
    } else if name == "duplicate.bypass" {
        vec![last - 1, last]
    } else {
        vec![last]
    };
    assert_eq!(got, expected, "first and all hits for {name}");
    assert!(
        r.checks
            .iter()
            .all(|p| p.facts.iter().all(|fact| fact.holds))
    );
    let full = replay_view(&execution, &Grants::uniform(Scope::Full));
    assert!(!full.priced(usize::MAX).unwrap().truncated);
    if name == "cache" {
        let after = r.steps[0].link.action.destination().unwrap();
        let waits = &report.events.waits[&(r.family.clone(), after)];
        assert!(
            waits
                .iter()
                .any(|w| w.actor == 1 && w.owner == 0 && w.pc == 0)
        );
        assert!(
            !report
                .calls
                .iter()
                .any(|(s, ..)| s.node == Some(after) && s.actor == Some(1))
        );
    }
    if name == "enqueue.move" {
        assert_eq!(r.steps.len(), 2);
        let actor = &execution.terminal.state.actors[0];
        let ActorPc::Step(pc) = actor.pc else {
            panic!("commit must precede enqueue")
        };
        assert_eq!(model.flows[0].steps[usize::from(pc)].name, "q");
    }
    if name.starts_with("stamp") {
        let Action::Edge(_, event) = &r.steps[last].link.action else {
            panic!("stamp update")
        };
        let guards = report
            .conditions
            .iter()
            .filter(|(site, kind, ..)| {
                site.family.as_ref() == Some(&r.family)
                    && site.actor == Some(1)
                    && site.node == Some(event.parent)
                    && *kind == "channel"
            })
            .map(|(site, _, args, _, valid)| {
                assert_eq!(args["expected"], Value::Tag("'Zero'".into()));
                (site.channel.clone().unwrap(), valid.clone().unwrap())
            })
            .collect::<Vec<_>>();
        assert_eq!(guards, [(Channel::Ok, fail), (logic("Stale"), !fail)]);
    }
    execution
}

fn direct<'a>(input: &'a Analysis, id: &'static str, lifts: Vec<super::Probe>) -> Assessment<'a> {
    let origin = if lifts.is_empty() {
        Comparison::Proof
    } else {
        Comparison::Sensitivity
    };
    input
        .assess_with(
            &Scope::Full,
            &ClaimRequest::All,
            ProofOptions::default(),
            Capability::Effects,
            Inputs {
                operational_grants: Some(Grants::uniform(Scope::Full)),
                intent: Intent::request(id, origin, Selection::All, lifts),
                ..Inputs::default()
            },
        )
        .expect("authorized path parent")
}

fn extras(base: &Snapshot) {
    let input = analyze(cases::fixture(base, "transport.dispatched").unwrap());
    let parent = direct(&input, "transport.dispatched", vec![]);
    let dispatched = dispatch(&input);
    let execution = exercise(&input, &parent, dispatched);
    assert!(execution.simultaneous(&execution));

    let input = analyze(super::views::fixture(base, "joint"));
    let parent = direct(&input, "joint.full", vec![]);
    let s = joint_script();
    let execution = exercise(&input, &parent, s);
    let mut grants = Grants::uniform(Scope::Full);
    let full = replay_view(&execution, &grants);
    assert!(!full.restricted);
    grants.current = Scope::Local("View".into());
    let limited = replay_view(&execution, &grants);
    assert!(limited.restricted);
    assert!(matches!(
        limited.details.replay.as_slice(),
        [
            Segment::Event(_),
            Segment::Restricted,
            Segment::Event(_),
            Segment::Terminal { holds: true, .. }
        ]
    ));
    let text = format!("{limited:?}");
    assert!(!text.contains("Private") && !text.contains("workers.faro"));
}

fn payment(asset: &str, name: &'static str) -> Script {
    let mut s = ordinary(name, "NoOpen", counter("Uncharged", 0), true);
    s.when = When::FlowExit;
    s.entry = "checkout";
    s.peer = "checkout";
    s.leaks.push("ChargeObligation");
    let account = Value::Opaque(Domain::Opaque(None), 1);
    let args = Tuple::from([("id".into(), uuid()), ("account".into(), account.clone())]);
    s.seed = vec![args.clone()];
    let key = match asset {
        "pay.key" => vec![uuid(), account],
        "pay.reverse" => vec![account, uuid()],
        _ => vec![uuid()],
    };
    if asset == "pay.defaults" {
        s.actions.push(action_at(
            0,
            call("prepare", "probe", goto("pay")),
            s.initial.clone(),
        ));
    }
    let retry = name != "split";
    let debit = name.contains(".applied.");
    let suppressed = name.ends_with(".suppressed");
    let decline = name == "masked";
    let mut opened = counter("Uncharged", 0);
    opened.open.push((Some(0), "ChargeObligation"));
    if retry {
        s.actions.push(action_at(
            0,
            Call {
                args: args.clone(),
                key: key.clone(),
                local: vec![false],
                remote: vec![("psp", debit, u8::from(debit))],
                channel: Channel::Environment("'Timeout'".into()),
                ..call("pay", "charge", Next::Step("pay", 2))
            },
            opened.clone(),
        ));
    }
    let apply = !decline && !suppressed;
    if !decline {
        opened.machines = vec![("Captured", vec![1])];
    }
    s.actions.push(action_at(
        0,
        Call {
            args,
            key,
            attempt: 1 + u8::from(retry),
            local: vec![!decline],
            remote: vec![("psp", apply, u8::from(debit) + u8::from(apply))],
            channel: if decline {
                logic("CardDeclined")
            } else {
                Channel::Ok
            },
            suppressed: if suppressed { vec!["psp"] } else { vec![] },
            ..call("pay", "charge", complete())
        },
        opened,
    ));
    s
}
fn payments(base: &Snapshot) {
    let input = analyze(super::refresh::input(base, "pay.inline"));
    let masked = exercise(
        &input,
        &direct(&input, "path.masked", vec![]),
        payment("pay.inline", "masked"),
    );
    let split = exercise(
        &input,
        &direct(&input, "path.split", vec![]),
        payment("pay.inline", "split"),
    );
    assert!(masked.simultaneous(&masked) && split.simultaneous(&split));
    assert!(!masked.simultaneous(&split));
    for &(asset, name) in PAYMENTS {
        let raw = analyze(super::refresh::input(base, asset));
        let lifted = name.ends_with(".repeat") && matches!(asset, "pay.inline" | "pay.spread");
        let (input, id, lifts) = if lifted {
            let probes = vec![super::Probe::new("App::Pay", "debit_once")];
            let grants = Grants::uniform(Scope::Full);
            let access = super::Access::intersect(&grants, &Selection::All);
            let keys =
                super::overrides::resolve(&access, raw.result.as_ref().unwrap(), &probes).unwrap();
            let id = if asset == "pay.inline" {
                "sensitivity/pay.inline/debit_once"
            } else {
                "sensitivity/pay.spread/debit_once"
            };
            (raw.with_lift(keys), id, probes)
        } else {
            (raw, asset, vec![])
        };
        let parent = direct(&input, id, lifts);
        let run = exercise(&input, &parent, payment(asset, name));
        assert!(run.simultaneous(&run));
    }
}

fn joint_script() -> Script {
    let empty = || state(&[], &[]);
    let mut s = ordinary("joint", "Safety", empty(), false);
    s.entry = "VisibleEntry81";
    s.peer = "assist";
    s.seed.push(Tuple::new());
    s.when = When::FlowExit;
    s.actions = vec![
        action_at(
            0,
            call("VisibleCall82", "enter", goto("VisibleFinish83")),
            empty(),
        ),
        action_at(
            1,
            call("PrivateCall82", "PrivateStep74", goto("PrivateCall85")),
            empty(),
        ),
        action_at(
            1,
            call("PrivateCall85", "PrivateFinish85", complete()),
            empty(),
        ),
        action_at(0, call("VisibleFinish83", "leave", complete()), empty()),
    ];
    s
}

fn dispatch(input: &Analysis) -> Script {
    let mut dispatched = ack(input, true, true);
    dispatched.name = "transport.dispatched";
    dispatched.actions[1] = action_at(
        0,
        call("inspect", "observe", complete()),
        source(true, "Delivering", 1, true, false),
    );
    dispatched
}

const PAYMENTS: &[(&str, &str)] = &[
    ("pay.defaults", "pay.defaults.applied.suppressed"),
    ("pay.defaults", "pay.defaults.unapplied"),
    ("pay.inline.absent", "pay.inline.absent.applied.repeat"),
    ("pay.inline.absent", "pay.inline.absent.unapplied"),
    ("pay.inline", "pay.inline.applied.repeat"),
    ("pay.inline", "pay.inline.applied.suppressed"),
    ("pay.inline.flow", "pay.inline.flow.applied.repeat"),
    ("pay.inline.flow", "pay.inline.flow.unapplied"),
    ("pay.inline.inactive", "pay.inline.inactive.applied.repeat"),
    ("pay.inline.inactive", "pay.inline.inactive.unapplied"),
    ("pay.inline.port", "pay.inline.port.applied.repeat"),
    ("pay.inline.port", "pay.inline.port.unapplied"),
    ("pay.inline", "pay.inline.unapplied"),
    ("pay.key", "pay.key.applied.suppressed"),
    ("pay.key", "pay.key.unapplied"),
    ("pay.reverse", "pay.reverse.applied.suppressed"),
    ("pay.reverse", "pay.reverse.unapplied"),
    ("pay.spread.absent", "pay.spread.absent.applied.repeat"),
    ("pay.spread.absent", "pay.spread.absent.unapplied"),
    ("pay.spread", "pay.spread.applied.repeat"),
    ("pay.spread", "pay.spread.applied.suppressed"),
    ("pay.spread.flow", "pay.spread.flow.applied.repeat"),
    ("pay.spread.flow", "pay.spread.flow.unapplied"),
    ("pay.spread.inactive", "pay.spread.inactive.applied.repeat"),
    ("pay.spread.inactive", "pay.spread.inactive.unapplied"),
    ("pay.spread.port", "pay.spread.port.applied.repeat"),
    ("pay.spread.port", "pay.spread.port.unapplied"),
    ("pay.spread", "pay.spread.unapplied"),
];

fn charges(asset: &str, lifts: &[super::Probe]) -> [Script; 2] {
    let suppressed = matches!(
        asset,
        "pay.inline" | "pay.spread" | "pay.defaults" | "pay.key" | "pay.reverse"
    ) && !lifts
        .iter()
        .any(|p| p.binding == "App::Pay" && p.spelling == "debit_once");
    let script = |suffix: &str| {
        let (_, name) = one(PAYMENTS
            .iter()
            .filter(|(source, name)| *source == asset && name.ends_with(suffix)));
        payment(asset, name)
    };
    [
        script(if suppressed {
            ".applied.suppressed"
        } else {
            ".applied.repeat"
        }),
        script(".unapplied"),
    ]
}
use crate::candidate::operational::replay::Transcript;

fn observe_lift(
    asset: &str,
    input: &Analysis,
    parent: &Assessment<'_>,
    ordered: &[super::Probe],
    limited: bool,
    journal: &mut super::records::Journal,
) -> Vec<Rc<Transcript>> {
    if asset == "B.spread" {
        let r = parent.raw.operational.as_ref().unwrap();
        assert_eq!(parent.raw.status, Status::Unknown);
        assert!(r.runs.is_empty() && r.events.edges.is_empty() && r.events.deliveries.is_empty());
        return vec![];
    }
    let scripts = if asset == "transport.dispatched" {
        vec![dispatch(input)]
    } else {
        let paths = charges(asset, ordered);
        if limited {
            let v = &mutation::trace(&parent.raw).unwrap().variant;
            for p in &paths {
                assert!(matches!(
                    PathCase::bind(&v.grants, v, p.clone()),
                    Err(Rejection::Authority)
                ));
            }
            let (proof, terminals) =
                crate::candidate::operational::replay::private_payments(input, parent, &paths)
                    .unwrap();
            journal.internal(proof, terminals);
            return vec![];
        }
        paths.into()
    };
    let mut runs = Vec::new();
    for spec in scripts {
        let e = exercise(input, parent, spec);
        assert!(e.simultaneous(&e));
        assert!(
            e.terminal
                .facts
                .iter()
                .filter_map(Fact::failure)
                .eq(["E_INVARIANT_VIOLATED", "E_OBLIGATION_LEAK"])
        );
        if let Some(first) = runs.first() {
            assert_ne!(first, &e.record);
        }
        runs.push(e.record.clone());
        journal.replay(e);
    }
    runs
}

fn comparison_paths(
    base: &Snapshot,
    asset: &str,
    request: &Case,
    grants: &Grants,
) -> Vec<Vec<Rc<Transcript>>> {
    let limited = request.id == "limited.lift";
    let snapshot = cases::fixture(base, asset).unwrap();
    let preimage = super::Preimage::capture(base, request.id).unwrap();
    let mut phases = vec![];
    let result = super::run_observed(snapshot.clone(), grants, &preimage, request, |input, p| {
        let p = p.expect("valid comparison phase");
        let v = &mutation::trace(&p.raw).unwrap().variant;
        let ordered = if phases.len() == 2 {
            request.lifts.clone()
        } else {
            vec![]
        };
        assert_eq!(
            v.intent,
            Intent::request(
                request.id,
                request.origin.clone(),
                Selection::All,
                ordered.clone()
            )
        );
        assert_eq!(v.grants, *grants);
        assert_eq!(v.request, ClaimRequest::All);
        assert_eq!(v.revision, snapshot.revision);
        assert_eq!(v.requested, ProofOptions::default());
        let access = super::Access::intersect(grants, &request.selection);
        let lifted =
            super::overrides::resolve(&access, input.result.as_ref().unwrap(), &ordered).unwrap();
        assert_eq!(lifted, v.lifted);
        assert_eq!(p.raw.lifted, v.lifted);
        phases.push(observe_lift(
            asset,
            input,
            &p,
            &ordered,
            limited,
            &mut super::records::Journal::default(),
        ));
    })
    .unwrap_or_else(|e| panic!("comparison paths {} {e:?}", request.id));
    assert_eq!(result.outcome.replay, Replay::NotRequested);
    assert!(result.inspection.details.replay.is_empty());
    assert_eq!(phases.len(), 4);
    assert_eq!(phases[0], phases[1]);
    assert_eq!(phases[0], phases[3]);
    if request.lifts.is_empty() {
        assert_eq!(phases[0], phases[2]);
    }
    phases
}

fn lift_paths(base: &Snapshot) {
    let mut seen = std::collections::BTreeSet::new();
    let full = Grants::uniform(Scope::Full);
    for pair in cases::LIFT_PAIRS.iter().filter(|p| {
        p.asset.starts_with("pay.") || matches!(p.asset, "B.spread" | "transport.dispatched")
    }) {
        let [a, b] = [Comparison::WhatIf, Comparison::Sensitivity].map(|origin| {
            let request = super::lifts::variant(pair, origin);
            assert!(seen.insert(request.id));
            comparison_paths(base, pair.asset, &request, &full)
        });
        for (one, two) in a.iter().zip(&b) {
            assert_eq!(one.len(), two.len());
            for (x, y) in one.iter().zip(two) {
                assert_ne!(x.fingerprint, y.fingerprint);
                assert_eq!(x.family, y.family);
                assert_eq!(x.target, y.target);
                assert_eq!(x.root, y.root);
                assert_eq!(x.seed, y.seed);
                assert_eq!(x.initial, y.initial);
                assert_eq!(x.checks, y.checks);
                assert_eq!(x.steps, y.steps);
                assert_eq!(x.variant.lifted, y.variant.lifted);
                assert_eq!(x.variant.revision, y.variant.revision);
            }
        }
    }
    assert_eq!(seen.len(), 90);
    let mut limited = Case {
        id: "limited.lift",
        mutation: None,
        paths: vec![],
        changes: vec![],
        request: ClaimRequest::All,
        selection: Selection::All,
        origin: Comparison::WhatIf,
        lifts: vec![super::Probe::new("App::Pay", "debit_once")],
        options: ProofOptions::default(),
        budget: usize::MAX,
    };
    let scope = Scope::Local("App::Pay".into());
    comparison_paths(
        base,
        "pay.inline",
        &limited,
        &Grants::uniform(scope.clone()),
    );
    let source = cases::fixture(base, "pay.inline").unwrap();
    let work = counts();
    limited.paths.push(Registered::Masked);
    assert_eq!(super::run_case(source, scope, &limited), Err(UNRESOLVED));
    assert_eq!(counts(), work);
    refreshed_payments(base);
}

fn refreshed_payments(base: &Snapshot) {
    for (id, left, right) in [
        ("refresh.active.0", "pay.inline", "pay.inline.inactive"),
        ("refresh.keys.0", "pay.key", "pay.reverse"),
        ("refresh.notation.0", "pay.inline", "pay.spread"),
        ("refresh.pinned.0", "pay.inline", "pay.pin"),
        ("refresh.pinned.1", "pay.pin", "pay.inline"),
        ("refresh.veto.0", "pay.inline", "pay.inline.flow"),
    ] {
        let first = super::refresh::input(base, left);
        let last = super::refresh::input(base, right);
        let edit = super::Change::Put(super::Source {
            path: ".faro/app/pay.faro".into(),
            text: last.revision.files["app/pay.faro"].text.clone(),
        });
        let applied = first.with_changes(&[edit]).unwrap();
        assert_eq!(applied.revision, last.revision);
        let original = analyze(first.clone());
        let next = analyze(first.clone()).refresh(Ok(applied)).unwrap();
        let grants = Grants::uniform(Scope::Full);
        let _delta = next.projected(&grants, &Selection::Changes).unwrap();
        for (asset, analysis, source) in [(left, &original, &first), (right, &next, &last)] {
            if asset == "pay.pin" {
                assert!(matches!(
                    analysis.result,
                    Err(crate::candidate::CheckFailure::Language(_))
                ));
                continue;
            }
            let intent = Intent::request(id, Comparison::Refresh, Selection::Changes, vec![]);
            let parent = analysis
                .assess_with(
                    &Scope::Full,
                    &ClaimRequest::All,
                    ProofOptions::default(),
                    Capability::Effects,
                    Inputs {
                        operational_grants: Some(grants.clone()),
                        intent: intent.clone(),
                        ..Inputs::default()
                    },
                )
                .unwrap();
            let v = &mutation::trace(&parent.raw).unwrap().variant;
            assert_eq!(v.intent, intent);
            assert_eq!(v.revision, source.revision);
            assert_eq!(v.grants, grants);
            let pair = charges(asset, &[]);
            assert!(matches!(
                PathCase::bind(&grants, v, pair[0].clone()),
                Err(Rejection::Authority)
            ));
            crate::candidate::operational::replay::private_payments(analysis, &parent, &pair)
                .unwrap();
        }
    }
}

pub(super) fn histories(
    input: &Analysis,
    parent: &Assessment<'_>,
    asset: &str,
    case: &Case,
    ordered: &[super::Probe],
    journal: &mut super::records::Journal,
) {
    if case.origin == Comparison::Refresh {
        if asset.starts_with("pay.") {
            let pair = charges(asset, &[]);
            let (proof, terminals) =
                crate::candidate::operational::replay::private_payments(input, parent, &pair)
                    .unwrap();
            journal.internal(proof, terminals);
        }
    } else if matches!(case.origin, Comparison::WhatIf | Comparison::Sensitivity)
        && (asset.starts_with("pay.") || matches!(asset, "B.spread" | "transport.dispatched"))
    {
        observe_lift(
            asset,
            input,
            parent,
            ordered,
            case.id == "limited.lift",
            journal,
        );
    }
}
