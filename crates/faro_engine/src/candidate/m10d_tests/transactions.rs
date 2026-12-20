//! Directed transaction evidence. Walk only independently checked edges,
//! including incoming merges, using the root and actor slots of one family.
use super::records::{Fields, array, name, object, origin, site};
use crate::{
    candidate::{
        DeclId,
        activation::{Decision, field_mark},
        destination::{Context, Source},
        evidence::{Assessment, Reason},
        graph::Index,
        identity::File,
        operational::{
            events::{Cause, Edge},
            report::{Family, Report},
            values::Value,
        },
    },
    check::{
        e0_resolve::flows_cfg::collect_flat_flow,
        e3::{
            explore::{
                ActiveTx, ActorPc, ExitKind, State,
                operational::observed_view,
                policies::{Policies, StepPolicy},
            },
            model::{FlowModel, IsolationLevel, operational::Channel},
        },
    },
    json::JsonValue,
    query::json_str as q,
};
use faro_syntax::syntax::{ast::TopEntryKind, ast_flow::CatchAction, authored::Setting};
use std::fmt::Write as _;
mod commit;

pub(super) fn tag(s: &str) -> String {
    q(s.trim_matches('\''))
}
pub(super) fn names<'a>(ids: impl IntoIterator<Item = &'a DeclId>) -> String {
    array(ids.into_iter().map(|d| q(d.name())))
}
pub(super) fn label(c: &Channel) -> String {
    match c {
        Channel::Ok => q("ok"),
        Channel::Logic(t) | Channel::Environment(t) => tag(t),
    }
}
pub(super) fn exit(e: &Edge) -> String {
    match &e.after.actors[e.actor].pc {
        ActorPc::Done(ExitKind::Ok) => q("ok"),
        ActorPc::Done(ExitKind::EnvErr(t) | ExitKind::LogicErr(t)) => tag(t),
        _ => panic!("expected a terminal edge"),
    }
}
fn disposition(e: &Edge) -> String {
    q(match e.cause {
        Cause::Conflict | Cause::Commit(_, false) => "rollback",
        Cause::Commit(_, true) => "apply",
        Cause::Call(Channel::Ok) if e.aborted => "abort",
        Cause::Call(Channel::Ok) => "commit",
        Cause::Call(Channel::Environment(_)) if e.applied == Some(false) => "rollback",
        _ => panic!("unknown disposition"),
    })
}
fn isolation(level: IsolationLevel) -> String {
    q(match level {
        IsolationLevel::ReadCommitted => "read_committed",
        IsolationLevel::RepeatableRead => "repeatable_read",
        IsolationLevel::Snapshot => "snapshot",
        IsolationLevel::Serializable => "serializable",
    })
}
pub(super) struct Graph<'a> {
    pub(super) p: &'a Assessment<'a>,
    pub(super) r: &'a Report,
    pub(super) family: &'a Family,
    pub(super) table: &'a Policies,
    pub(super) model: &'a FlowModel,
}
impl<'a> Graph<'a> {
    pub(super) fn new(p: &'a Assessment<'_>, family: &'a Family) -> Self {
        let r = p.operational.as_ref().unwrap();
        Self {
            p,
            r,
            family,
            table: &r.directions.policies[family],
            model: r.runs[family].admission.as_ref().unwrap(),
        }
    }
    pub(super) fn edges(&self) -> impl Iterator<Item = &'a Edge> + '_ {
        self.r
            .events
            .edges
            .iter()
            .filter(|e| &e.family == self.family)
    }
    pub(super) fn pc(&self, e: &Edge) -> usize {
        let ActorPc::Step(pc) = self.before(e).actors[e.actor].pc else {
            panic!()
        };
        usize::from(pc)
    }
    pub(super) fn before(&self, e: &Edge) -> &'a State {
        &self.r.events.states[&(self.family.clone(), e.parent)]
    }
    pub(super) fn step(&self, e: &Edge) -> &'a StepPolicy {
        &self.table.actors[usize::from(self.before(e).actors[e.actor].flow_idx)].steps[self.pc(e)]
    }
    pub(super) fn flow(&self, e: &Edge) -> &'a DeclId {
        &self.table.actors[self.step(e).flow].flow
    }
    pub(super) fn step_name(&self, e: &Edge) -> String {
        q(self.step(e).step.name())
    }
    fn operation(&self, e: &Edge) -> String {
        q(&format!(
            "{}.{}",
            self.flow(e).name(),
            self.step(e).step.name()
        ))
    }
    fn schema(&self, m: usize) -> &'a DeclId {
        self.p.reverse[&self.model.schemas[self.model.machines[m].schema_idx.unwrap()].fqn]
    }
    pub(super) fn state(&self, index: usize, value: u8) -> String {
        tag(&self.model.machines[index].states[usize::from(value)])
    }
    pub(super) fn committed(&self, s: &State, m: usize) -> String {
        self.state(m, s.machine_states[m][0])
    }
    fn states(&self, s: &State) -> String {
        array((0..s.machine_states.len()).map(|m| self.committed(s, m)))
    }
    pub(super) fn view(&self, e: &Edge, m: usize) -> String {
        let Value::Tag(v) = observed_view(self.model, e.ready.as_ref().unwrap(), e.actor, m) else {
            panic!()
        };
        tag(&v)
    }
    pub(super) fn snapshot(&self, s: &State, actor: usize, m: usize) -> String {
        s.actors[actor]
            .active_tx
            .as_ref()
            .and_then(|tx| tx.read_snapshot.as_ref())
            .and_then(|snap| {
                snap.states
                    .iter()
                    .find(|&&(i, j, _)| usize::from(i) == m && j == 0)
            })
            .map_or_else(|| "null".to_owned(), |&(_, _, n)| self.state(m, n))
    }
    pub(super) fn staged(&self, tx: &ActiveTx, m: usize) -> String {
        self.state(
            m,
            tx.staged_states
                .iter()
                .find(|&&(i, j, _)| usize::from(i) == m && j == 0)
                .unwrap()
                .2,
        )
    }
    fn sets(&self, slots: &[u16], qualified: bool) -> String {
        array(slots.iter().map(|&m| {
            let s = self.schema(usize::from(m));
            if qualified { q(&name(s)) } else { q(s.name()) }
        }))
    }
    fn policy(&self, flow: usize, field: &str) -> &'a Decision {
        let a = &self.table.actors[flow];
        let decisions = &self.p.input.facts.actors[&a.flow].decisions;
        a.steps
            .iter()
            .flat_map(|s| &s.decisions)
            .map(|&i| &decisions[i])
            .find(|d| d.field == field)
            .unwrap()
    }
    pub(super) fn path(&self, width: usize, schedule: &[usize]) -> Vec<&'a Edge> {
        let audit = &self.r.runs[self.family].audit;
        let mut node = *audit
            .roots
            .iter()
            .find(|i| audit.nodes[i].actors.len() == width)
            .unwrap();
        let mut path = vec![];
        for &actor in schedule {
            let mut options = self.edges().filter(|e| {
                e.parent == node
                    && e.actor == actor
                    && matches!(
                        e.cause,
                        Cause::Call(Channel::Ok | Channel::Logic(_)) | Cause::Conflict
                    )
            });
            let edge = options
                .next()
                .unwrap_or_else(|| panic!("missing edge for {schedule:?} at {node}"));
            assert!(options.next().is_none(), "ambiguous prefix at {node}");
            node = edge.destination.unwrap();
            assert_eq!(
                edge.after,
                self.r.events.states[&(self.family.clone(), node)]
            );
            path.push(edge);
        }
        path
    }
    fn worlds(&self, e: &Edge) -> &'a [crate::candidate::operational::values::World] {
        &self.r.states[&(e.family.clone(), e.destination.unwrap())][e.actor]
    }
    fn transfer(&self, e: &Edge) -> (String, String, String) {
        let id = self.flow(e);
        let files = File::all(&self.p.input.graph.catalog);
        let ctx = Context::new(
            Index::new(&self.p.input.graph.source, &files),
            &self.p.input.lowered.expansion,
        );
        let d = &ctx.declarations.entries[id];
        let TopEntryKind::Flow(flow) = &d.body.kind else {
            panic!()
        };
        let flat = collect_flat_flow(flow);
        let info = &flat.steps[self.pc(e)];
        let ActorPc::Done(ExitKind::EnvErr(t)) = &e.after.actors[e.actor].pc else {
            panic!()
        };
        let (block, arm) = info
            .enclosing_blocks
            .iter()
            .rev()
            .find_map(|b| {
                b.catch
                    .as_ref()?
                    .arms
                    .iter()
                    .find(|a| a.tags.contains(t))
                    .map(|a| (*b, a))
            })
            .unwrap();
        assert!(matches!(arm.action, CatchAction::Rethrow));
        let key = self
            .r
            .events
            .edges
            .iter()
            .position(|v| std::ptr::eq(v, e))
            .unwrap();
        let actual = &self.r.events.exits[&key];
        assert!(actual.site.1 >= arm.span.start && actual.site.2 <= arm.span.end);
        let text = &self.p.input.graph.catalog.0.files[actual.site.0.as_ref()].text;
        let action = q(&text[actual.site.1..actual.site.2]);
        let scope = block
            .label
            .as_ref()
            .map_or_else(|| q(block.target.path.segments.last().unwrap()), |s| q(s));
        (scope, action, site(&d.file.mark(arm.span).location))
    }
}

