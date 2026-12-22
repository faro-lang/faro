//! Bidirectional joins over the original checked execution. No path replay here.
use super::{
    Assessment, Claim, Family, Presence, ProofOptions, Report, RequestError, Review, Status,
    Trigger,
};
use crate::candidate::{
    calls::bounds,
    claims::inventory,
    destination::Context,
    evidence::{Outcome, Reason, Run, Warning},
    graph::Index,
    identity::{File, Mark},
    operational::{
        limits,
        report::{Bindings, Origin},
    },
};
use std::collections::{BTreeMap, BTreeSet};

/// Uniform internal evidence failure, without any part of the unverified report.
pub(in crate::candidate) const INVALID_EVIDENCE: RequestError = RequestError {
    code: "E_INVALID_EVIDENCE",
    message: "The assessment evidence could not be verified.",
};

fn require(valid: bool) -> Result<(), RequestError> {
    valid.then_some(()).ok_or(INVALID_EVIDENCE)
}

/// Counts for a directed family. Keep unvisited nodes distinct from explored nodes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Work {
    pub roots: usize,
    pub visited: usize,
    pub pending: usize,
    pub merges: usize,
    pub occurrences: usize,
    pub capped: bool,
    pub stopped: bool,
}

fn audit(family: &Family, run: &Run, retained: &[usize]) -> Result<Work, RequestError> {
    let audit = &run.audit;
    require(audit.hits.len() == run.traces.len())?;
    require(
        audit.occurrences.len() == audit.occurrence_ids.len()
            && audit.occurrences.len() == audit.predicates.len(),
    )?;
    require(
        audit.witnesses.len() == audit.validated.len() && audit.witnesses.len() == retained.len(),
    )?;
    let mut next = 0;
    for (((expected, code, exit), (original, trace, terminal)), &index) in
        audit.validated.iter().zip(&audit.witnesses).zip(retained)
    {
        let event = *exit || original.invariant.is_none() && original.obligation.is_none();
        require(
            expected == original
                && *code == trace.code
                && *exit == terminal.is_some()
                && audit.prefix_matches(original, trace, event)
                && original
                    .event
                    .as_ref()
                    .is_none_or(|id| &id.family == family && id.node == original.node),
        )?;
        let hit = audit.hits.get(index).ok_or(INVALID_EVIDENCE)?;
        require(index <= next && hit.invariant == original.invariant)?;
        if index == next {
            let mut selected = original.clone();
            // The chosen hit alone acquires a destination after discovery.
            if *exit {
                selected.node = hit.node;
                selected.predecessor = Some(original.node);
            }
            require(hit == &selected && run.traces.get(index) == Some(trace))?;
            next += 1;
        }
    }
    require(next == audit.hits.len())?;
    let visited = audit.nodes.values().filter(|n| n.visited).count();
    Ok(Work {
        roots: audit.roots.len(),
        visited,
        pending: audit.nodes.len() - visited,
        merges: audit.merges.len(),
        occurrences: retained.len(),
        capped: audit.capped,
        stopped: audit.stopped,
    })
}

fn runtime_owner(claim: &Claim, family: &Family, invariant: Option<&str>) -> bool {
    match claim {
        Claim::Invariant(entry, id) => {
            entry == &family.0 && Some(id.kernel_key().as_str()) == invariant
        }
        Claim::Safety(entry) => entry == &family.0 && invariant.is_none(),
        _ => false,
    }
}

