//! Waits are observations of a visited node. A partial acquisition also
//! creates an edge. Unchanged waits must be observed without advancing.
use super::{
    records::{Fields, array, name, object, origin, site},
    transactions::{Graph, exit, label, names},
};
use crate::{
    candidate::{
        destination::{Context, Data},
        evidence::Assessment,
        graph::Index,
        identity::File,
        operational::events::{Cause, Edge, Wait},
    },
    check::{
        e0_resolve::flows_cfg::collect_flat_flow,
        e3::{
            explore::{
                ActorPc, BlockedBy, ExitKind, State,
                policies::{Action, StepPolicy},
            },
            model::operational::Channel,
        },
    },
    query::json_str as q,
};
use faro_syntax::syntax::ast::TopEntryKind;
use std::fmt::Write as _;

pub(super) fn project(id: &str, p: &Assessment<'_>, fields: &mut Fields, raw: &mut String) {
    let report = p.operational.as_ref().unwrap();
    let mixed = id.contains("_flow") || matches!(id, "implicit" | "partial");
    let family = report.runs.keys().find(|k| (k.0 != k.1) == mixed).unwrap();
    let graph = Graph::new(p, family);
    match id {
        "implicit" | "partial" => partial(&graph, id, fields),
        "self" => self_wait(&graph, fields),
        "nested" => nested(&graph, fields),
        "depth" => depths(&graph, fields),
        "global" | "db_t_id" => key(&graph, fields),
        key if key.starts_with("mutual_") => mutual(p, fields, raw),
        key if key.starts_with("release_") => release(&graph, key, fields),
        key if key.ends_with("_flow") => lexical(&graph, fields),
        _ => grants(&graph, id, fields),
    }
    writeln!(raw, "projected {id} {}", object(fields)).unwrap();
}
fn root(g: &Graph<'_>, width: usize) -> usize {
    let audit = &g.r.runs[g.family].audit;
    *audit
        .roots
        .iter()
        .find(|i| audit.nodes[i].actors.len() == width)
        .unwrap()
}
fn state<'a>(g: &Graph<'a>, n: usize) -> &'a State {
    &g.r.events.states[&(g.family.clone(), n)]
}
fn waits<'a>(g: &Graph<'a>, n: usize) -> &'a [Wait] {
    &g.r.events.waits[&(g.family.clone(), n)]
}
fn next<'a>(g: &Graph<'a>, n: usize, actor: usize) -> &'a Edge {
    let mut matches = g.edges().filter(|e| {
        e.parent == n
            && e.actor == actor
            && matches!(
                e.cause,
                Cause::Call(Channel::Ok) | Cause::Conflict | Cause::Acquire(_)
            )
    });
    let edge = matches.next().unwrap();
    assert!(matches.next().is_none());
    assert_eq!(edge.after, *state(g, edge.destination.unwrap()));
    edge
}
fn dest(e: &Edge) -> usize {
    e.destination.unwrap()
}
fn depth(s: &State, i: usize) -> u16 {
    s.locks[i].map_or(0, |(_, p, r)| u16::from(p) + u16::from(r))
}
fn parts(s: &State, i: usize) -> String {
    let (_, p, r) = s.locks[i].unwrap();
    array([p.to_string(), r.to_string()])
}
fn resource(g: &Graph<'_>, r: BlockedBy) -> String {
    match r {
        BlockedBy::ExplicitLock(i) => q(&g.model.locks[i].name),
        BlockedBy::RowLock(i) => q(&name(g.p.reverse[&g.model.schemas[i].fqn])),
    }
}
fn owner(s: &State, r: BlockedBy) -> Option<usize> {
    match r {
        BlockedBy::ExplicitLock(i) => s.locks[i].map(|(slot, ..)| usize::from(slot)),
        BlockedBy::RowLock(i) => s.implicit_row_locks[i].map(usize::from),
    }
}
fn lock(action: Action) -> Option<BlockedBy> {
    match action {
        Action::Scope(_, i) | Action::Port(i) => Some(BlockedBy::ExplicitLock(i)),
        Action::Schema(i) => Some(BlockedBy::RowLock(i)),
        Action::Transaction(..) => None,
    }
}
fn vacant(s: &State) -> bool {
    s.locks.iter().all(Option::is_none) && s.implicit_row_locks.iter().all(Option::is_none)
}
fn held(g: &Graph<'_>, s: &State, actor: usize) -> String {
    array(s.locks.iter().enumerate().filter_map(|(i, l)| {
        let (slot, ..) = l.as_ref()?;
        (usize::from(*slot) == actor).then(|| q(&g.model.locks[i].name))
    }))
}
fn key(g: &Graph<'_>, f: &mut Fields) {
    let edge = g.path(1, &[0])[0];
    let policy = g.step(edge);
    let id = &policy.origins[0].owner;
    let per = &g.p.input.effective.get(id).values["per"];
    let result = match per {
        Data::Word(s) => s.clone(),
        Data::Resources(ids) => name(&ids[0]),
        Data::Projection(v) => name(v.fields.last().unwrap_or(&v.root)),
        _ => panic!("{per:?}"),
    };
    f.insert("per", q(&result));
    let physical = !g.model.flows[policy.flow].steps[g.pc(edge)]
        .arg_bindings
        .is_empty();
    f.insert("physical_binding", physical.to_string());
}
fn grants(g: &Graph<'_>, id: &str, f: &mut Fields) {
    let edge = g.path(1, &[0])[0];
    let ready = edge.ready.as_ref().unwrap();
    let policy = g.step(edge);
    let ordered = policy
        .actions
        .iter()
        .copied()
        .filter_map(lock)
        .collect::<Vec<_>>();
    for &r in &ordered {
        assert_eq!(owner(g.before(edge), r), None);
        assert_eq!(owner(ready, r), Some(edge.actor));
    }
    assert_eq!(edge.charges[0], ordered.len());
    f.insert("grants", array(ordered.iter().map(|&r| resource(g, r))));
    let released = g.edges().all(|e| vacant(&e.after));
    if id == "increasing" {
        assert!(released);
        let scopes = &g.model.flows[policy.flow].steps[g.pc(edge)].enclosing_lock_blocks;
        f.insert(
            "release",
            array(scopes.iter().rev().map(|&(_, i)| q(&g.model.locks[i].name))),
        );
    } else {
        f.insert("released", released.to_string());
    }
    if id == "db_txn" {
        let port = &g.model.ports[policy.port];
        let store = &g.model.datastores[port.writes_datastores[0]];
        let input = g.p.input;
        let files = File::all(&input.graph.catalog);
        let ctx = Context::new(
            Index::new(&input.graph.source, &files),
            &input.lowered.expansion,
        );
        let mark = crate::candidate::activation::field_mark(
            &ctx,
            &input.effective,
            &policy.call.owner,
            "atomic",
        )
        .unwrap();
        let Data::Atomic(_, Some(ds)) = &input.effective.get(&policy.call.owner).values["atomic"]
        else {
            panic!()
        };
        assert_eq!(store.fqn, ds.kernel_key());
        f.insert("datastore", q(&store.name));
        f.insert("origin", site(&mark.location));
        f.insert(
            "edges",
            array(g.edges().map(|e| {
                let Cause::Call(c) = &e.cause else { panic!() };
                assert!(
                    e.ready
                        .as_ref()
                        .is_some_and(|s| s.implicit_row_locks.iter().any(Option::is_some))
                );
                array([label(c), g.committed(&e.after, 0)])
            })),
        );
    }
}
fn release(g: &Graph<'_>, id: &str, f: &mut Fields) {
    let start = next(g, root(g, 1), 0);
    let stop = g
        .edges()
        .find(|e| {
            e.parent == dest(start)
                && match e.cause {
                    Cause::Fault => id == "release_crash",
                    Cause::Call(Channel::Environment(_)) => id != "release_crash",
                    _ => false,
                }
        })
        .unwrap();
    let cause = match &stop.cause {
        Cause::Fault => q("crash"),
        Cause::Call(c) => label(c),
        _ => unreachable!(),
    };
    let kind = match &stop.after.actors[0].pc {
        ActorPc::Done(ExitKind::Crashed) => "crash",
        ActorPc::Done(ExitKind::Ok) => "return",
        ActorPc::Done(ExitKind::EnvErr(_)) => "rethrow",
        ActorPc::Step(_) => "goto",
        ActorPc::Done(_) => panic!(),
    };
    f.insert("cause", cause);
    f.insert("exit", q(kind));
    f.insert(
        "lock_depth",
        array([g.before(start), &start.after, &stop.after].map(|s| depth(s, 0).to_string())),
    );
}
fn scope_site(g: &Graph<'_>, e: &Edge, block: usize) -> String {
    let input = g.p.input;
    let files = File::all(&input.graph.catalog);
    let ctx = Context::new(
        Index::new(&input.graph.source, &files),
        &input.lowered.expansion,
    );
    let decl = &ctx.declarations.entries[g.flow(e)];
    let TopEntryKind::Flow(flow) = &decl.body.kind else {
        panic!()
    };
    let flat = collect_flat_flow(flow);
    let span = flat.blocks[block].block.span;
    let tokens = &decl.file.doc.source.tokens;
    let head = tokens
        .iter()
        .position(|t| t.span.start >= span.start && t.text == "lock")
        .unwrap();
    let end = tokens[head..].iter().find(|t| t.text == ")").unwrap();
    assert!(end.span.end <= span.end);
    site(&decl.file.mark(tokens[head].span.merge(end.span)).location)
}
fn nested(g: &Graph<'_>, f: &mut Fields) {
    let mut depths = vec![];
    let mut sites = vec![];
    for e in g.path(1, &[0, 0, 0, 0]) {
        let before = depth(g.before(e), 0);
        let ready = depth(e.ready.as_ref().unwrap(), 0);
        let after = depth(&e.after, 0);
        if ready > before {
            let Action::Scope(b, _) = *g.step(e).actions.last().unwrap() else {
                panic!()
            };
            sites.push(scope_site(g, e, b));
            depths.push(ready.to_string());
        }
        if after < ready {
            depths.push(after.to_string());
        }
    }
    f.insert("sites", array(sites));
    f.insert("depths", array(depths));
}
fn depths(g: &Graph<'_>, f: &mut Fields) {
    let [outer, inner, finish, peer] = g.path(2, &[0, 0, 0, 1])[..] else {
        panic!()
    };
    let mut rows = vec![];
    for e in [outer, inner, finish, peer] {
        let ready = e.ready.as_ref().unwrap();
        let prior = g.before(e);
        let after = depth(&e.after, 0);
        let peak = depth(ready, 0);
        let temporary = peak > depth(prior, 0) && after < peak;
        rows.push(array([
            e.actor.to_string(),
            g.step_name(e),
            if temporary { peak } else { after }.to_string(),
        ]));
        if temporary {
            rows.push(array([
                e.actor.to_string(),
                q("release"),
                after.to_string(),
            ]));
        }
        if e.actor != peer.actor && after > 0 {
            let w = &waits(g, dest(e))[0];
            assert_eq!(w.owner, e.actor);
            assert!(
                !g.edges()
                    .any(|other| other.parent == dest(e) && other.actor == w.actor)
            );
            rows.push(array([w.actor.to_string(), q("wait"), after.to_string()]));
            f.insert("resource", resource(g, w.resource));
        }
    }
    f.insert("depths", array(rows));
}