pub(super) fn project(
    id: &str,
    request: &JsonValue,
    p: &Assessment<'_>,
    fields: &mut Fields,
    raw: &mut String,
) {
    if let Some(case) = id.strip_prefix("commit.") {
        commit::project(case, request, p, fields);
    } else {
        project_isolation(id.strip_prefix("isolation.").unwrap(), p, fields, raw);
    }
    writeln!(raw, "projected {id} {}", object(fields)).unwrap();
}

fn project_isolation(id: &str, p: &Assessment<'_>, fields: &mut Fields, raw: &mut String) {
    if matches!(id, "reference" | "operational") {
        legacy(p, fields);
        return;
    }
    let r = p.operational.as_ref().unwrap();
    match id {
        "full" | "lift_empty" | "lift_rerun" | "strict_flow" | "ordinary_flow" => {
            ledger(p, r, fields);
        }
        "multi" | "rc_default" | "rc_inline" | "rc_spread" => choices(p, r, id, fields),
        "enclosing" => {
            let e = r
                .events
                .edges
                .iter()
                .find(|e| e.cause == Cause::Conflict)
                .unwrap();
            let g = Graph::new(p, &e.family);
            let (owner, action, _) = g.transfer(e);
            let policy = g.step(e);
            let lock = policy
                .actions
                .iter()
                .zip(&policy.origins)
                .find_map(|(a, o)| {
                    matches!(a, crate::check::e3::explore::policies::Action::Scope(..)).then_some(o)
                })
                .unwrap();
            assert_eq!(owner, q(lock.owner.name()));
            fields.insert("handler", array([q("lock"), owner, exit(e), action]));
            fields.insert(
                "released",
                (e.after.locks.iter().all(Option::is_none)
                    && e.after.implicit_row_locks.iter().all(Option::is_none))
                .to_string(),
            );
        }
        _ => {
            let k = r
                .runs
                .keys()
                .find(|k| k.0 != k.1 && k.0.name() == "f")
                .unwrap();
            let graph = Graph::new(p, k);
            if id.starts_with("view_") {
                view(&graph, id, fields);
            } else {
                interference(&graph, id, fields, raw);
            }
        }
    }
}