fn origins(report: &Report, bindings: &Bindings) -> Result<(), RequestError> {
    let mut sites = BTreeSet::new();
    let mut hits = BTreeSet::new();
    let mut terminals = BTreeSet::new();
    let mut total = 0;
    for (claim, outcome) in &report.results {
        for (ordinal, witness) in outcome.witnesses.iter().enumerate() {
            total += 1;
            let (origin, recorded) = bindings
                .witnesses
                .get(&(claim.clone(), ordinal))
                .ok_or(INVALID_EVIDENCE)?;
            require(recorded == witness)?;
            match origin {
                Origin::Static => {
                    require(matches!(claim, Claim::Escalation(_)) && witness.runtime.is_none())?;
                }
                Origin::Site { index, at } => {
                    let (site, n) = report.hit_sites.get(*index).ok_or(INVALID_EVIDENCE)?;
                    require(
                        sites.insert(*index)
                            && *n == ordinal
                            && at.as_ref() == site
                            && witness.primary == site.mark
                            && witness.runtime == site.node,
                    )?;
                }
                Origin::Hit {
                    family,
                    index,
                    observed,
                    terminal,
                } => {
                    let key = (family.clone(), *index);
                    let run = report.runs.get(family).ok_or(INVALID_EVIDENCE)?;
                    let hit = run.audit.hits.get(*index).ok_or(INVALID_EVIDENCE)?;
                    require(
                        hits.insert(key.clone())
                            && observed.as_ref() == hit
                            && runtime_owner(claim, family, hit.invariant.as_deref())
                            && witness.runtime == Some(*index)
                            && run
                                .traces
                                .get(*index)
                                .is_some_and(|trace| trace.code == witness.code)
                            && report.events.terminals.get(&key) == terminal.as_ref(),
                    )?;
                    if let Some(position) = terminal {
                        let edge = report.events.edges.get(*position).ok_or(INVALID_EVIDENCE)?;
                        require(
                            terminals.insert(key)
                                && edge.id.is_some()
                                && edge.id == hit.event
                                && &edge.family == family
                                && Some(edge.parent) == hit.predecessor
                                && hit.node == edge.destination.unwrap_or(edge.parent),
                        )?;
                    } else {
                        require(hit.predecessor.is_none())?;
                    }
                }
            }
        }
    }
    for (key, claim) in &bindings.unavailable {
        let (family, index) = key;
        let hit = report
            .runs
            .get(family)
            .and_then(|r| r.audit.hits.get(*index))
            .ok_or(INVALID_EVIDENCE)?;
        require(
            hits.insert(key.clone())
                && runtime_owner(claim, family, hit.invariant.as_deref())
                && report
                    .results
                    .get(claim)
                    .is_some_and(|o| o.reasons.contains(&Reason::MissingEvidence("origin"))),
        )?;
        if report.events.terminals.contains_key(key) {
            terminals.insert(key.clone());
        }
    }
    require(
        total == bindings.witnesses.len()
            && sites.len() == report.hit_sites.len()
            && hits.len()
                == report
                    .runs
                    .values()
                    .map(|run| run.audit.hits.len())
                    .sum::<usize>()
            && terminals.len() == report.events.terminals.len(),
    )
}

fn position(m: &Mark) -> (std::sync::Arc<str>, usize, usize) {
    let loc = &m.location;
    (loc.path.clone(), loc.span.start, loc.span.end)
}

fn warnings(raw: &Assessment<'_>, report: &Report) -> Result<(), RequestError> {
    let mut expected = BTreeSet::new();
    if raw.outcomes.is_empty() {
        expected.insert(Warning {
            reason: Reason::NoClaims,
            claim: None,
            owner: None,
            site: None,
            related: vec![],
            code: "W_UNKNOWN_VERDICT",
        });
    }
    let mut reasons = BTreeMap::<_, BTreeSet<_>>::new();
    for (claim, origin, reason) in &report.omissions {
        require(
            !matches!(reason, Reason::NoClaims | Reason::Vacuity(_))
                && report
                    .results
                    .get(claim)
                    .is_some_and(|o| o.reasons.contains(reason)),
        )?;
        reasons.entry(claim).or_default().insert(reason.clone());
        if report.selected.contains(claim) {
            expected.insert(Warning {
                claim: Some(claim.clone()),
                reason: reason.clone(),
                owner: Some(
                    origin
                        .subject
                        .as_ref()
                        .unwrap_or_else(|| claim.operation())
                        .clone(),
                ),
                site: Some(position(&origin.mark)),
                related: origin.related.iter().map(position).collect(),
                code: "W_UNKNOWN_VERDICT",
            });
        }
    }
    for (claim, o) in &report.results {
        require(reasons.remove(claim).unwrap_or_default() == o.reasons)?;
    }
    require(expected == raw.warnings && reasons.is_empty())
}

fn aggregate(raw: &Assessment<'_>, report: &Report) -> Result<Presence, RequestError> {
    let mut presence = Presence {
        violations: false,
        unknowns: raw.outcomes.is_empty(),
    };
    for (claim, outcome) in &raw.outcomes {
        require(
            report.results.get(claim) == Some(outcome)
                && outcome.trigger != Trigger::Skipped
                && outcome.status
                    == Outcome::finish(
                        outcome.trigger,
                        outcome.witnesses.clone(),
                        outcome.reasons.clone(),
                    )
                    .status,
        )?;
        presence.violations |= !outcome.witnesses.is_empty();
        presence.unknowns |= !outcome.reasons.is_empty();
    }
    let verdict = if presence.violations {
        Status::Violated
    } else if presence.unknowns {
        Status::Unknown
    } else {
        Status::Proved
    };
    require(raw.status == verdict)?;
    warnings(raw, report)?;
    Ok(presence)
}

