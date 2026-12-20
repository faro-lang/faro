//! Observe timer alternatives and crashes on actual seed and path boundaries.
use super::{
    records::{Fields, array, claim, object, origin, reason, site, status},
    transactions::{Graph, exit, names, tag},
};
use crate::{
    candidate::{
        CheckedModel, DeclId,
        claims::Claim,
        destination::{Context, Source},
        evidence::{Assessment, Reason, Status},
        graph::Index,
        identity::File,
        operational::{
            events::{Cause, Edge},
            report::Family,
        },
    },
    check::e3::{
        explore::{
            ActorPc, ExitKind, State,
            policies::{Policies, Timer},
        },
        model::operational::Channel,
    },
    json::JsonValue,
    query::json_str as q,
};
use faro_syntax::syntax::authored::{Role, Setting};
use std::{collections::BTreeSet, fmt::Write as _};
pub(super) fn project(id: &str, p: &Assessment<'_>, fields: &mut Fields, raw: &mut String) {
    match id {
        "empty" | "unresolved" => uncertain(p, fields, raw),
        "enforced" | "removed" | "descriptive" => crashes(p, fields),
        "slots" => slots(p, fields),
        key if key.starts_with("exit_") => termination(p, fields),
        key if key.starts_with("guard_") || key.starts_with("update_") => {
            blocked(p, fields);
        }
        _ => timers(p, fields, id.starts_with("common_")),
    }
    writeln!(raw, "projected {id} {}", object(fields)).unwrap();
}
fn participants(table: &Policies, s: &State) -> String {
    array(s.actors.iter().enumerate().map(|(slot, actor)| {
        let policy = &table.actors[usize::from(actor.flow_idx)];
        array([
            slot.to_string(),
            q(policy.flow.name()),
            names(&policy.active),
        ])
    }))
}
pub(super) fn invalid_links(input: &CheckedModel, request: &JsonValue) -> (Family, Vec<DeclId>) {
    let actors = &input.facts.actors;
    let lookup = |v: &JsonValue| actors.keys().find(|k| k.name() == v.as_str().unwrap());
    let [a, b] = request.get("family").unwrap().as_array().unwrap() else {
        panic!()
    };
    let (entry, peer) = (lookup(a).unwrap(), lookup(b).unwrap());
    let keys = request.get("participants").unwrap().as_array().unwrap();
    let ids = keys
        .iter()
        .enumerate()
        .map(|(i, key)| {
            let seed = [entry, peer][i];
            if let Some(id) = lookup(key) {
                assert_eq!(id, seed);
                return id.clone();
            }
            let mut missing = seed.clone();
            missing.owners.last_mut().unwrap().name = key.as_str().unwrap().to_owned();
            assert!(!actors.contains_key(&missing));
            missing
        })
        .collect();
    ((entry.clone(), peer.clone()), ids)
}