fn legacy(p: &Assessment<'_>, f: &mut Fields) {
    let mut mixed = false;
    let mut rows = vec![];
    for w in &p.warnings {
        let Reason::Unsupported(reason @ "mixed_datastore_policy") = w.reason else {
            continue;
        };
        let entry = w.claim.as_ref().unwrap().operation();
        let [peer] = p.input.effective.get(entry).resources("conflicts") else {
            panic!()
        };
        if let Some(r) = &p.operational {
            let family = (entry.clone(), peer.clone());
            mixed |= r
                .runs
                .get(&family)
                .is_some_and(|run| run.audit.nodes.values().any(|n| n.visited));
            assert!(r.directions.entries[entry].omitted.contains(peer));
        } else {
            let run = &p.runs[entry];
            mixed |= run.explored.contains(peer);
            assert!(run.omitted.contains(peer));
        }
        rows.push(array([
            q(entry.name()),
            q(peer.name()),
            q("unsupported_semantics"),
            q(reason),
            origin(p.input, w.site.as_ref().unwrap()),
        ]));
    }
    f.insert("omitted", array(rows));
    f.insert("mixed_executed", mixed.to_string());
}

fn choices(p: &Assessment<'_>, r: &Report, id: &str, f: &mut Fields) {
    let singles = r
        .runs
        .keys()
        .filter(|k| k.0 == k.1)
        .map(|k| Graph::new(p, k))
        .collect::<Vec<_>>();
    f.insert(
        "isolation",
        array(
            singles
                .iter()
                .map(|g| isolation(g.table.actors[0].steps[0].isolation)),
        ),
    );
    if id == "multi" {
        f.insert(
            "missing",
            array(singles.iter().map(|g| {
                array([
                    q(g.family.0.name()),
                    names(&g.policy(0, "isolation").missing),
                ])
            })),
        );
        return;
    }
    f.insert(
        "conflicts",
        r.events
            .edges
            .iter()
            .filter(|e| e.cause == Cause::Conflict)
            .count()
            .to_string(),
    );
    let owner = &singles[0].policy(0, "isolation").owner;
    let files = File::all(&p.input.graph.catalog);
    let exp = &p.input.lowered.expansion;
    let ctx = Context::new(Index::new(&p.input.graph.source, &files), exp);
    let mut sites = vec![];
    if let Some(mark) = field_mark(&ctx, &p.input.effective, owner, "isolation") {
        sites.push(site(&mark.location));
        let Source::Written(i) = p.input.effective.get(owner).producers["isolation"] else {
            panic!()
        };
        let mut frame = &exp.arena.frames[exp.arena.fields[i].frame];
        while let Some(edge) = frame.parent {
            frame = &exp.arena.frames[edge.caller];
            let (file, items) = ctx.index.input(&exp.arena.sites[frame.site]).unwrap();
            let Setting::Spread { node, .. } = items[edge.ordinal] else {
                panic!()
            };
            sites.push(site(&file.node(node).location));
        }
    }
    f.insert("origin", array(sites));
}