fn waiting<'a>(g: &Graph<'a>, n: usize, w: &Wait) -> &'a StepPolicy {
    let s = state(g, n);
    assert_eq!(owner(s, w.resource), Some(w.owner));
    let actor = &s.actors[w.actor];
    assert!(matches!(actor.pc,ActorPc::Step(pc) if usize::from(pc)==w.pc));
    let policy = &g.table.actors[usize::from(actor.flow_idx)].steps[w.pc];
    assert_eq!(lock(policy.actions[w.ordinal]), Some(w.resource));
    policy
}
fn owner_site(g: &Graph<'_>, acquired: &Edge, w: &Wait) -> String {
    assert_eq!(w.owner, acquired.actor);
    assert_eq!(owner(&acquired.after, w.resource), Some(w.owner));
    let policy = g.step(acquired);
    let at = policy
        .actions
        .iter()
        .position(|&a| lock(a) == Some(w.resource))
        .unwrap();
    origin(g.p.input, &policy.origins[at].site)
}
fn witnesses(g: &Graph<'_>) -> Option<String> {
    g.r.runs[g.family]
        .traces
        .iter()
        .find(|t| t.code.ends_with("DEADLOCK"))
        .map(|t| q(t.code))
}
fn self_wait(g: &Graph<'_>, fields: &mut Fields) {
    let start = next(g, root(g, 1), 0);
    let node = dest(start);
    let rows = waits(g, node).iter().map(|wait| {
        let p = waiting(g, node, wait);
        let BlockedBy::ExplicitLock(index) = wait.resource else {
            panic!()
        };
        assert_eq!(wait.actor, wait.owner);
        assert!(!g.model.locks[index].reentrant);
        array([
            wait.actor.to_string(),
            wait.owner.to_string(),
            resource(g, wait.resource),
            q(p.step.name()),
            parts(&start.after, index),
            origin(g.p.input, &p.origins[wait.ordinal].site),
            owner_site(g, start, wait),
        ])
    });
    fields.insert("waits", array(rows));
    fields.insert(
        "escapes",
        array(
            g.edges()
                .filter(|e| e.parent == node)
                .map(|e| q(&format!("{:?}", e.cause))),
        ),
    );
    fields.insert("witness", witnesses(g).unwrap());
}
fn alternatives(g: &Graph<'_>, n: usize, blocked: &[Wait]) -> Vec<String> {
    g.edges()
        .filter(|e| e.parent == n)
        .map(|e| {
            let actor = e.actor.to_string();
            match e.cause {
                Cause::Fault => array([actor, q("crash")]),
                Cause::Call(Channel::Ok) => {
                    assert!(
                        blocked
                            .iter()
                            .any(|w| w.owner == e.actor && owner(&e.after, w.resource).is_none())
                    );
                    array([actor, g.step_name(e), q("release")])
                }
                _ => panic!("unexpected alternative {:?}", e.cause),
            }
        })
        .collect()
}
fn step_site(g: &Graph<'_>, policy: &StepPolicy, pc: usize) -> String {
    let input = g.p.input;
    let files = File::all(&input.graph.catalog);
    let ctx = Context::new(
        Index::new(&input.graph.source, &files),
        &input.lowered.expansion,
    );
    let decl = &ctx.declarations.entries[&g.table.actors[policy.flow].flow];
    let TopEntryKind::Flow(flow) = &decl.body.kind else {
        panic!()
    };
    let flat = collect_flat_flow(flow);
    let mut span = flat.steps[pc].step.span;
    assert!((span.start..=span.end).contains(&policy.call.site.2));
    span.end = policy.call.site.2;
    site(&decl.file.mark(span).location)
}
fn mutual(p: &Assessment<'_>, fields: &mut Fields, raw: &mut String) {
    let report = p.operational.as_ref().unwrap();
    let mut graphs = vec![];
    let mut cycles = vec![];
    let mut escape = None;
    let mut witness = None;
    for family in report
        .runs
        .keys()
        .filter(|k| k.0 != k.1 || report.directions.entries[&k.0].selected.len() == 1)
    {
        let g = Graph::new(p, family);
        let first = next(&g, root(&g, 2), 0);
        let second = next(&g, dest(first), 1);
        let node = dest(second);
        let mut blocked = waits(&g, node).to_vec();
        writeln!(
            raw,
            "scheduled {} {:?}",
            names([&family.0, &family.1]),
            blocked
        )
        .unwrap();
        blocked.sort_by_key(|w| g.table.actors[waiting(&g, node, w).flow].flow.clone());
        let alternatives = alternatives(&g, node, &blocked);
        let closed = alternatives.is_empty()
            && blocked.len() == second.after.actors.len()
            && blocked
                .iter()
                .all(|w| blocked.iter().any(|peer| peer.actor == w.owner));
        let code = witnesses(&g);
        assert_eq!(closed, code.is_some());
        if let Some(code) = code {
            witness = Some(code);
        }
        let mut rows = vec![];
        for w in &blocked {
            let policy = waiting(&g, node, w);
            let held = [first, second][w.owner];
            let attempts = second.after.actors[w.actor].attempt.to_string();
            let step = q(policy.step.name());
            let schema = resource(&g, w.resource);
            let request = origin(p.input, &policy.origins[w.ordinal].site);
            let implicit = usize::from(owner(&second.after, w.resource) == Some(w.owner));
            assert!(matches!(w.resource, BlockedBy::RowLock(_)));
            let (ports, scopes) = second
                .after
                .locks
                .iter()
                .flatten()
                .filter(|&&(s, ..)| usize::from(s) == w.owner)
                .fold((0usize, 0usize), |(a, b), &(_, port, scope)| {
                    (a + usize::from(port), b + usize::from(scope))
                });
            let already = policy.actions[..w.ordinal]
                .iter()
                .filter_map(|&a| lock(a))
                .count();
            rows.push(array([
                w.actor.to_string(),
                w.owner.to_string(),
                schema.clone(),
                request,
                owner_site(&g, held, w),
                array([implicit.to_string(), ports.to_string(), scopes.to_string()]),
                step.clone(),
                already.to_string(),
                attempts.clone(),
            ]));
            if closed && graphs.is_empty() {
                cycles.push(array([
                    q(g.table.actors[policy.flow].flow.name()),
                    q(g.flow(held).name()),
                    schema,
                    step,
                    attempts,
                    step_site(&g, policy, w.pc),
                ]));
            }
        }
        for e in g.edges().filter(|e| e.parent == node) {
            escape = Some(q(if e.cause == Cause::Fault {
                "crash"
            } else {
                "owner_release"
            }));
        }
        graphs.push(array([
            names([&family.0, &family.1]),
            array(rows),
            array(alternatives),
            closed.to_string(),
        ]));
    }
    fields.insert("graphs", array(graphs));
    fields.insert("cycles", array(cycles));
    fields.insert("escape", escape.unwrap_or_else(|| "null".into()));
    fields.insert("witness", witness.unwrap_or_else(|| "null".into()));
}