fn uncertain(p: &Assessment<'_>, fields: &mut Fields, raw: &mut String) {
    let report = p.operational.as_ref().unwrap();
    let (family, ids) = report.directions.timer_participants.as_ref().unwrap();
    let g = Graph::new(p, family);
    let node = root(&g);
    let original = at(&g, node);
    let [timer] = g.table.timers.as_slice() else {
        panic!()
    };
    assert_eq!(original.actors.len(), 2);
    fields.insert("seed", participants(g.table, original));
    let rows = ids.iter().enumerate().map(|(i, id)| {
        let linked = p.input.facts.actors.contains_key(id);
        if linked {
            assert_eq!(
                &g.table.actors[usize::from(original.actors[i].flow_idx)].flow,
                id
            );
        }
        array([
            i.to_string(),
            if linked {
                q(id.name())
            } else {
                "null".to_owned()
            },
        ])
    });
    fields.insert("participants", array(rows));
    fields.insert("resolved", timer.resolved.to_string());
    fields.insert("inhibitors", names(&timer.inhibitors));
    let eligible = report
        .events
        .timers
        .contains(&(family.clone(), node, 0, 0, true));
    assert!(eligible && !timer.resolved);
    assert!(!g.edges().any(|e| matches!(e.cause, Cause::Timer(..))));
    let owner = Claim::Safety(family.0.clone());
    let outcome = &p.outcomes[&owner];
    let omitted = Reason::Unsupported("unresolved_participants");
    assert_eq!(outcome.status, Status::Unknown);
    assert!(outcome.reasons.contains(&omitted));
    assert!(outcome.witnesses.is_empty());
    for (claim, result) in &p.outcomes {
        if *claim != owner {
            assert_eq!(result.status, Status::Proved, "{claim:?}");
        }
    }
    assert!(p.outcomes.contains_key(&Claim::Safety(family.1.clone())));
    assert!(report.omissions.iter().any(|(claim, at, r)| {
        claim == &owner
            && at.family.as_ref() == Some(family)
            && at.node == Some(node)
            && site(&at.mark.location) == origin(p.input, &timer.site.site)
            && r == &omitted
    }));
    writeln!(
        raw,
        "seed {original:?} ids {ids:?} permission {timer:?} outcomes {:?}",
        p.outcomes
    )
    .unwrap();
    let model = g.model;
    let input = p.input;
    fields.insert("dependent", status(outcome.status));
    fields.insert(
        "confirmed_witness",
        (!outcome.witnesses.is_empty()).to_string(),
    );
    fields.insert("eligible", eligible.to_string());
    fields.insert(
        "reasons",
        array(outcome.reasons.iter().map(|r| q(reason(r).0))),
    );
    fields.insert(
        "affected",
        array(p.outcomes.iter().flat_map(|(key, result)| {
            result.reasons.iter().map(move |r| {
                let (kind, detail) = reason(r);
                array([q(&claim(key)), status(result.status), q(kind), detail])
            })
        })),
    );
    let machine = &model.machines[timer.machine];
    let tr = &machine.transitions[timer.transition.unwrap()];
    fields.insert(
        "alternative",
        array([
            q(&tr.name),
            0.to_string(),
            tag(&machine.states[usize::from(original.machine_states[timer.machine][0])]),
            tag(&machine.states[usize::from(timer.to.unwrap())]),
            origin(input, &timer.site.site),
        ]),
    );
}
fn root(g: &Graph<'_>) -> usize {
    *g.r.runs[g.family].audit.roots.first().unwrap()
}
fn at<'a>(g: &Graph<'a>, n: usize) -> &'a State {
    &g.r.events.states[&(g.family.clone(), n)]
}
fn find<'a>(g: &Graph<'a>, node: usize, actor: usize, cause: &Cause) -> Option<&'a Edge> {
    let mut matches = g
        .edges()
        .filter(|e| e.parent == node && e.actor == actor && &e.cause == cause);
    let result = matches.next();
    assert!(matches.next().is_none());
    if let Some(e) = result {
        assert_eq!(e.after, *at(g, dest(e)));
    }
    result
}
fn dest(edge: &Edge) -> usize {
    edge.destination.unwrap()
}
fn ok<'a>(g: &Graph<'a>, node: usize, actor: usize) -> &'a Edge {
    find(g, node, actor, &Cause::Call(Channel::Ok)).unwrap()
}
fn listed(input: &CheckedModel, timer: &Timer) -> (String, String) {
    let files = File::all(&input.graph.catalog);
    let ctx = Context::new(
        Index::new(&input.graph.source, &files),
        &input.lowered.expansion,
    );
    let id = &timer.site.owner;
    let machine = &ctx.declarations.machines[id];
    let node = machine
        .file
        .children(machine.node, Role::MachineMember)
        .nth(timer.member)
        .unwrap();
    let (_, settings) = input
        .effective
        .occurrence(&input.lowered, id, node)
        .unwrap();
    let field = settings.field("unless_relaxed_by").unwrap();
    let Source::Written(index) = field.source else {
        panic!()
    };
    let arena = &input.lowered.expansion.arena;
    let origin = &arena.fields[index];
    let frame = &arena.frames[origin.frame];
    let (file, items) = ctx.index.input(&arena.sites[frame.site]).unwrap();
    let Setting::Named { node, .. } = items[origin.ordinal] else {
        panic!()
    };
    let value = file.child(node, Role::Value);
    let names = file.children(value, Role::Value).filter_map(|child| {
        let mark = file.node(child);
        let premise = ctx.reference(&mark).unwrap();
        assert!(timer.listed.contains(premise));
        timer
            .inhibitors
            .contains(premise)
            .then(|| array([q(premise.name()), site(&mark.location)]))
    });
    (site(&file.node(value).location), array(names))
}
fn timed(g: &Graph<'_>, e: &Edge) -> String {
    let Cause::Timer(i, slot) = e.cause else {
        panic!()
    };
    let t = &g.table.timers[i];
    let rule = &g.model.machines[t.machine].transitions[t.transition.unwrap()];
    let value = |s: &State| g.state(t.machine, s.machine_states[t.machine][slot]);
    array([
        q(&rule.name),
        slot.to_string(),
        value(g.before(e)),
        value(&e.after),
    ])
}
fn timers(p: &Assessment<'_>, fields: &mut Fields, common: bool) {
    let report = p.operational.as_ref().unwrap();
    let mut directions = vec![];
    for family in report.runs.keys().filter(|k| k.0 != k.1) {
        let g = Graph::new(p, family);
        let [timer] = g.table.timers.as_slice() else {
            panic!()
        };
        let seed = at(&g, root(&g));
        let pair = participants(g.table, seed);
        let (list, sites) = listed(p.input, timer);
        let self_pair = (family.0.clone(), family.0.clone());
        let single = Graph::new(p, &self_pair);
        assert_eq!(at(&single, root(&single)).actors.len(), 1);
        let alone = &single.table.timers[0];
        let mut row = Fields::from([
            ("participants", pair),
            ("singleton_inhibitors", names(&alone.inhibitors)),
            (
                "timers",
                array([array([
                    q(family.0.name()),
                    q(family.1.name()),
                    names(&timer.inhibitors),
                    (!timer.inhibitors.is_empty()).to_string(),
                    list,
                    origin(p.input, &timer.site.site),
                ])]),
            ),
        ]);
        let (paths, descriptors, boundaries) = boundaries(&g, timer);
        row.insert("paths", array(paths));
        if common {
            fields.insert("overrides", names(&p.input.facts.actors[&family.0].lifted));
            if directions.is_empty() {
                fields.extend(row.clone());
            }
            row.insert("inhibitor_origins", sites);
            directions.push(object(&row));
        } else {
            fields.extend(row);
            fields.insert("descriptors", array(descriptors));
            fields.insert("at_boundary", array(boundaries));
            fields.insert(
                "member",
                array([
                    q(&g.model.machines[timer.machine].name),
                    timer.member.to_string(),
                    timer.transition.unwrap().to_string(),
                    0.to_string(),
                    g.committed(seed, timer.machine),
                    g.state(timer.machine, timer.to.unwrap()),
                ]),
            );
        }
    }
    if common {
        fields.insert("directions", array(directions));
    }
}