fn path_profiles(g: &Graph<'_>, width: usize) -> String {
    let length = g.model.flows[0].steps.len();
    let rows = (0..width)
        .flat_map(|pass| (0..width).map(move |start| (pass, start)))
        .map(|(pass, start)| {
            let selected = (0..width * length)
                .map(|i| (start + if pass == 0 { i / length } else { i }) % width)
                .collect::<Vec<_>>();
            let path = g.path(width, &selected);
            assert!(
                path.last()
                    .unwrap()
                    .after
                    .actors
                    .iter()
                    .all(|actor| matches!(actor.pc, ActorPc::Done(_)))
            );
            let order = array(path.iter().map(|e| e.actor.to_string()));
            if width == 1 {
                order
            } else {
                let switches = path
                    .windows(2)
                    .filter(|pair| pair[0].actor != pair[1].actor)
                    .count();
                array([
                    order,
                    q(if switches > 1 {
                        "interleaved"
                    } else {
                        "serial"
                    }),
                ])
            }
        });
    array(rows)
}
pub(super) fn ledger(assessment: &Assessment<'_>, r: &Report, f: &mut Fields) {
    let mut families = vec![];
    let mut directions = vec![];
    for (entry, d) in &r.directions.entries {
        for peer in &d.selected {
            let k = (entry.clone(), peer.clone());
            let g = Graph::new(assessment, &k);
            let audit = &r.runs[&k].audit;
            for root in &audit.roots {
                let width = audit.nodes[root].actors.len();
                families.push(array([
                    names([entry, peer]),
                    width.to_string(),
                    path_profiles(&g, width),
                ]));
            }
            if peer != entry {
                let mut rows = Fields::new();
                ledger_path(&g, &mut rows);
                directions.push(rows);
            }
        }
    }
    f.insert("families", array(families));
    if directions.len() == 1 {
        f.extend(directions.pop().unwrap());
    } else {
        for d in &mut directions {
            d.insert("diagnostics", f["diagnostics"].clone());
        }
        f.insert("directions", array(directions.iter().map(object)));
    }
}
fn ledger_policies(g: &Graph<'_>) -> String {
    let actors = &g.table.actors;
    array(actors.iter().enumerate().map(|(i, a)| {
        let decision = g.policy(i, "isolation");
        let effective = isolation(a.steps[0].isolation);
        assert_eq!(effective, q(&decision.used));
        array([
            q(a.flow.name()),
            i.to_string(),
            q(&decision.request.as_ref().unwrap().choice),
            effective,
            names(&a.active),
            names(&decision.missing),
            site(&decision.site.location),
        ])
    }))
}
fn ledger_path(g: &Graph<'_>, f: &mut Fields) {
    let actors = &g.table.actors;
    let strict = actors
        .iter()
        .position(|a| a.steps[0].isolation == IsolationLevel::Serializable)
        .unwrap();
    let ordinary = 1 - strict;
    let order = [strict, ordinary];
    let path = g.path(2, &[strict, ordinary, ordinary, strict]);
    let read = path[1];
    let rc = read.after.actors[ordinary].active_tx.as_ref().unwrap();
    assert_eq!(g.step(read).isolation, IsolationLevel::ReadCommitted);
    assert!(rc.read_snapshot.is_none());
    assert_eq!(g.view(read, 0), g.committed(g.before(read), 0));
    assert_eq!(g.snapshot(&read.after, strict, 0), g.view(path[0], 0));
    let by_slot = |i: usize, x: String| array([q(actors[i].flow.name()), i.to_string(), x]);
    f.insert("policies", ledger_policies(g));
    let mut charges = [0_usize; 5];
    let mut snapshots = vec![];
    let mut rows = vec![];
    let mut origins = vec![];
    for edge in &path {
        snapshots.push(array(
            order.map(|i| by_slot(i, g.snapshot(&edge.after, i, 0))),
        ));
        let tx = edge.staged.as_ref().unwrap();
        for (count, debit) in charges.iter_mut().zip(edge.charges) {
            *count += debit;
        }
        if !tx.origins.is_empty() {
            origins.push(super::bounds::writers(g.p, g.model, g.table, tx));
        }
        let reading = edge.after.actors[edge.actor].active_tx.is_some();
        rows.push(array([
            edge.actor.to_string(),
            g.step_name(edge),
            g.committed(g.before(edge), 0),
            g.committed(&edge.after, 0),
            if reading {
                q("read")
            } else {
                disposition(edge)
            },
            if reading { g.view(edge, 0) } else { exit(edge) },
        ]));
    }
    f.insert("transitions", array(rows));
    f.insert("snapshots", array(snapshots));
    f.insert(
        "prefix_charges",
        array(charges.iter().map(usize::to_string)),
    );
    f.insert("commit_origins", array(origins));
    let terminal = |i| *path.iter().rev().find(|e| e.actor == i).unwrap();
    let stage = |i| terminal(i).staged.as_ref().unwrap();
    f.insert(
        "reads",
        array(order.map(|i| by_slot(i, g.sets(&stage(i).read_machines, false)))),
    );
    f.insert(
        "writes",
        array(order.map(|i| by_slot(i, g.sets(&stage(i).written_machines, false)))),
    );
    f.insert(
        "published",
        array(order.map(|i| {
            let edge = terminal(i);
            let committed = matches!(
                edge.cause,
                Cause::Call(Channel::Ok) | Cause::Commit(_, true)
            ) && !edge.aborted;
            if committed {
                assert_eq!(g.staged(stage(i), 0), g.committed(&edge.after, 0));
            }
            by_slot(i, committed.to_string())
        })),
    );
    let edge = terminal(strict);
    let (owner, action, at) = g.transfer(edge);
    f.insert("origin", at);
    let ActorPc::Done(ExitKind::EnvErr(_)) = edge.after.actors[edge.actor].pc else {
        panic!()
    };
    f.insert(
        "transfer",
        array([
            q(g.flow(edge).name()),
            edge.actor.to_string(),
            owner,
            exit(edge),
            action,
            q("env_err"),
        ]),
    );
}