fn coverage(
    raw: &Assessment<'_>,
    report: &Report,
    bindings: &Bindings,
) -> Result<BTreeMap<Family, Work>, RequestError> {
    let mut work = BTreeMap::new();
    require(
        report.directions.caps == limits::CAPS && report.runs.len() == bindings.occurrences.len(),
    )?;
    for (family, run) in &report.runs {
        let retained = bindings.occurrences.get(family).ok_or(INVALID_EVIDENCE)?;
        let observed = audit(family, run, retained)?;
        require(
            report
                .directions
                .entries
                .get(&family.0)
                .is_some_and(|d| d.planned.contains(&family.1))
                && report.directions.policies.contains_key(family)
                && report
                    .directions
                    .roots
                    .get(family)
                    .is_some_and(|roots| roots.len() == observed.roots),
        )?;
        work.insert(family.clone(), observed);
    }
    let available = raw
        .input
        .facts
        .actors
        .keys()
        .cloned()
        .collect::<BTreeSet<_>>();
    for (entry, d) in &report.directions.entries {
        let selected = d.selected.iter().cloned().collect::<BTreeSet<_>>();
        let mut explored = BTreeSet::new();
        let mut states = 0;
        for (family, run) in &report.runs {
            if &family.0 != entry {
                continue;
            }
            if run.explored.contains(&family.1) {
                explored.insert(family.1.clone());
            }
            states += run.audit.nodes.len();
        }
        let ledger = report.ledgers.get(entry).ok_or(INVALID_EVIDENCE)?;
        require(
            d.available == available
                && d.selected.first() == Some(entry)
                && selected.len() == d.selected.len()
                && d.eligible.is_subset(&selected)
                && d.planned.is_subset(&selected)
                && d.excluded == &available - &selected
                && d.explored == explored
                && d.omitted == &selected - &explored
                && ledger.states == states,
        )?;
    }
    for ledger in report.ledgers.values() {
        require(
            ledger.limit == raw.effective.max_states
                && ledger.states <= ledger.limit
                && ledger.remaining <= limits::QUERIES
                && ledger.recharged == 0,
        )?;
        for suffix in &ledger.denied {
            let segment = ledger
                .segments
                .get(suffix.segment)
                .ok_or(INVALID_EVIDENCE)?;
            require(
                suffix.position.last().is_some_and(|n| *n < suffix.end)
                    && segment
                        .start
                        .iter()
                        .zip(&segment.finish)
                        .zip(&suffix.at)
                        .all(|((start, end), n)| start <= n && n <= end),
            )?;
        }
    }
    Ok(work)
}

fn exit_sites(raw: &Assessment<'_>) -> Result<BTreeMap<Claim, Mark>, RequestError> {
    let mut exits = BTreeMap::new();
    let input = raw.input;
    let files = File::all(&input.graph.catalog);
    let ctx = Context::new(
        Index::new(&input.graph.source, &files),
        &input.lowered.expansion,
    );
    for claim in &raw.inventory.requested {
        if let Claim::Return(entry, offset) = claim {
            let mut matching = bounds::exits(&ctx, entry)
                .into_iter()
                .filter(|exit| exit.mark.location.span.start == *offset);
            let site = matching.next().ok_or(INVALID_EVIDENCE)?;
            require(matching.next().is_none())?;
            exits.insert(claim.clone(), site.mark);
        }
    }
    Ok(exits)
}

/// Check every source of result evidence against its independent consumer.
///
/// # Errors
/// A broken join, mismatched request or unsupported claim of completion is invalid.
pub(in crate::candidate) fn reconcile(
    raw: &Assessment<'_>,
    report: &Report,
    focus: Option<&BTreeSet<Claim>>,
    options: ProofOptions,
) -> Result<Review, RequestError> {
    let bindings = report.bindings.as_ref().ok_or(INVALID_EVIDENCE)?;
    let expected = focus.unwrap_or(&raw.inventory.requested);
    let effective = ProofOptions {
        max_trace_steps: usize::MAX,
        exhaustive_reachability: true,
        validate_bindings: false,
        ..options
    };
    require(
        raw.operational_grants.is_some()
            && raw.runs.is_empty()
            && report.directions.edition.effects()
            && report.events.rejection().is_none()
            && raw.requested == options
            && raw.effective == effective
            && raw.inventory == inventory(raw.input)
            && expected.is_subset(&raw.inventory.requested)
            && report.selected == *expected
            && raw.not_checked == &raw.inventory.requested - expected
            && raw.outcomes.keys().eq(expected.iter()),
    )?;
    origins(report, bindings)?;
    let mut checks = BTreeMap::<_, Vec<_>>::new();
    for (i, (claim, ..)) in report.checks.iter().enumerate() {
        require(
            report
                .results
                .get(claim)
                .is_some_and(|o| o.trigger == Trigger::Reached),
        )?;
        checks.entry(claim.clone()).or_default().push(i);
    }
    Ok(Review {
        exits: exit_sites(raw)?,
        presence: aggregate(raw, report)?,
        work: coverage(raw, report, bindings)?,
        checks,
        advisories: BTreeMap::new(),
        enumeration: BTreeMap::new(),
    })
}