// A failed reprobe spends an acquisition check. It cannot grant an extra
// lock, charge a channel or advance this actor's call attempt.
fn reprobe(g: &Graph<'_>, n: usize, w: &Wait, include_charge: bool) -> Vec<String> {
    assert!(waits(g, n).contains(w));
    let charges = g.r.events.charges[&(g.family.clone(), n, w.actor)];
    let progress = g
        .edges()
        .filter(|e| e.parent == n && e.actor == w.actor && e.cause != Cause::Fault)
        .collect::<Vec<_>>();
    let grants = progress.iter().map(|e| e.charges[0]).sum::<usize>();
    let retries = progress
        .iter()
        .filter(|e| e.after.actors[w.actor].attempt != state(g, n).actors[w.actor].attempt)
        .count();
    let mut result = vec![
        (!progress.is_empty()).to_string(),
        grants.to_string(),
        charges[2].to_string(),
        retries.to_string(),
    ];
    if include_charge {
        result.push(charges[0].to_string());
    }
    result
}
fn lexical(g: &Graph<'_>, fields: &mut Fields) {
    let actor = g
        .table
        .actors
        .iter()
        .position(|p| {
            p.steps
                .iter()
                .any(|s| s.isolation == crate::check::e3::model::IsolationLevel::Serializable)
        })
        .unwrap();
    let other = 1 - actor;
    let start = next(g, root(g, 2), other);
    let wait = &waits(g, dest(start))[0];
    assert_eq!((wait.actor, wait.owner), (actor, other));
    let partial = g
        .edges()
        .find(|e| e.parent == dest(start) && matches!(&e.cause,Cause::Acquire(a) if a==wait));
    let node = partial.map_or_else(|| dest(start), dest);
    let blocked = state(g, node);
    let peek = next(g, node, other);
    let write = next(g, dest(peek), other);
    let release = next(g, dest(write), other);
    let resume = next(g, dest(release), actor);

    let BlockedBy::ExplicitLock(index) = wait.resource else {
        panic!()
    };
    lexical_block(g, fields, node, wait, [start, peek, write, release], index);
    let mut path = vec![start, peek, write, release, resume];
    if let Cause::Acquire(again) = &resume.cause {
        assert!(waits(g, dest(resume)).contains(again));
        assert!(
            !g.edges()
                .any(|e| e.parent == dest(resume) && e.actor == actor && e.cause != Cause::Fault)
        );
        fields.insert("exit", "null".into());
    } else {
        let end = next(g, dest(resume), actor);
        path.push(end);
        fields.insert("exit", exit(end));
    }
    let row = |slot: usize, label: String, s: &State| {
        array([
            slot.to_string(),
            label,
            g.committed(s, 0),
            depth(s, index).to_string(),
            g.snapshot(s, actor, 0),
        ])
    };
    let mut prefix = path
        .iter()
        .map(|e| {
            row(
                e.actor,
                if matches!(e.cause, Cause::Acquire(_)) {
                    q("wait")
                } else {
                    g.step_name(e)
                },
                &e.after,
            )
        })
        .collect::<Vec<_>>();
    prefix.insert(1, row(actor, q("wait"), blocked));
    fields.insert("prefix", array(prefix));
    fields.insert(
        "snapshot_states",
        array(
            [
                &start.after,
                blocked,
                &write.after,
                &release.after,
                &resume.after,
            ]
            .map(|s| array([g.snapshot(s, actor, 0), g.committed(s, 0)])),
        ),
    );
    resumption(g, fields, blocked, wait, release, resume);
}
fn resumption(
    g: &Graph<'_>,
    f: &mut Fields,
    blocked: &State,
    w: &Wait,
    release: &Edge,
    resume: &Edge,
) {
    let actor = w.actor;
    let policy = g.step(resume);
    let cursor = w.ordinal;
    let ready = resume.ready.as_ref().unwrap_or(&resume.after);
    let previous = &blocked.actors[actor];
    let restarted = previous
        .active_tx
        .as_ref()
        .is_some_and(|tx| Some(tx) != ready.actors[actor].active_tx.as_ref());
    assert_eq!(g.pc(resume), w.pc);
    assert_eq!(owner(ready, w.resource), Some(actor));
    f.insert(
        "resume",
        object(&Fields::from([
            ("after", g.step_name(release)),
            ("slot", resume.actor.to_string()),
            ("pc", g.step_name(resume)),
            ("committed", g.committed(g.before(resume), 0)),
            (
                "observed",
                resume
                    .ready
                    .as_ref()
                    .map_or_else(|| "null".to_owned(), |_| g.view(resume, 0)),
            ),
            ("restart", restarted.to_string()),
            ("attempt", ready.actors[actor].attempt.to_string()),
            (
                "grants",
                (resume.charges[0] - usize::from(matches!(resume.cause, Cause::Acquire(_))))
                    .to_string(),
            ),
            ("previous", cursor.to_string()),
            (
                "next",
                ready.actors[actor]
                    .cursor
                    .unwrap_or(policy.actions.len())
                    .to_string(),
            ),
        ])),
    );
}