// A machine absent from this family's admission has no state slot. Record
// exactly which machines, schemas and counters each committed row contains.
fn scoped_prefix(g: &Graph<'_>, path: &[&Edge], raw: &mut String) {
    let rows = path.iter().map(|edge| {
        let tx = edge.staged.as_ref().unwrap();
        let scoped = g.model.machines.iter().enumerate().map(|(i, m)| {
            array([
                q(&m.name),
                q(&name(g.schema(i))),
                g.committed(&edge.after, i),
                array(edge.after.machine_counters[i][0].iter().map(i8::to_string)),
            ])
        });
        array([
            g.operation(edge),
            array(scoped),
            g.sets(&tx.read_machines, true),
            g.sets(&tx.written_machines, true),
        ])
    });
    writeln!(raw, "scope {}", array(rows)).unwrap();
}

// Both sides must have acted on distinct schemas of the same store. Only
// the last actor's own staged slot may be published on this terminal edge.
fn contrast(g: &Graph<'_>, path: &[&Edge], id: &str) {
    let last = *path.last().unwrap();
    let tx = last.staged.as_ref().unwrap();
    let peer = path.iter().find(|e| e.actor != last.actor).unwrap();
    let [peer_slot] = peer.staged.as_ref().unwrap().written_machines[..] else {
        panic!()
    };
    let [slot] = tx.written_machines[..] else {
        panic!()
    };
    let (a, b) = (usize::from(peer_slot), usize::from(slot));
    assert_ne!(g.schema(a), g.schema(b));
    let machines = &g.model.machines;
    assert_eq!(machines.len(), 2);
    assert_eq!(
        machines[a].datastore_idx.unwrap(),
        machines[b].datastore_idx.unwrap()
    );
    let first = path[0].staged.as_ref().unwrap();
    if id == "unrelated" {
        assert!(!tx.read_machines.contains(&peer_slot));
        assert!(first.read_machines.contains(&slot));
    } else {
        assert!(first.read_machines.contains(&peer_slot));
    }
    let prior = g.before(last);
    assert_eq!(prior.machine_states[a], last.after.machine_states[a]);
    assert_eq!(prior.machine_counters[a], last.after.machine_counters[a]);
    match last.cause {
        Cause::Conflict => {
            assert_eq!(prior.machine_states, last.after.machine_states);
            assert_eq!(prior.machine_counters, last.after.machine_counters);
        }
        Cause::Call(Channel::Ok) => {
            assert!(!last.aborted);
            assert_eq!(g.staged(tx, b), g.committed(&last.after, b));
        }
        _ => panic!(),
    }
}

