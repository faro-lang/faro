//! Aggregate from the raw proof and reconstruct only independently visible facts.
use super::{
    Access, Assessment, CheckedModel, Claim, ClaimRequest, Configuration, Coverage, DeclId,
    Diagnostic, Identity, Inspection, Limitation, Search, Site, Step, Verdict, Witness,
    settings::operands,
};
use crate::candidate::{
    claims::{self, Claim as Check, Guarantee},
    evidence::{self, Reason, Status, Trigger, Vacuity},
    identity::Mark,
};
use crate::check::e3::explore::StepProvenance as Cause;
use std::collections::BTreeSet;

impl From<Status> for Verdict {
    fn from(s: Status) -> Self {
        match s {
            Status::Proved => Self::Proved,
            Status::Violated => Self::Violated,
            Status::Unknown => Self::Unknown,
        }
    }
}
/// Stable category for comparison and proof projections.
pub(in crate::candidate) const fn kind(c: &Check) -> &'static str {
    match c {
        Check::Requirement(_, Guarantee::Delivery) => "delivery",
        Check::Requirement(_, Guarantee::Fifo) => "fifo",
        Check::Requirement(_, Guarantee::Idempotence) => "idempotence",
        Check::Requirement(_, Guarantee::ReplayWindow) => "replay_window",
        Check::Safety(_) => "safety",
        Check::Escalation(_) => "escalation",
        Check::Invariant(..) => "invariant",
        Check::Call(_) => "call",
        Check::Return(..) => "return",
        Check::Realizability(_) => "realizability",
    }
}
pub(super) const fn limitation(reason: &Reason, full: bool) -> Limitation {
    let (category, dimension, bounds) = match reason {
        Reason::MissingEvidence(d) => ("missing_evidence", Some(*d), None),
        Reason::Unsupported(d) => ("unsupported_semantics", Some(*d), None),
        Reason::ProofBudget(d, n, limit) => ("proof_budget", Some(*d), Some((*n, *limit))),
        Reason::NoClaims => ("no_claims", None, None),
        Reason::Vacuity(_) => ("vacuity", None, None),
    };
    Limitation {
        category,
        dimension: if full { dimension } else { None },
        bounds: if full { bounds } else { None },
    }
}

pub(super) fn step(
    a: &Access<'_>,
    raw: &evidence::Assessment<'_>,
    run: &evidence::Run,
    cause: Cause,
) -> Option<Step> {
    let model = run.admission.as_ref().ok()?;
    let flow = |i| {
        model
            .flows
            .get(i)
            .map(|f: &crate::check::e3::model::CompiledFlow| &f.fqn)
    };
    let port = |i| {
        model
            .ports
            .get(i)
            .map(|p: &crate::check::e3::model::PortDef| &p.fqn)
    };
    let mut keys = vec![];
    let mut counter = None;
    let mut attempted = None;
    let kind = match cause {
        Cause::Deadlock if a.full() => "deadlock",
        Cause::Deadlock => return None,
        Cause::FlowCrash { flow_idx } => {
            keys.push(flow(flow_idx)?);
            "crash"
        }
        Cause::FlowPort { flow_idx, port_idx } => {
            keys.extend([flow(flow_idx)?, port(port_idx)?]);
            "port"
        }
        Cause::Counter {
            flow_idx,
            port_idx,
            machine_idx,
            counter_idx,
            attempted: n,
        } => {
            let m = model.machines.get(machine_idx)?;
            keys.extend([flow(flow_idx)?, port(port_idx)?, &m.fqn]);
            counter = Some(
                raw.input
                    .graph
                    .source
                    .table
                    .member(raw.reverse.get(&m.fqn)?, &m.counters.get(counter_idx)?.name)?,
            );
            if a.full() {
                attempted = Some(n);
            }
            "counter"
        }
        Cause::Source => {
            keys.push(&model.source.as_ref()?.fqn);
            "source"
        }
        Cause::Timer { machine_idx } => {
            keys.push(&model.machines.get(machine_idx)?.fqn);
            "timer"
        }
    };
    let mut owners = vec![];
    for key in keys {
        let id = *raw.reverse.get(key)?;
        if !a.visible(&raw.input.graph.source.table, id) {
            return None;
        }
        owners.push(id.into());
    }
    if let Some(id) = counter {
        if !a.visible(&raw.input.graph.source.table, id) {
            return None;
        }
        owners.push(id.into());
    }
    Some(Step {
        kind,
        owners,
        attempted,
        machines: vec![],
    })
}
/// Check the model owner before detaching an operational evidence mark.
#[cfg(test)]
pub(super) fn mark_site(a: &Access<'_>, model: &CheckedModel, mark: &Mark) -> Option<Site> {
    let at = &mark.location;
    if !a.evidence_site(model, &at.path, at.span.start, at.span.end) {
        return None;
    }
    a.site(&mark.location, &mark.ns)
}