fn boundaries(g: &Graph<'_>, timer: &Timer) -> (Vec<String>, Vec<String>, Vec<String>) {
    let seed = at(g, root(g));
    let mut paths = vec![];
    let mut descriptors = vec![];
    let mut boundaries = vec![];
    let zero = root(g);
    for (i, node) in std::iter::once((None, zero))
        .chain((0..seed.actors.len()).map(|slot| (Some(slot), dest(ok(g, zero, slot)))))
    {
        let state = at(g, node);
        let mut boundary = vec![];
        for (slot, actor) in state.actors.iter().enumerate() {
            let done = matches!(actor.pc, ActorPc::Done(_));
            boundary.push(done.to_string());
            if i.is_none() || done {
                let policy = &g.table.actors[usize::from(actor.flow_idx)];
                descriptors.push(array([
                    slot.to_string(),
                    q(policy.flow.name()),
                    names(&policy.active),
                    q(if done { "finished" } else { "future" }),
                ]));
            }
        }
        boundaries.push(array(
            std::iter::once(usize::from(i.is_some()).to_string()).chain(boundary),
        ));
        let actual =
            g.r.events
                .timers
                .iter()
                .find(|(k, n, t, s, _)| k == g.family && *n == node && *t == 0 && *s == 0)
                .unwrap();
        let expiry = find(g, node, 0, &Cause::Timer(0, 0));
        assert_eq!(actual.4, expiry.is_some());
        assert_eq!(actual.4, timer.inhibitors.is_empty());
        if let Some(edge) = expiry {
            let mut sequence = vec![timed(g, edge)];
            if let Some(slot) = i {
                let prior = ok(g, zero, slot);
                let after = ok(g, dest(edge), 1 - slot);
                sequence.insert(0, array([prior.actor.to_string(), exit(prior)]));
                sequence.push(array([after.actor.to_string(), exit(after)]));
            }
            paths.push(array(sequence));
        }
    }

    (paths, descriptors, boundaries)
}
fn mixed<'a>(p: &'a Assessment<'_>) -> &'a crate::candidate::operational::report::Family {
    p.operational
        .as_ref()
        .unwrap()
        .runs
        .keys()
        .find(|k| k.0 != k.1)
        .unwrap()
}
fn slots(p: &Assessment<'_>, fields: &mut Fields) {
    let g = Graph::new(p, mixed(p));
    let timer = &g.table.timers[0];
    let machine = timer.machine;
    let mut node = root(&g);
    let mut rows = vec![];
    for slot in 0..g.model.machines[machine].instances {
        let e = find(&g, node, 0, &Cause::Timer(0, slot)).unwrap();
        let value = |s: &State, n| g.state(machine, s.machine_states[machine][n]);
        rows.push(array([
            slot.to_string(),
            value(g.before(e), slot),
            value(&e.after, slot),
            value(&e.after, 1 - slot),
        ]));
        node = dest(e);
    }
    fields.insert("expiries", array(rows));
    let no_self = g.edges().all(|e| {
        !matches!(e.cause, Cause::Timer(..)) || g.before(e).machine_states != e.after.machine_states
    });
    fields.insert("no_self_event", no_self.to_string());
}
fn one<'a>(p: &'a Assessment<'a>) -> Graph<'a> {
    Graph::new(
        p,
        p.operational.as_ref().unwrap().runs.keys().next().unwrap(),
    )
}
fn blocked(p: &Assessment<'_>, fields: &mut Fields) {
    let g = one(p);
    let mut blocked = vec![];
    let mut events = vec![];
    let node = root(&g);
    let seed = at(&g, node);
    for (family, n, index, slot, enabled) in &g.r.events.timers {
        if family != g.family || *n != node || !*enabled {
            continue;
        }
        let timer = &g.table.timers[*index];
        let machine = timer.machine;
        let from = g.state(machine, seed.machine_states[machine][*slot]);
        let at = origin(p.input, &timer.site.site);
        let edge = find(&g, node, 0, &Cause::Timer(*index, *slot));
        if let Some(compiled) = timer.transition {
            let e = edge.unwrap();
            events.push(array([
                timer.member.to_string(),
                compiled.to_string(),
                slot.to_string(),
                from,
                g.state(machine, e.after.machine_states[machine][*slot]),
                at,
            ]));
            continue;
        }
        assert!(edge.is_none());
        let (_, _, omission) =
            g.r.omissions
                .iter()
                .find(|(_, s, _)| {
                    s.family.as_ref() == Some(family)
                        && s.node == Some(*n)
                        && site(&s.mark.location) == at
                })
                .unwrap();
        let (kind, detail) = reason(omission);
        blocked.push(array([
            timer.member.to_string(),
            from,
            g.state(machine, timer.to.unwrap()),
            q(kind),
            detail,
            at,
        ]));
        let m = &g.model.machines[machine];
        let component = |id: &DeclId| q(&format!("{}.{}", m.name, id.name()));
        assert!(timer.reads.contains(&timer.site.owner));
        let counters = timer
            .reads
            .iter()
            .filter(|id| id.kind() == crate::candidate::identity::Kind::Counter);
        fields.insert(
            "reads",
            array(std::iter::once(q(&format!("{}.state", m.name))).chain(counters.map(component))),
        );
        fields.insert(
            "writes",
            array(
                timer
                    .writes
                    .iter()
                    .map(|&i| q(&format!("{}.state", g.model.machines[i].name)))
                    .chain(timer.counter_writes.iter().map(component)),
            ),
        );
    }
    fields.insert("blocked", array(blocked));
    fields.insert("events", array(events));
    fields.insert(
        "quiescence",
        g.r.runs[g.family].audit.nodes[&node].quiescent.to_string(),
    );
}
fn termination(p: &Assessment<'_>, fields: &mut Fields) {
    let g = one(p);
    let edge = ok(&g, root(&g), 0);
    let actor = &edge.after.actors[edge.actor];
    let result = match &actor.pc {
        ActorPc::Done(ExitKind::Ok) => "ok",
        ActorPc::Done(ExitKind::LogicErr(_)) => "logic",
        ActorPc::Done(ExitKind::EnvErr(_)) => "env",
        _ => panic!(),
    };
    let [obligation] = g.model.obligations.as_slice() else {
        panic!()
    };
    assert!(obligation.allow_open_on_err);
    let leaked = g.r.runs[g.family]
        .traces
        .iter()
        .any(|t| t.code == "E_OBLIGATION_LEAK");
    fields.insert("exit", q(result));
    fields.insert("active", (actor.obligations != 0).to_string());
    fields.insert("leak", leaked.to_string());
}
fn crashes(p: &Assessment<'_>, fields: &mut Fields) {
    let report = p.operational.as_ref().unwrap();
    let mut crashes = vec![];
    for family in report.runs.keys().filter(|k| k.0 != k.1) {
        let g = Graph::new(p, family);
        let actor = g.table.actors.iter().position(|a| a.crash).unwrap();
        let disabled = &g.table.actors[1 - actor];
        assert!(!disabled.crash);
        assert!(
            g.edges()
                .all(|e| e.cause != Cause::Fault || e.actor == actor)
        );
        fields.insert("disabled", q(disabled.flow.name()));
        let current = &g.table.actors[actor];
        let normative = p
            .input
            .effective
            .get(&current.flow)
            .values
            .contains_key("normative");
        fields.insert("normative", normative.to_string());
        let mut rows = vec![];
        let mut node = root(&g);
        for step in &current.steps {
            let fault = find(&g, node, actor, &Cause::Fault).unwrap();
            let before = g.before(fault);
            let result = &fault.after;
            let affected = &result.actors[actor];
            assert_eq!(step.step, g.step(fault).step);
            assert_eq!(before.machine_states, result.machine_states);
            assert!(matches!(affected.pc, ActorPc::Done(ExitKind::Crashed)));
            assert!(affected.active_tx.is_none());
            let locks = result.locks.iter().filter(|l| l.is_some()).count()
                + result
                    .implicit_row_locks
                    .iter()
                    .filter(|l| l.is_some())
                    .count();
            let view = before.actors[actor]
                .active_tx
                .as_ref()
                .map_or_else(|| g.committed(before, 0), |tx| g.staged(tx, 0));
            rows.push(array([
                g.step_name(fault),
                view,
                g.committed(result, 0),
                (affected.obligations != 0).to_string(),
                locks.to_string(),
            ]));
            node = dest(ok(&g, node, actor));
        }
        assert!(find(&g, node, actor, &Cause::Fault).is_none());
        crashes.push(array([
            q(family.0.name()),
            q(family.1.name()),
            actor.to_string(),
            array(rows),
        ]));
        if crashes.len() == 1 {
            leak_sites(&g, fields);
        }
    }
    fields.insert("crashes", array(crashes));
}
fn leak_sites(g: &Graph<'_>, fields: &mut Fields) {
    let input = g.p.input;
    let witnesses =
        g.p.outcomes
            .values()
            .flat_map(|o| &o.witnesses)
            .collect::<Vec<_>>();
    let leak = witnesses
        .iter()
        .find(|w| w.code == "E_OBLIGATION_LEAK")
        .unwrap();
    let files = File::all(&input.graph.catalog);
    let ctx = Context::new(
        Index::new(&input.graph.source, &files),
        &input.lowered.expansion,
    );
    let id = g.p.reverse[&g.model.obligations[0].fqn];
    let decl = &ctx.declarations.entries[id];
    let faro_syntax::syntax::ast::TopEntryKind::Obligation(o) = &decl.body.kind else {
        panic!()
    };
    assert!(
        leak.primary.location.span.start >= o.span.start
            && leak.primary.location.span.end <= o.span.end
    );
    fields.insert(
        "sites",
        array(
            std::iter::once(site(&decl.file.mark(o.span).location))
                .chain(leak.related.iter().take(2).map(|m| site(&m.location))),
        ),
    );
    let mut seen = BTreeSet::new();
    fields.insert(
        "witnesses",
        array(
            witnesses
                .into_iter()
                .filter(|w| seen.insert(w.code))
                .map(|w| q(w.code)),
        ),
    );
}