fn partial(g: &Graph<'_>, id: &str, fields: &mut Fields) {
    let start = next(g, root(g, 2), 1);
    let acquire = next(g, dest(start), 0);
    let Cause::Acquire(w) = &acquire.cause else {
        panic!()
    };
    let n = dest(acquire);
    let policy = waiting(g, n, w);
    let blocked = &acquire.after;
    let release = next(g, n, w.owner);
    let resume = next(g, dest(release), w.actor);
    assert_eq!(blocked.actors[w.actor], release.after.actors[w.actor]);
    let cursor = blocked.actors[w.actor].cursor.unwrap();
    let attempt = blocked.actors[w.actor].attempt;
    let ready = resume.ready.as_ref().unwrap();
    assert_eq!(owner(ready, w.resource), Some(w.actor));
    let resource = resource(g, w.resource);
    let grant = owner_site(g, start, w);
    if id == "implicit" {
        implicit(g, fields, w, [start, acquire, release, resume]);
        return;
    }
    let BlockedBy::ExplicitLock(index) = w.resource else {
        panic!()
    };
    let Action::Port(first) = policy.actions[0] else {
        panic!()
    };
    let port = &g.model.ports[policy.port];
    let input = g.p.input;
    let key = &policy.call.owner;
    let acquire_field = input
        .lowered
        .brackets
        .get(key)
        .map(|&i| &input.lowered.sites[i].1)
        .into_iter()
        .chain(input.lowered.ports.get(key).map(|p| &p.fields))
        .find_map(|s| s.field("acquires"))
        .unwrap();
    assert_eq!(port.acquires_locks[w.ordinal], index);
    let at = origin(input, &policy.origins[w.ordinal].site);
    assert_eq!(at, site(&acquire_field.operands[w.ordinal].location));
    assert_ne!(policy.call.site, policy.origins[w.ordinal].site);
    let cursor_of = |s: &State| s.actors[w.actor].cursor.unwrap().to_string();
    fields.insert(
        "blocked",
        array([
            w.actor.to_string(),
            w.owner.to_string(),
            resource.clone(),
            at,
            grant,
            parts(blocked, index),
            held(g, blocked, w.actor),
            cursor.to_string(),
            attempt.to_string(),
        ]),
    );
    fields.insert("reprobe", array(reprobe(g, n, w, false)));
    fields.insert(
        "depth",
        array([blocked, ready].map(|s| depth(s, first).to_string())),
    );
    fields.insert("cursor", array([blocked, &release.after].map(cursor_of)));
    fields.insert(
        "attempts",
        array([blocked, ready].map(|s| s.actors[w.actor].attempt.to_string())),
    );
    let row = |e: &Edge, step: String| array([q(g.flow(e).name()), step]);
    fields.insert(
        "prefix",
        array([
            row(start, g.step_name(start)),
            row(acquire, q(&g.model.locks[first].name)),
            row(acquire, q("wait")),
            row(release, g.step_name(release)),
            row(resume, resource.clone()),
            row(resume, g.step_name(resume)),
        ]),
    );
    assert!(vacant(&resume.after));
    assert_eq!(resume.charges[0], 1);
    fields.insert(
        "resume",
        array([
            resource,
            cursor.to_string(),
            policy.actions.len().to_string(),
            resume.charges[0].to_string(),
            array(
                port.releases_locks
                    .iter()
                    .map(|&i| q(&g.model.locks[i].name)),
            ),
        ]),
    );
}