fn witness(
    a: &Access<'_>,
    raw: &evidence::Assessment<'_>,
    claim: &Check,
    w: &evidence::Witness,
) -> Witness {
    #[cfg(test)]
    let site = |m: &Mark| mark_site(a, raw.input, m);
    #[cfg(not(test))]
    let site = |m: &Mark| a.site(&m.location, &m.ns);
    let primary = site(&w.primary);
    let related = w.related.iter().filter_map(site).collect::<Vec<_>>();
    let mut restricted = primary.is_none() || related.len() != w.related.len();
    let mut trace = vec![];
    // Operational witness ordinals are checked against directed families.
    // A site node is never an index into a reference trace.
    #[cfg(test)]
    let runtime = w.runtime.filter(|_| raw.review.is_none());
    #[cfg(not(test))]
    let runtime = w.runtime;
    if let Some(index) = runtime {
        if let Some(run) = claim.entry().and_then(|id| raw.runs.get(id))
            && let Some(hit) = run.audit.hits.get(index)
            && let Some(runtime) = run.traces.get(index).filter(|t| t.code == w.code)
        {
            for (position, cause) in hit.provenance.iter().enumerate() {
                if let Some(mut s) = step(a, raw, run, *cause) {
                    if a.full()
                        && let Some(snapshot) = runtime
                            .steps
                            .get(position)
                            .and_then(|step| step.snapshot.as_ref())
                    {
                        for state in &snapshot.machines {
                            if let Some(id) = raw.reverse.get(&state.fqn) {
                                s.machines.push(super::MachineState {
                                    machine: (*id).into(),
                                    state: state.state.clone(),
                                    counters: state.counters.clone(),
                                });
                            }
                        }
                    }
                    trace.push(s);
                } else {
                    restricted = true;
                }
            }
        } else {
            restricted = true;
        }
    }
    Witness {
        code: w.code,
        primary,
        related,
        trace,
        restricted,
    }
}

fn claim(
    a: &Access<'_>,
    model: &CheckedModel,
    proof: Option<&Assessment<'_>>,
    c: &Check,
    out: &mut Inspection,
) {
    let table = &model.graph.source.table;
    let raw = proof.map(|p| &p.raw);
    let outcome = raw.and_then(|r| r.outcomes.get(c));
    if !(a.selected(c.operation()) || c.entry().is_some_and(|id| a.selected(id)))
        || !a.visible(table, c.operation())
        || c.entry().is_some_and(|id| !a.visible(table, id))
    {
        out.restricted |= outcome.is_some();
        return;
    }
    let mark = table.mark(c.operation());
    let location = outcome
        .and_then(|o| o.contract.as_ref().map(|contract| &contract.site))
        .or(mark.as_ref());
    #[cfg(test)]
    let location = raw
        .and_then(|r| r.review.as_ref())
        .and_then(|review| review.exits.get(c))
        .or(location);
    #[cfg(test)]
    let site = location.and_then(|m| mark_site(a, model, m));
    #[cfg(not(test))]
    let site = location.and_then(|m| a.site(&m.location, &m.ns));
    let trigger = match raw.and_then(|r| r.trigger(c)) {
        Some(Trigger::Reached) => "reached",
        Some(Trigger::Unreachable) => "unreachable",
        Some(Trigger::Undetermined) => "undetermined",
        _ => "not checked",
    };
    let vacuity = raw.and_then(|r| r.vacuity.get(c)).map(|probe| match probe {
        Vacuity::NoMutants => "no mutants",
        Vacuity::Killed(_) => "killed",
        Vacuity::Unavailable => "unavailable",
        Vacuity::Survived => "survived",
    });
    #[cfg(test)]
    let vacuity = if raw.is_some_and(|r| r.operational_grants.is_some()) && !a.full() {
        None
    } else {
        vacuity
    };
    let mut witnesses = vec![];
    let mut reasons = BTreeSet::new();
    if let (Some(raw), Some(o)) = (raw, outcome) {
        for w in &o.witnesses {
            let row = witness(a, raw, c, w);
            out.restricted |= row.restricted;
            #[cfg(test)]
            if a.operational() && !a.full() && row.primary.is_none() {
                super::operations::paths::context(out, row.related);
                continue;
            }
            if a.full() || !witnesses.contains(&row) {
                witnesses.push(row);
            }
        }
        reasons.extend(o.reasons.iter().map(|r| limitation(r, a.full())));
    }
    out.details.claims.push(Claim {
        kind: kind(c),
        owner: c.operation().into(),
        entry: c.entry().map(Into::into),
        site,
        verdict: outcome.map(|o| o.status.into()),
        trigger,
        reasons: reasons.into_iter().collect(),
        witnesses,
        vacuity,
    });
}