fn pending(members: &str, instances: usize) -> crate::candidate::Analysis {
    super::reentrancy::checked(&format!(
        "[scope:async] obligation Pending
component c {{port run() port open_it() {{returns {{ok:void creates [Pending]}}}}
[states:['Init','Ready','Expired'],instances:{instances}] machine M {{
    'Init' -> 'Ready' on open_it
    {members}
}}}}
flow f for c.run {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}} steps {{a:c.open_it() return ok()}}}}"))
}

/// A completed actor, with no pending step, can still have a timer ahead.
pub(super) fn quiescence() {
    const EXPIRY: &str = "expire:'Ready' -> 'Expired' on timer(close)";
    let analysis = pending(EXPIRY, 1);
    let p = super::reentrancy::assess(&analysis);
    let g = one(&p);
    let audit = &g.r.runs[g.family].audit;
    let exited = dest(ok(&g, root(&g), 0));
    assert!(matches!(at(&g, exited).actors[0].pc, ActorPc::Done(_)));
    assert!(!audit.nodes[&exited].quiescent);
    let expired = dest(find(&g, exited, 0, &Cause::Timer(0, 0)).unwrap());
    assert!(audit.nodes[&expired].quiescent);
    let outcome = &p.outcomes[&Claim::Safety(g.family.0.clone())];
    assert_eq!(outcome.status, Status::Violated);
    let leak = outcome
        .witnesses
        .iter()
        .find(|w| w.code == "E_OBLIGATION_LEAK")
        .unwrap();
    assert_eq!(audit.hits[leak.runtime.unwrap()].node, expired);
    let text = &p.input.graph.catalog.0.files["a.faro"].text;
    let sites = leak
        .related
        .iter()
        .map(|m| {
            let span = m.location.span;
            &text[span.start..span.end]
        })
        .collect::<Vec<_>>();
    for expected in [EXPIRY, "c.open_it", "creates [Pending]", "return ok()"] {
        assert!(
            sites.contains(&expected),
            "{expected} absent from {sites:?}"
        );
    }
    let cycle = pending(
        &format!("{EXPIRY} reopen:'Expired' -> 'Ready' on timer(reopen)"),
        1,
    );
    let p = super::reentrancy::assess(&cycle);
    let g = one(&p);
    assert!(
        g.edges()
            .any(|e| e.merged && matches!(e.cause, Cause::Timer(..)))
    );
    assert!(
        g.r.runs[g.family]
            .audit
            .nodes
            .values()
            .all(|n| !n.quiescent)
    );
    assert!(
        p.outcomes[&Claim::Safety(g.family.0.clone())]
            .witnesses
            .is_empty()
    );
    let guarded = pending(&format!("counter n:Int(0..1) = 0 {EXPIRY} when n == 0"), 1);
    let p = super::reentrancy::assess(&guarded);
    no_leak(&p, &Reason::Unsupported("timer_effect"));
    timer_cutoff();
}