fn implicit(
    g: &Graph<'_>,
    fields: &mut Fields,
    w: &Wait,
    [start, acquire, release, resume]: [&Edge; 4],
) {
    let n = dest(acquire);
    let policy = waiting(g, n, w);
    let blocked = &acquire.after;
    let cursor = blocked.actors[w.actor].cursor.unwrap();
    let attempt = blocked.actors[w.actor].attempt;
    let resource = resource(g, w.resource);
    let request = origin(g.p.input, &policy.origins[w.ordinal].site);
    let grant = owner_site(g, start, w);
    let snapshot = g.snapshot(blocked, w.actor, 0);
    let occupied = usize::from(owner(blocked, w.resource) == Some(w.owner));
    fields.insert(
        "wait",
        array([
            w.actor.to_string(),
            w.owner.to_string(),
            resource.clone(),
            cursor.to_string(),
            attempt.to_string(),
        ]),
    );
    fields.insert(
        "blocked",
        array([
            w.actor.to_string(),
            w.owner.to_string(),
            resource,
            request,
            grant,
            occupied.to_string(),
            snapshot.clone(),
            cursor.to_string(),
            attempt.to_string(),
        ]),
    );
    fields.insert("alternatives", array(alternatives(g, n, waits(g, n))));
    let row = |e: &Edge, what: String, prior: String, after: String| {
        array([q(g.flow(e).name()), what, prior, after])
    };
    fields.insert(
        "prefix",
        array([
            row(
                start,
                g.step_name(start),
                g.committed(g.before(start), 0),
                g.staged(start.staged.as_ref().unwrap(), 0),
            ),
            row(acquire, q("wait"), g.committed(blocked, 0), snapshot),
            row(
                release,
                g.step_name(release),
                g.view(release, 0),
                g.committed(&release.after, 0),
            ),
            row(
                resume,
                g.step_name(resume),
                g.committed(g.before(resume), 0),
                exit(resume),
            ),
        ]),
    );
}

