//! Independent admission census and replay over one fresh managed revision.
use super::records::{Fields, array, name, object, site};
use crate::{
    candidate::{
        self, Analysis, DeclId,
        evidence::{Assessment, Reason, Run},
        inspection::EXPLORES,
        operational::{limits, report::Report},
    },
    catalog::snapshot::{Change, Snapshot, Source},
    check::e3::{explore::event_checks, model::IsolationLevel},
    query::json_str as q,
};
use std::fmt::Write as _;

pub(super) fn refresh(snapshot: &Snapshot, raw: &mut String) -> Analysis {
    let (path, file) = snapshot.revision.files.first_key_value().unwrap();
    let prefix = "// Δ 🧭\n";
    let old = candidate::analyze(
        snapshot
            .with_changes(&[Change::Put(Source {
                path: format!(".faro/{path}"),
                text: format!("{prefix}{}", file.text),
            })])
            .unwrap(),
    );
    let warning = old.result.as_ref().unwrap().facts.warnings[0]
        .primary
        .clone();
    let fresh = old.refresh(Ok(snapshot.clone())).unwrap();
    let revised = &fresh.result.as_ref().unwrap().facts.warnings[0].primary;
    assert_eq!(warning.span.start, revised.span.start + prefix.len());
    writeln!(raw, "refresh {warning:?} -> {revised:?}").unwrap();
    fresh
}