pub(super) fn search(raw: &evidence::Assessment<'_>, run: &evidence::Run) -> Option<Search> {
    let model = run.admission.as_ref().ok()?;
    let audit = &run.audit;
    let mut initial = vec![];
    for root in &audit.roots {
        let node = audit.nodes.get(root)?;
        let mut machines = vec![];
        for (m, values) in model.machines.iter().zip(&node.machines) {
            let states = values
                .iter()
                .map(|n| m.states.get(usize::from(*n)).cloned())
                .collect::<Option<Vec<_>>>()?;
            machines.push((Identity::from(*raw.reverse.get(&m.fqn)?), states));
        }
        initial.push(machines);
    }
    Some(Search {
        roots: audit.roots.len(),
        visited: audit.nodes.values().filter(|n| n.visited).count(),
        frontier: audit.frontier,
        depth: audit
            .nodes
            .values()
            .map(|n| n.depth)
            .max()
            .unwrap_or_default(),
        initial,
        capped: audit.capped,
        stopped: audit.stopped,
    })
}

fn coverage(a: &Access<'_>, raw: &evidence::Assessment<'_>, out: &mut Inspection) {
    #[cfg(test)]
    if let Some(review) = &raw.review {
        super::operations::coverage(a, raw, review, out);
        return;
    }
    let table = &raw.input.graph.source.table;
    for (entry, run) in &raw.runs {
        if !a.selected(entry) || !a.visible(table, entry) {
            continue;
        }
        let mut hidden = false;
        let mut group = |ids: &BTreeSet<DeclId>| operands(a, table, ids, &mut hidden);
        out.details.coverage.push(Coverage {
            entry: entry.into(),
            available: group(&run.available),
            selected: group(&run.selected),
            explored: group(&run.explored),
            omitted: group(&run.omitted),
            seeds: run
                .peer_seeds
                .iter()
                .filter(|(id, _)| a.visible(table, id))
                .map(|(id, seed)| (id.into(), format!("{seed:?}")))
                .collect(),
            search: if a.full() { search(raw, run) } else { None },
        });
        out.restricted |= hidden;
    }
}

pub(super) fn site(
    a: &Access<'_>,
    m: &CheckedModel,
    (path, start, end): &(std::sync::Arc<str>, usize, usize),
) -> Option<Site> {
    let input = m.graph.catalog.0.files.get(path.as_ref())?;
    let doc = m.graph.catalog.1.get(path.as_ref())?;
    #[cfg(test)]
    if !a.evidence_site(m, path, *start, *end) {
        return None;
    }
    if !a.file(&doc.namespace.segments, path) {
        return None;
    }
    Some(Site {
        path: path.to_string(),
        start: *start,
        end: *end,
        utf16: input.utf16(faro_syntax::diag::Span::new(*start, *end)),
    })
}
fn warnings(a: &Access<'_>, raw: &evidence::Assessment<'_>, out: &mut Inspection) {
    let table = &raw.input.graph.source.table;
    let mut rows = vec![];
    for w in &raw.warnings {
        if w.owner
            .as_ref()
            .is_some_and(|id| !a.selected(id) || !a.visible(table, id))
            || w.claim.as_ref().is_some_and(|c| {
                !a.visible(table, c.operation())
                    || c.entry().is_some_and(|id| !a.visible(table, id))
            })
        {
            out.restricted = true;
            continue;
        }
        let primary = w.site.as_ref().and_then(|s| site(a, raw.input, s));
        let related = w
            .related
            .iter()
            .filter_map(|s| site(a, raw.input, s))
            .collect::<Vec<_>>();
        let restricted =
            (primary.is_none() && w.site.is_some()) || related.len() != w.related.len();
        out.restricted |= restricted;
        #[cfg(test)]
        if a.operational() && !a.full() && primary.is_none() && w.site.is_some() {
            // Only the aggregate category survives. An authorized relative
            // of a hidden warning cannot take ownership of its code.
            super::operations::paths::context(out, related);
            continue;
        }
        let reason = limitation(&w.reason, a.full());
        let message = if matches!(w.reason, Reason::NoClaims) {
            "no_claims. Select or enforce a claim.".to_owned()
        } else {
            reason.dimension.map_or_else(
                || reason.category.into(),
                |d| format!("{} ({d})", reason.category),
            )
        };
        rows.push(Diagnostic {
            code: w.code,
            message,
            primary,
            related,
            restricted,
            producers: vec![],
        });
    }
    if !a.full() {
        rows.sort_by(|x, y| {
            (&x.message, &x.primary, &x.related).cmp(&(&y.message, &y.primary, &y.related))
        });
        rows.dedup();
    }
    out.details.diagnostics.extend(rows);
    #[cfg(test)]
    if let Some(review) = &raw.review {
        super::operations::advisories(a, raw, review, out);
    }
}