fn lexical_block(
    g: &Graph<'_>,
    fields: &mut Fields,
    node: usize,
    wait: &Wait,
    [start, peek, write, release]: [&Edge; 4],
    index: usize,
) {
    let actor = wait.actor;
    let other = wait.owner;
    let blocked = state(g, node);
    let policy = waiting(g, node, wait);
    let cursor = blocked.actors[actor].cursor.unwrap_or_default();
    assert_eq!(cursor, wait.ordinal);
    let attempt = blocked.actors[actor].attempt;
    let resource = resource(g, wait.resource);
    let reprobe = reprobe(g, node, wait, true);
    fields.insert("unchanged_reprobe", reprobe[0].clone());
    fields.insert(
        "wait",
        array([
            actor.to_string(),
            other.to_string(),
            resource.clone(),
            depth(blocked, index).to_string(),
            q(policy.step.name()),
            attempt.to_string(),
        ]),
    );
    let mut alternatives = vec![];
    for e in [peek, write, release] {
        let at = e.parent;
        assert!(waits(g, at).contains(wait));
        assert_eq!(state(g, at).actors[actor], blocked.actors[actor]);
        if owner(&e.after, wait.resource).is_none() {
            alternatives.push(q("release"));
        }
    }
    if g.edges().any(|e| {
        e.parent == node
            && e.actor == other
            && e.cause == Cause::Fault
            && owner(&e.after, wait.resource).is_none()
    }) {
        alternatives.push(q("crash"));
    }
    fields.insert(
        "blocked",
        object(&Fields::from([
            (
                "requester",
                array([
                    actor.to_string(),
                    q(policy.step.name()),
                    origin(
                        g.p.input,
                        if matches!(policy.actions[wait.ordinal], Action::Port(_)) {
                            &policy.call.site
                        } else {
                            &policy.origins[wait.ordinal].site
                        },
                    ),
                ]),
            ),
            (
                "owner",
                array([
                    other.to_string(),
                    g.step_name(start),
                    owner_site(g, start, wait),
                ]),
            ),
            ("resource", resource),
            ("snapshot", g.snapshot(blocked, actor, 0)),
            ("depths", parts(blocked, index)),
            ("held", held(g, blocked, actor)),
            ("cursor", cursor.to_string()),
            ("alternatives", array(alternatives)),
            ("reprobe", array(reprobe)),
        ])),
    );
}