fn interference(g: &Graph<'_>, id: &str, f: &mut Fields, raw: &mut String) {
    let schedule: &[usize] = match id {
        "aba" => &[0, 1, 1, 0],
        "commit_conflict" => &[0, 0, 1, 0],
        _ => &[0, 1, 0],
    };
    let path = g.path(2, schedule);
    let last = *path.last().unwrap();
    scoped_prefix(g, &path, raw);
    if id.ends_with("read_x_write_y")
        || matches!(id, "commit_conflict" | "counter" | "aba" | "unrelated")
    {
        contrast(g, &path, id);
    }
    let done = &last.after;
    if id.contains("_read_") {
        let tx = last.staged.as_ref().unwrap();
        let reads = path[0].staged.as_ref().unwrap();
        assert!(
            reads
                .read_machines
                .iter()
                .all(|i| tx.read_machines.contains(i))
        );
        f.insert(
            "sets",
            array([
                g.sets(&reads.read_machines, false),
                g.sets(&tx.written_machines, false),
            ]),
        );
        f.insert("committed", g.states(done));
        f.insert("disposition", disposition(last));
        f.insert(
            "prefix",
            array(path.iter().map(|e| {
                let port = &g.model.ports[g.step(e).port];
                let observed = if port.writes_schemas.is_empty() {
                    g.view(e, 0)
                } else if e.actor == 1 {
                    g.committed(&e.after, 0)
                } else {
                    exit(e)
                };
                array([q(g.flow(e).name()), g.step_name(e), observed])
            })),
        );
        return;
    }
    f.insert(
        "committed",
        array(done.machine_states.iter().enumerate().flat_map(|(m, _)| {
            std::iter::once(g.committed(done, m))
                .chain(done.machine_counters[m][0].iter().map(i8::to_string))
        })),
    );
    f.insert("exit", exit(last));
    f.insert("prefix", array(path.iter().map(|e| g.operation(e))));
    if id == "aba" {
        let tx = path[0].staged.as_ref().unwrap();
        let snapshot = tx.read_snapshot.as_ref().unwrap();
        f.insert(
            "snapshot",
            array([
                g.snapshot(&path[0].after, 0, 0),
                snapshot.counters[0].3.to_string(),
            ]),
        );
        f.insert(
            "commits",
            array(
                path.iter()
                    .filter(|e| {
                        e.after.actors[e.actor].active_tx.is_none()
                            && e.cause == Cause::Call(Channel::Ok)
                    })
                    .map(|e| {
                        let stage = e.staged.as_ref().unwrap();
                        let machine = usize::from(stage.written_machines[0]);
                        let block =
                            &g.model.flows[g.step(e).flow].tx_blocks[usize::from(stage.tx_idx)];
                        array([
                            q(g.flow(e).name()),
                            q(&block.label),
                            q(&name(g.schema(machine))),
                            g.committed(g.before(e), machine),
                            g.committed(&e.after, machine),
                        ])
                    }),
            ),
        );
    }
    if id == "own_write" {
        let first = path[0];
        let stage = first.staged.as_ref().unwrap();
        let m = usize::from(stage.written_machines[0]);
        f.insert(
            "views",
            array([g.staged(stage, m), g.view(path[1], m), g.view(last, m)]),
        );
    }
}
fn view(g: &Graph<'_>, id: &str, f: &mut Fields) {
    let path = g.path(2, &[0, 1, 0, 0]);
    let [begin, peer, get, end] = path.as_slice() else {
        panic!()
    };
    let stage = end.staged.as_ref().unwrap();
    let flow = &g.model.flows[g.step(get).flow];
    let key = flow.steps[g.pc(get)].bind.as_ref().unwrap();
    let Value::Int(answer) = g.worlds(get)[0].locals[key] else {
        panic!()
    };
    f.insert("capture", array([q(key), answer.to_string()]));
    f.insert("reads", g.sets(&stage.read_machines, true));
    f.insert("writes", g.sets(&stage.written_machines, true));
    let row = |e: &Edge, obs: Vec<String>| {
        array([q(g.flow(e).name()), g.step_name(e)].into_iter().chain(obs))
    };
    let read = g.view(get, 0);
    f.insert(
        "path",
        array([
            row(begin, vec![g.view(begin, 1)]),
            row(peer, vec![g.committed(&peer.after, 0)]),
            row(get, vec![read.clone(), answer.to_string()]),
            row(end, vec![exit(end)]),
        ]),
    );
    let snap = g.snapshot(g.before(get), 0, 0);
    assert_eq!(read, snap);
    f.insert(
        "view",
        q(if read == g.committed(g.before(get), 0) {
            "committed"
        } else {
            "snapshot"
        }),
    );
    f.insert(
        "predicate_view",
        array([q(&name(g.schema(0))), read, g.committed(g.before(get), 0)]),
    );
    if id == "view_guard" {
        let reverse = g.path(2, &[1, 0, 0]);
        let close = reverse[2];
        let Cause::Call(channel @ Channel::Logic(_)) = &close.cause else {
            panic!()
        };
        assert_eq!(g.step(close).step, g.step(get).step);
        assert_eq!(g.view(close, 0), g.committed(g.before(close), 0));
        assert!(g.worlds(close).iter().all(|w| !w.locals.contains_key(key)));
        f.insert(
            "contrast",
            array(
                reverse
                    .iter()
                    .map(|e| g.operation(e))
                    .chain([label(channel), "null".to_owned()]),
            ),
        );
    }
}