fn no_leak(p: &Assessment<'_>, why: &Reason) {
    let g = one(p);
    let safety = &p.outcomes[&Claim::Safety(g.family.0.clone())];
    assert_eq!(safety.status, Status::Unknown, "{safety:?}");
    assert!(safety.reasons.contains(why));
    assert!(safety.witnesses.is_empty());
    let exited = dest(ok(&g, root(&g), 0));
    assert!(!g.r.runs[g.family].audit.nodes[&exited].quiescent);
}

fn timer_cutoff() {
    use crate::candidate::operational::limits::EXPANSION;
    let mut members = String::new();
    for index in 0..=EXPANSION / 2 {
        writeln!(members, "e{index}:'Expired' -> 'Init' on timer(t{index})").unwrap();
    }
    let analysis = pending(&members, 2);
    let p = super::reentrancy::assess(&analysis);
    no_leak(&p, &Reason::ProofBudget("operation", 4097, 4096));
    let g = one(&p);
    let events = &g.r.events;
    assert_eq!(g.table.timers.len(), EXPANSION / 2 + 1);
    assert!(events.timers.iter().all(|(_, _, _, _, enabled)| !*enabled));
    for n in [root(&g), dest(ok(&g, root(&g), 0))] {
        assert_eq!(
            events
                .timers
                .iter()
                .filter(|(_, node, ..)| *node == n)
                .count(),
            EXPANSION
        );
        assert_eq!(
            events.timer_suffix[&(g.family.clone(), n)],
            (EXPANSION / 2, 0)
        );
    }
}