#[derive(Default, Debug)]
struct Audit {
    roots: usize,
    slots: usize,
    descriptors: usize,
    unvalidated: usize,
    unchecked: usize,
    recharged: usize,
    suffix: usize,
    entries: Vec<String>,
    states: usize,
    merges: usize,
    structural: usize,
    typed: usize,
    seeds: usize,
    frontier: usize,
    conserved: bool,
    balanced: bool,
}
impl Audit {
    fn new() -> Self {
        Self {
            conserved: true,
            balanced: true,
            ..Self::default()
        }
    }
    fn run(&mut self, r: &Run, second: &Run, actors: bool) {
        let audit = &r.audit;
        assert_eq!(audit, &second.audit);
        assert_eq!(r.traces, second.traces);
        self.states += audit.nodes.len();
        self.merges += audit.merges.len();
        self.roots += audit.roots.len();
        for (&idx, node) in &audit.nodes {
            if let Some((parent, _, _)) = &node.parent {
                assert!(*parent < idx);
                let before = &audit.nodes[parent];
                assert_eq!((node.depth, node.root), (before.depth + 1, before.root));
            } else {
                assert!(audit.roots.contains(&idx));
                self.slots += node.actors.len();
                assert_eq!(idx, node.root);
            }
        }
        for &(from, _, to) in &audit.merges {
            assert!(audit.nodes[&from].visited && audit.nodes.contains_key(&to));
        }
        assert_eq!(audit.hits.len(), r.traces.len());
        for (hit, trace) in audit.hits.iter().zip(&r.traces) {
            let found = audit.nodes.contains_key(&hit.node)
                && !trace.truncated
                && hit.predecessor.is_none_or(|n| audit.nodes[&n].visited)
                && (!actors
                    || audit.validated.iter().any(|(checked, code, _)| {
                        *code == trace.code
                            && checked.obligation == hit.obligation
                            && checked.invariant == hit.invariant
                            && checked.provenance == hit.provenance
                    }));
            self.unvalidated += usize::from(!found);
        }
    }
    fn entry(&mut self, id: &DeclId, descriptors: usize, base: (usize, usize)) {
        let roots = self.roots - base.0;
        let slots = self.slots - base.1;
        self.entries
            .push(format!("[{},{descriptors},{roots},{slots}]", q(&name(id))));
        self.descriptors += descriptors;
    }
    fn admission(&mut self, r: &Report, id: &DeclId) {
        let l = &r.ledgers[id];
        let pending = l
            .omitted_families
            .as_ref()
            .map_or(0, |(_, _, n)| n.saturating_sub(1));
        let primary = r.directions.entries[id].selected.len() - pending;
        let extra = r
            .runs
            .iter()
            .filter(|(k, _)| &k.0 == id)
            .map(|(family, run)| {
                let model = run.admission.as_ref().unwrap();
                let singleton = usize::from(
                    r.directions.edition.actors() && family.0 == family.1 && model.max_actors == 2,
                );
                (1 + singleton)
                    * (1 + model.extra_initial_states.len())
                    * (1 + r.directions.additional_seeds.len())
                    - 1
            })
            .sum::<usize>();
        // The root that first fails the unique-state limit has already
        // paid for its descriptor. An entry denial pays for neither that
        // descriptor nor any of its unbuilt successors.
        let unpaid = l
            .denied
            .iter()
            .map(|d| {
                let remaining = d.end - d.position.last().unwrap();
                match d.kind {
                    "families" => usize::from(matches!(d.reason, Reason::ProofBudget("entry", ..))),
                    "descriptor" | "repeat" => remaining,
                    "root" => remaining - 1,
                    _ => 0,
                }
            })
            .sum::<usize>();
        self.balanced &= l.descriptors + unpaid == primary + extra;
        self.conserved &= l.seed_prefixes.iter().sum::<usize>() == l.seed_assignments
            && l.seed_prefixes.iter().all(|n| *n <= limits::EXPANSION);
    }
    fn validation(r: &Report, id: &DeclId, l: &limits::EntryLedger) {
        let edge_checks = r
            .events
            .validation
            .iter()
            .filter(|(k, _)| &k.0 == id)
            .map(|(_, n)| *n)
            .sum::<usize>();
        let typed_checks = r
            .events
            .typed_checks
            .iter()
            .filter(|(k, _)| &k.0 == id)
            .map(|(_, n)| *n)
            .sum::<usize>();
        assert!(l.validations >= edge_checks && l.validations <= 3 * l.total());
        assert!(typed_checks <= l.total());
    }
    fn check(&mut self, r: &Report, other: &Report) {
        let d = r.directions.edition.actors();
        assert_eq!(r.ledgers, other.ledgers);
        assert_eq!(r.events, other.events);
        assert_eq!(r.states, other.states);
        assert_eq!(r.directions, other.directions);
        for id in r.directions.entries.keys() {
            let l = &r.ledgers[id];
            let base = (self.roots, self.slots);
            let before = self.states;
            for (family, run) in r.runs.iter().filter(|(k, _)| &k.0 == id) {
                self.run(run, &other.runs[family], d);
                let roots = r
                    .directions
                    .roots
                    .get(family)
                    .map_or(&[][..], Vec::as_slice);
                self.balanced &= roots.len() == run.audit.roots.len();
                for (&node, (machines, slots, _)) in run.audit.roots.iter().zip(roots) {
                    let root = &run.audit.nodes[&node];
                    assert!(root.actors.iter().map(|a| a.0).eq(slots.iter().copied()));
                    assert!(
                        root.machines
                            .iter()
                            .zip(machines)
                            .all(|(v, s)| v.iter().all(|i| i == s))
                    );
                }
            }
            self.entry(id, l.descriptors, base);
            self.admission(r, id);
            let charges = r.events.charges.iter().filter(|(k, _)| &k.0.0 == id);
            let mut structural =
                l.descriptors + r.events.timers.iter().filter(|t| &t.0.0 == id).count();
            let mut typed = 0;
            for (_, v) in charges {
                assert!(v.iter().sum::<usize>() <= limits::EXPANSION);
                structural += v[..4].iter().sum::<usize>();
                typed += v[4];
            }
            self.recharged += l.recharged;
            if d {
                Self::validation(r, id, l);
                self.conserved &= structural == l.combinations && typed == l.typed;
            } else {
                self.conserved &= l.descriptors
                    + r.edges
                        .iter()
                        .filter(|(s, ..)| s.family.as_ref().is_some_and(|f| &f.0 == id))
                        .count()
                    == l.combinations;
            }
            self.structural += l.combinations;
            self.typed += l.typed;
            self.seeds += l.seed_assignments;
            self.frontier = self.frontier.max(l.frontier);
            self.conserved &= l.total() <= limits::ENTRY
                && self.states - before == l.states
                && l.states <= l.limit;
            self.balanced &= l.descriptors >= l.root_allocations + l.preflight
                && l.root_allocations >= self.roots - base.0;
        }
        if d {
            self.balanced &= self.roots == r.events.roots;
            let mut verified = 0;
            for event in &r.events.edges {
                let family = &event.family;
                let run = &r.runs[family];
                let model = run.admission.as_ref().unwrap();
                let parent = &r.events.states[&(family.clone(), event.parent)];
                event_checks::incoming(model, &r.directions.policies[family], parent, event)
                    .unwrap();
                if let Some(dest) = event.destination {
                    assert_eq!(&event.after, &r.events.states[&(family.clone(), dest)]);
                    if event.merged {
                        assert!(
                            run.audit
                                .merges
                                .contains(&(event.parent, event.actor, dest))
                        );
                        verified += 1;
                    } else {
                        assert_eq!(
                            run.audit.nodes[&dest].parent.as_ref().unwrap().0,
                            event.parent
                        );
                    }
                }
            }
            self.unchecked = self.merges.abs_diff(verified);
            assert_eq!(r.events.checked, r.events.edges.len());
            assert_eq!(
                r.events.validation.values().sum::<usize>(),
                r.events.checked
            );
        }
    }
    fn work(&self, whole: bool, stop: &str) -> String {
        let mut f = Fields::from([("roots", self.roots.to_string()), ("stop", q(stop))]);
        if whole {
            f.extend(
                [
                    ("states", self.states),
                    ("combinations", self.structural),
                    ("frontier", self.frontier),
                    ("seed_assignments", self.seeds),
                    ("typed", self.typed),
                    ("total", self.structural + self.seeds + self.typed),
                    ("merges", self.merges),
                ]
                .map(|(k, n)| (k, n.to_string())),
            );
        } else {
            f.insert("scope", q("admission"));
            f.insert("entries", array(self.entries.clone()));
            f.insert("actors", self.slots.to_string());
            f.insert("descriptors", self.descriptors.to_string());
        }
        object(&f)
    }
}
pub(super) fn project(
    id: &str,
    p: &Assessment<'_>,
    second: &Assessment<'_>,
    repeatable: bool,
    fields: &mut Fields,
    raw: &mut String,
) {
    let before = EXPLORES.get();
    let mut audit = Audit::new();
    let repeatable = repeatable
        && p.warnings == second.warnings
        && p.status == second.status
        && p.not_checked == second.not_checked;
    assert!(repeatable, "{id}");
    if let Some(r) = &p.operational {
        audit.check(r, second.operational.as_ref().unwrap());
        if r.directions.edition.actors() {
            let (ledger, suffix) = super::accounting::check(id, r);
            audit.suffix += suffix;
            writeln!(raw, "ledger={ledger}").unwrap();
        }
    } else {
        assert!(second.operational.is_none());
        for (entry, run) in &p.runs {
            let base = (audit.roots, audit.slots);
            audit.run(run, &second.runs[entry], false);
            audit.entry(entry, 0, base);
        }
        audit.balanced &= audit.descriptors == 0;
    }
    let stop = if p.outcomes.values().any(|o| {
        o.reasons
            .iter()
            .any(|reason| matches!(reason, Reason::ProofBudget("max_states", ..)))
    }) {
        "max_states"
    } else if audit.roots == 0 && !audit.entries.is_empty() {
        "admission"
    } else if id == "bounds.solver"
        && p.outcomes
            .values()
            .any(|o| o.reasons.contains(&Reason::MissingEvidence("solver")))
    {
        "absent"
    } else {
        "complete"
    };
    fields.insert(
        "work",
        audit.work(
            id.starts_with("bounds.work_")
                || matches!(id, "bounds.solver" | "controls.step_direct_omit"),
            stop,
        ),
    );
    fields.insert(
        "replay",
        object(&Fields::from([
            ("checked_roots", audit.roots.to_string()),
            ("descriptor_balance", audit.balanced.to_string()),
            ("conservation", audit.conserved.to_string()),
            ("charged_suffix", audit.suffix.to_string()),
            ("unchecked_merges", audit.unchecked.to_string()),
            ("unvalidated_hits", audit.unvalidated.to_string()),
            ("repeatable", repeatable.to_string()),
            ("recharged", audit.recharged.to_string()),
        ])),
    );
    writeln!(raw, "replay {audit:?}").unwrap();
    if matches!(id, "actors.cold" | "actors.reverse" | "actors.refreshed") {
        let r = p.operational.as_ref().unwrap();
        discovery(p, r, fields);
        assert!(!std::ptr::eq(p.input, second.input));
    }
    assert_eq!(before, EXPLORES.get());
}

fn discovery(p: &Assessment<'_>, r: &Report, fields: &mut Fields) {
    let mut selections = r
        .directions
        .policies
        .iter()
        .filter(|(f, _)| f.0 == f.1)
        .map(|(_, table)| {
            let actor = &table.actors[0];
            let site = actor
                .steps
                .iter()
                .find(|s| s.transaction.is_some())
                .unwrap();
            let level = match site.isolation {
                IsolationLevel::Serializable => "serializable",
                IsolationLevel::ReadCommitted => "read_committed",
                _ => unreachable!(),
            };
            (site.call.site.1, array([q(&name(&actor.flow)), q(level)]))
        })
        .collect::<Vec<_>>();
    selections.sort();
    fields.insert("policies", array(selections.into_iter().map(|(_, s)| s)));
    fields.insert(
        "warning",
        site(
            &p.input
                .facts
                .warnings
                .iter()
                .find(|w| w.code == "W_INACTIVE_GATE")
                .unwrap()
                .primary,
        ),
    );
}