/// Preserve proof scope and aggregate on a separate impact inspection.
pub(super) fn summary(
    a: &Access<'_>,
    model: &CheckedModel,
    p: &Assessment<'_>,
    out: &mut Inspection,
) {
    let raw = &p.raw;
    out.proof = match p.request {
        ClaimRequest::All => "all",
        ClaimRequest::Targets(_) => "targets",
        ClaimRequest::Claims(_) => "claims",
    };
    let table = &model.graph.source.table;
    for id in &p.targets {
        if a.selected(id)
            && a.visible(table, id)
            && (!matches!(a.selection, super::Selection::Changes)
                || p.update.is_none_or(|u| u.allows(a, model, id)))
        {
            out.targets.push(id.into());
        } else {
            out.restricted = true;
        }
    }
    out.verdict = Some(raw.status.into());
    out.presence.violations = raw.status == Status::Violated;
    let categories = raw
        .warnings
        .iter()
        .filter(|w| !matches!(w.reason, Reason::Vacuity(_)))
        .map(|w| limitation(&w.reason, false).category)
        .collect::<BTreeSet<_>>();
    out.presence.unknowns = !categories.is_empty();
    out.reasons = categories.into_iter().collect();
    #[cfg(test)]
    if let Some(review) = &raw.review {
        out.presence = review.presence;
    }
}

/// Retain the complete outcome before projecting individual claims.
pub(super) fn project(
    a: &Access<'_>,
    model: &CheckedModel,
    proof: Option<&Assessment<'_>>,
    out: &mut Inspection,
) {
    let inventory;
    let all = if let Some(p) = proof {
        summary(a, model, p, out);
        let raw = &p.raw;
        if a.full() {
            out.details.configuration = Some(Configuration {
                requested: raw.requested,
                effective: raw.effective,
                solver: p.solver,
                kernel: p.inputs.versions().0,
                solver_version: p.inputs.versions().1.map(str::to_owned),
                inputs_complete: p.inputs.complete(),
            });
        }
        warnings(a, raw, out);
        coverage(a, raw, out);
        &raw.inventory
    } else {
        inventory = claims::inventory(model);
        &inventory
    };
    for c in &all.requested {
        claim(a, model, proof, c, out);
    }
    for (kind, items) in [
        ("unenforced", &all.unenforced),
        ("conformance", &all.conformance),
    ] {
        // Whether an invariant is enforced anywhere in the catalog is
        // itself a global fact. Do not reveal private enforcement by the
        // presence or absence of an "unenforced" entry.
        if kind == "unenforced" && !a.full() {
            continue;
        }
        for id in items {
            if a.selected(id) && a.visible(&model.graph.source.table, id) {
                out.details.claims.push(Claim {
                    kind,
                    owner: id.into(),
                    entry: None,
                    site: model
                        .graph
                        .source
                        .table
                        .mark(id)
                        .and_then(|m| a.site(&m.location, &m.ns)),
                    verdict: None,
                    trigger: "not checked",
                    reasons: vec![],
                    witnesses: vec![],
                    vacuity: None,
                });
            }
        }
    }
}
