//! Operational assessments are reconciled on the complete, private evidence.
//! Filtering and token charging happen only after these joins succeed.
pub(in crate::candidate) mod changes;
pub(in crate::candidate) mod claims;
pub(in crate::candidate) mod paths;

use super::{
    Access, Coverage, Diagnostic, Inspection, Presence, ProofOptions, RequestError, Search, proof,
    settings::operands,
};
use crate::candidate::{
    DeclId,
    claims::Claim,
    evidence::{Assessment, Status, Trigger, Vacuity},
    operational::report::{Family, Report},
};
use crate::check::e3::explore::operational::replay::hits::Resources;
use std::collections::{BTreeMap, BTreeSet};

/// A trigger advisory describes a completed parent proof, independent of mutation work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::candidate) enum Advisory {
    Unreachable,
    ConstantTrue,
}

/// Each proposal retains its original directed model and enumeration position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::candidate) struct Proposal {
    pub family: Family,
    pub ordinal: usize,
    pub label: String,
    pub disposition: Vacuity,
    pub plan: Option<&'static str>,
    pub reason: Reason,
    pub trial: Option<Box<Trial>>,
}

/// No mutant work was done for a skipped or unrequested invariant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::candidate) enum Enumeration {
    NotRequested,
    Skipped,
    Subsidiary,
    Requested {
        proposals: Vec<Proposal>,
        summary: Vacuity,
        designated: Vec<Proposal>,
        suite: Vacuity,
    },
}

/// The exact direction and family keys index the retained policies, seeds and audits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::candidate) struct Review {
    pub exits: BTreeMap<Claim, crate::candidate::identity::Mark>,
    pub presence: Presence,
    pub advisories: BTreeMap<Claim, Advisory>,
    pub enumeration: BTreeMap<Claim, Enumeration>,
    pub work: BTreeMap<Family, claims::Work>,
    pub checks: BTreeMap<Claim, Vec<usize>>,
}

/// Classify a complete proposal inventory. An unavailable enumeration cannot
/// establish the absence of proposals. Individual failures remain on each row.
pub(in crate::candidate) fn classify(complete: bool, proposals: &[Proposal]) -> Vacuity {
    if proposals.iter().any(|p| !p.admitted()) {
        return Vacuity::Unavailable;
    }
    if let Some(label) = proposals.iter().find_map(|p| match &p.disposition {
        Vacuity::Killed(label) => Some(label),
        _ => None,
    }) {
        return Vacuity::Killed(label.clone());
    }
    if !complete || proposals.iter().any(|p| p.disposition != Vacuity::Survived) {
        Vacuity::Unavailable
    } else if proposals.is_empty() {
        Vacuity::NoMutants
    } else {
        Vacuity::Survived
    }
}

use crate::{
    candidate::{
        Analysis,
        evidence::{Inputs, Outcome},
        inspection::{Assessment as Proof, Capability, ClaimRequest, Selection},
        operational::{
            limits::EntryLedger,
            mutation::{self, Intent, Plan, Rejection, Rule, Variant},
            overrides::Edit,
            replay::{self, Execution, PathCase, Script, Transcript},
        },
    },
    catalog::snapshot::Snapshot,
    check::e3::explore::operational::replay::hits::Point,
};
use claims::INVALID_EVIDENCE as INVALID;
use std::rc::Rc;

/// Exact snapshots and scripts from the host inventory, never the request.
pub(in crate::candidate) struct Automatic {
    pub source: Snapshot,
    pub skip: Snapshot,
    pub capture: Snapshot,
    pub control: Script,
    pub changed: Script,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::candidate) enum Reason {
    Unmapped,
    ParentBudget(&'static str, i128, i128),
    Incomplete,
    Ineligible,
    Precondition,
    NamedFailure,
    Completed,
    Rejected(Rejection),
}
impl Reason {
    const fn description(self) -> &'static str {
        match self {
            Self::Unmapped => "no authorized mapping",
            Self::ParentBudget(..) => "parent proof budget",
            Self::Incomplete => "incomplete proof",
            Self::Ineligible => "ineligible control",
            Self::Precondition => "precondition violation",
            Self::NamedFailure => "replayed invariant violation",
            Self::Completed => "completed reached invariant",
            Self::Rejected(_) => "inadmissible evidence",
        }
    }
}

/// Keep each proof's real search and each paid replay separate from parent costs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Work {
    model: Vec<u8>,
    pub variant: Rc<Variant>,
    pub outcomes: BTreeMap<Claim, Outcome>,
    pub ledgers: BTreeMap<DeclId, EntryLedger>,
    pub families: BTreeMap<Family, claims::Work>,
    pub builds: usize,
}
impl Work {
    fn capture(raw: &Assessment<'_>) -> Result<Self, Rejection> {
        let trace = mutation::trace(raw)?;
        let report = raw.operational.as_ref().ok_or(Rejection::Context)?;
        let review = raw.review.as_ref().ok_or(Rejection::Context)?;
        if !raw.vacuity.is_empty()
            || !trace.variant.subsidiary()
            || review
                .enumeration
                .values()
                .any(|e| !matches!(e, Enumeration::NotRequested | Enumeration::Subsidiary))
        {
            return Err(Rejection::Context);
        }
        let run = report
            .runs
            .values()
            .next()
            .filter(|_| report.runs.len() == 1)
            .ok_or(Rejection::Site)?;
        let model = mutation::delta::model_bytes(
            run.admission.as_ref().map_err(|_| Rejection::Compilation)?,
        )?;
        Ok(Self {
            model,
            variant: trace.variant.clone(),
            outcomes: raw.outcomes.clone(),
            ledgers: report.ledgers.clone(),
            families: review.work.clone(),
            builds: trace.attempts.len(),
        })
    }
}

/// A verified local terminal belongs to exactly one execution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Terminal {
    pub record: Rc<Transcript>,
    pub point: Point,
}
/// Private evidence for one operation. A denied call has work but no terminal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Trial {
    pub plan: Plan,
    pub original: Work,
    pub candidate: Work,
    pub before: Terminal,
    pub after: Option<Terminal>,
    pub control_replay: Work,
    pub candidate_replay: Work,
}

fn path<'a>(
    input: &'a Analysis,
    parent: &Proof<'_>,
    script: Script,
) -> Result<Execution<'a>, Rejection> {
    let v = &mutation::trace(&parent.raw)?.variant;
    let bound = PathCase::bind(&v.grants, v, script)?;
    let run = replay::check(input, v, &bound)?;
    if !run.same_parent(parent) || !Rc::ptr_eq(&run.record.variant, v) {
        return Err(Rejection::Context);
    }
    Ok(run)
}

impl Trial {
    /// Check the full typed operand and both independently replayed parents.
    ///
    /// # Errors
    /// Missing, stale, filtered or mismatched evidence cannot receive a disposition.
    pub(in crate::candidate) fn verify(
        original: (&Analysis, &Proof<'_>, Script),
        candidate: (&Analysis, &Proof<'_>, Option<Script>),
        grants: Option<&super::Grants>,
    ) -> Result<(Self, Option<(Inspection, Inspection)>), Rejection> {
        let (source, old, control) = original;
        let (edited, new, spec) = candidate;
        let plan = Plan::joined(&old.raw, &new.raw)?;
        let first = path(source, old, control)?;
        let (site, rule, _) = plan.target();
        if first.record.target != site.claim {
            return Err(Rejection::Site);
        }
        let original = Work::capture(&old.raw)?;
        let candidate = Work::capture(&new.raw)?;
        let control_replay = Work::capture(&first.proof.raw)?;
        let project = |run: &Execution<'_>| {
            grants
                .map(|g| paths::replay(run, g, &Selection::All).map_err(|_| Rejection::Authority))
                .transpose()
        };
        let base = project(&first)?;
        let before = Terminal {
            record: first.record,
            point: first.terminal,
        };
        let (after, candidate_replay, view) = if rule == Rule::Source(Edit::Skip) {
            if spec.is_some() {
                return Err(Rejection::Operand);
            }
            let initial = crate::check::e3::explore::operational::replay::Expected {
                resources: Resources::default(),
                machines: vec![("Free", vec![0])],
                open: vec![],
                source: None,
            };
            let denied = replay::requires_held(edited, &candidate.variant, &initial)?;
            if !Execution::same_observations(&denied, new) {
                return Err(Rejection::Context);
            }
            let view = grants
                .map(|g| {
                    new.projected(g, &Selection::All)
                        .map_err(|_| Rejection::Authority)
                })
                .transpose()?;
            (None, Work::capture(&denied.raw)?, view)
        } else {
            let last = path(edited, new, spec.ok_or(Rejection::Site)?)?;
            let work = Work::capture(&last.proof.raw)?;
            let view = project(&last)?;
            (
                Some(Terminal {
                    record: last.record,
                    point: last.terminal,
                }),
                work,
                view,
            )
        };
        let row = Self {
            plan,
            original,
            candidate,
            before,
            after,
            control_replay,
            candidate_replay,
        };
        row.judge()?;
        Ok((row, base.zip(view)))
    }

    /// Rejoin every disposition to the matched target, trigger and paid evidence.
    ///
    /// # Errors
    /// An inconsistent or substituted ledger is rejected before classification.
    pub(in crate::candidate) fn judge(&self) -> Result<(Vacuity, Reason), Rejection> {
        let (site, rule, name) = self.plan.target();
        let claim = &site.claim;
        let old = &self.original;
        let new = &self.candidate;
        if old != &self.control_replay
            || new != &self.candidate_replay
            || self.before.record.variant != old.variant
            || self.before.record.target != *claim
            || old.variant.requested != new.variant.requested
            || old.variant.effective != new.variant.effective
            || old.variant.grants != new.variant.grants
            || old.variant.request != new.variant.request
            || old.variant.lifted != new.variant.lifted
            || new.variant.mutation().as_ref() != Some(site)
            || old.variant.mutation().is_some()
        {
            return Err(Rejection::Context);
        }
        self.before.check(old)?;
        let original = old.outcomes.get(claim).ok_or(Rejection::Site)?;
        let target = new.outcomes.get(claim).ok_or(Rejection::Site)?;
        let Some(end) = &self.after else {
            if rule != Rule::Source(Edit::Skip)
                || target.status != Status::Proved
                || !new.outcomes.iter().any(|(c, o)| {
                    matches!(c,Claim::Call(step) if step.name()=="b")
                        && o.status == Status::Violated
                        && matches!(o.witnesses.as_slice(),[w] if w.code=="E_REQUIRES_VIOLATED")
                })
            {
                return Err(Rejection::Operand);
            }
            return Ok((Vacuity::Unavailable, Reason::Precondition));
        };
        end.check(new)?;
        if end.record.variant != new.variant
            || end.record.target != *claim
            || end.record.seed != self.before.record.seed
            || end.record.family != self.before.record.family
            || end.point.trigger != self.before.point.trigger
            || end.record == self.before.record
            || rule == Rule::Source(Edit::Skip)
        {
            return Err(Rejection::Context);
        }
        if !self.plan.eligible() {
            return Ok((Vacuity::Unavailable, Reason::Ineligible));
        }
        if original.status != Status::Proved
            || original.trigger != Trigger::Reached
            || !self.before.holds()?
        {
            return Err(Rejection::Context);
        }
        if target.trigger != Trigger::Reached
            || new
                .families
                .values()
                .any(|w| w.stopped || w.capped || w.pending > 0)
            || new.ledgers.values().any(|w| !w.denied.is_empty())
            || new
                .outcomes
                .values()
                .any(|o| o.status == Status::Unknown || !o.reasons.is_empty())
        {
            return Ok((Vacuity::Unavailable, Reason::Incomplete));
        }
        match (target.status, end.holds()?) {
            (Status::Violated, false)
                if target
                    .witnesses
                    .iter()
                    .any(|w| w.code == "E_INVARIANT_VIOLATED") =>
            {
                Ok((Vacuity::Killed(name.into()), Reason::NamedFailure))
            }
            (Status::Proved, true)
                if new.outcomes.values().all(|o| o.status == Status::Proved)
                    && target.witnesses.is_empty() =>
            {
                Ok((Vacuity::Survived, Reason::Completed))
            }
            _ => Err(Rejection::Operand),
        }
    }
}
impl Terminal {
    fn check(&self, work: &Work) -> Result<(), Rejection> {
        let mut r = (*self.record).clone();
        r.bytes.clone_from(&work.model);
        if !r
            .steps
            .last()
            .is_some_and(|s| s.checks.contains(&self.point))
        {
            return Err(Rejection::Site);
        }
        crate::candidate::operational::events::frame(&mut r, &self.point)?;
        if r != *self.record {
            return Err(Rejection::Operand);
        }
        Ok(())
    }
    fn holds(&self) -> Result<bool, Rejection> {
        let name = self.record.target.operation().kernel_key();
        let mut matching = self
            .point
            .facts
            .iter()
            .filter(|f| f.name == name && f.obligation.is_none());
        let fact = matching.next().ok_or(Rejection::Site)?;
        if matching.next().is_some() {
            return Err(Rejection::Site);
        }
        Ok(fact.holds)
    }
}

impl Automatic {
    fn run(
        &self,
        parent: &Assessment<'_>,
        claim: &Claim,
        id: &'static str,
        rule: Rule,
    ) -> Result<Trial, Rejection> {
        let v = &mutation::trace(parent)?.variant;
        let skip = matches!(rule, Rule::Source(Edit::Skip));
        let result = if skip { &self.skip } else { &self.capture };
        let proposal = mutation::Proposal {
            id,
            origin: mutation::Comparison::Mutation,
            request: ClaimRequest::All,
            ordered: vec![],
            rule,
        };
        let (change, original, candidate) =
            proposal.authorize(&self.source, &self.source, result, &v.grants)?;
        let change = Rc::new(v.automatic(change)?);
        if &change.site.claim != claim {
            return Err(Rejection::Site);
        }
        let execute = |intent| Inputs {
            intent,
            operational_grants: Some(v.grants.clone()),
            ..Inputs::default()
        };
        let old = original
            .assess_with(
                &v.grants.ceiling,
                &v.request,
                v.requested,
                Capability::Effects,
                execute(Intent::proposal(change.clone(), None)),
            )
            .map_err(|_| Rejection::Compilation)?;
        let reports = old
            .raw
            .operational
            .as_ref()
            .zip(parent.operational.as_ref())
            .ok_or(Rejection::Context)?;
        if old.raw.outcomes != parent.outcomes
            || old.raw.warnings != parent.warnings
            || old.raw.status != parent.status
            || old.raw.inventory != parent.inventory
            || reports.0.ledgers != reports.1.ledgers
            || reports.0.events != reports.1.events
            || reports.0.directions != reports.1.directions
            || reports.0.omissions != reports.1.omissions
        {
            return Err(Rejection::Context);
        }
        let approved = Rc::new(change.controlled(&old.raw)?);
        let plan = Rc::new(mutation::prepare(old.raw.input, &approved)?);
        if !plan.eligible() {
            return Err(Rejection::Context);
        }
        let changed = candidate
            .assess_with(
                &v.grants.ceiling,
                &v.request,
                v.requested,
                Capability::Effects,
                execute(Intent::proposal(approved, Some(plan))),
            )
            .map_err(|_| Rejection::Compilation)?;
        Trial::verify(
            (&original, &old, self.control.clone()),
            (&candidate, &changed, (!skip).then(|| self.changed.clone())),
            None,
        )
        .map(|p| p.0)
    }
}

fn held_rules(v: &Variant) -> Option<(&'static str, &'static str)> {
    if v.subsidiary()
        || v.request != ClaimRequest::All
        || !v.lifted.is_empty()
        || v.intent.origin != mutation::Comparison::Proof
        || !Access::intersect(&v.grants, &Selection::All).full()
    {
        return None;
    }
    match v.revision.digest.as_str() {
        "76d173b6c1cce126524047a8fe0ce36fc399b9cfeecc6ed2d812a0d824c7d700" => {
            Some(("mutation.held.skip.All", "mutation.held.two.All"))
        }
        "e967f92adc460e274d2ee77cb3b085cdc2b2c50c71c31eb10dad4e0267cf4db0" => Some((
            "mutation.held.loose.skip.All",
            "mutation.held.loose.two.All",
        )),
        _ => None,
    }
}

impl Proposal {
    /// Validate the stored verdict against its original, independently
    /// replayed model pair. A label alone is never evidence.
    pub(in crate::candidate) fn admitted(&self) -> bool {
        let Some(trial) = &self.trial else {
            return self.disposition == Vacuity::Unavailable
                && (self.plan.is_none() && self.reason == Reason::Unmapped
                    || self.plan.is_some()
                        && matches!(
                            self.reason,
                            Reason::ParentBudget(..) | Reason::Incomplete | Reason::Rejected(_)
                        ));
        };
        let (_, rule, id) = trial.plan.target();
        self.plan == Some(id)
            && self.ordinal == 0
            && self.family == trial.before.record.family
            && match rule {
                Rule::Source(Edit::Skip) => self.label == "skip_step(a)",
                Rule::Capture => self.label == "designated +2",
                _ => false,
            }
            && trial
                .judge()
                .is_ok_and(|(result, why)| self.disposition == result && self.reason == why)
    }
    fn apply(
        &mut self,
        raw: &Assessment<'_>,
        claim: &Claim,
        automatic: Option<&Automatic>,
        plan: &'static str,
        rule: Rule,
        admitted: bool,
    ) {
        self.plan = Some(plan);
        if !admitted {
            self.reason = raw
                .outcomes
                .get(claim)
                .and_then(|o| {
                    o.reasons.iter().find_map(|r| match r {
                        crate::candidate::evidence::Reason::ProofBudget(dim, n, limit) => {
                            Some(Reason::ParentBudget(dim, *n, *limit))
                        }
                        _ => None,
                    })
                })
                .unwrap_or(Reason::Incomplete);
            return;
        }
        let Some(host) = automatic else {
            self.reason = Reason::Rejected(Rejection::Authority);
            return;
        };
        match host
            .run(raw, claim, plan, rule)
            .and_then(|trial| Ok((trial.judge()?, trial)))
        {
            Ok(((status, reason), trial)) => {
                self.disposition = status;
                self.reason = reason;
                self.trial = Some(Box::new(trial));
            }
            Err(error) => self.reason = Reason::Rejected(error),
        }
    }
}

fn enumerate(
    raw: &Assessment<'_>,
    report: &Report,
    claim: &Claim,
    host: Option<&Automatic>,
) -> Result<Enumeration, RequestError> {
    let Claim::Invariant(entry, id) = claim else {
        return Err(INVALID);
    };
    let v = &mutation::trace(raw).map_err(|_| INVALID)?.variant;
    if v.subsidiary() {
        return Ok(Enumeration::Subsidiary);
    }
    let mut proposals = vec![];
    let mut directions = 0;
    let mut found = 0;
    let mut skips = vec![];
    for (family, run) in &report.runs {
        if &family.0 != entry {
            continue;
        }
        directions += 1;
        let Ok(model) = &run.admission else { continue };
        if !model
            .invariants
            .iter()
            .any(|inv| inv.fqn == id.kernel_key())
        {
            continue;
        }
        found += 1;
        // Freeze the entire native enumeration before joining any member
        // to an approved typed edit. None of these cloned models is run.
        let native = crate::check::e3::vacuity::generate_mutants(model);
        let start = proposals.len();
        proposals.extend(
            native
                .iter()
                .enumerate()
                .map(|(ordinal, (label, _))| Proposal {
                    family: family.clone(),
                    ordinal,
                    label: label.clone(),
                    disposition: Vacuity::Unavailable,
                    plan: None,
                    reason: Reason::Unmapped,
                    trial: None,
                }),
        );
        for (i, (label, m)) in native.iter().enumerate() {
            if label == "skip_step(a)" && mutation::delta::skip_reserve(model, m) {
                skips.push(start + i);
            }
        }
    }
    let complete = found > 0
        && found == directions
        && report
            .directions
            .entries
            .get(entry)
            .is_some_and(|d| d.omitted.is_empty());
    let admitted = complete
        && raw.status == Status::Proved
        && !report.vacuous.contains(claim)
        && report.omissions.is_empty()
        && raw
            .outcomes
            .get(claim)
            .is_some_and(|o| o.status == Status::Proved && o.trigger == Trigger::Reached);
    let mut designated = vec![];
    if let Some((skip, capture)) = held_rules(v) {
        let [index] = skips.as_slice() else {
            return Err(INVALID);
        };
        let native = proposals.get_mut(*index).ok_or(INVALID)?;
        if native.ordinal != 0 || native.family.0 != *entry {
            return Err(INVALID);
        }
        native.apply(raw, claim, host, skip, Rule::Source(Edit::Skip), admitted);
        let mut typed = Proposal {
            family: native.family.clone(),
            ordinal: 0,
            label: "designated +2".into(),
            disposition: Vacuity::Unavailable,
            reason: Reason::Unmapped,
            trial: None,
            plan: None,
        };
        typed.apply(raw, claim, host, capture, Rule::Capture, admitted);
        designated.push(typed);
    }
    let summary = classify(admitted, &proposals);
    let suite = classify(
        admitted,
        &proposals
            .iter()
            .chain(&designated)
            .cloned()
            .collect::<Vec<_>>(),
    );
    Ok(Enumeration::Requested {
        proposals,
        summary,
        designated,
        suite,
    })
}

fn invariant_records(
    raw: &Assessment<'_>,
    report: &Report,
    review: &mut Review,
    automatic: Option<&Automatic>,
) -> Result<(), RequestError> {
    for claim in &raw.inventory.requested {
        let Claim::Invariant(..) = claim else {
            continue;
        };
        let outcome = raw.outcomes.get(claim);
        if let Some(o) = outcome
            && o.status == Status::Proved
            && report.vacuous.contains(claim)
        {
            let advisory = match o.trigger {
                Trigger::Reached => Some(Advisory::ConstantTrue),
                Trigger::Unreachable => Some(Advisory::Unreachable),
                Trigger::Skipped | Trigger::Undetermined => None,
            };
            if let Some(cause) = advisory {
                review.advisories.insert(claim.clone(), cause);
            }
        }
        let record = if !raw.requested.check_vacuity {
            Enumeration::NotRequested
        } else if outcome.is_none() {
            Enumeration::Skipped
        } else {
            enumerate(raw, report, claim, automatic)?
        };
        review.enumeration.insert(claim.clone(), record);
    }
    Ok(())
}

/// Admit the entire parent result and all dependent records or disclose nothing.
///
/// # Errors
/// Missing, duplicate, inconsistent or surplus evidence rejects publication.
pub(in crate::candidate) fn publish(
    raw: &mut Assessment<'_>,
    focus: Option<&BTreeSet<Claim>>,
    options: ProofOptions,
    automatic: Option<&Automatic>,
) -> Result<(), RequestError> {
    let report = raw.operational.as_ref().ok_or(claims::INVALID_EVIDENCE)?;
    let mut review = claims::reconcile(raw, report, focus, options)?;
    invariant_records(raw, report, &mut review, automatic)?;
    for (claim, record) in &review.enumeration {
        if let Enumeration::Requested { summary, .. } = record {
            raw.vacuity.insert(claim.clone(), summary.clone());
        }
    }
    raw.review = Some(review);
    Ok(())
}

/// A mutation advisory is independent of trigger reachability.
pub(in crate::candidate) const fn warning(
    summary: &Vacuity,
) -> Option<(&'static str, &'static str)> {
    match summary {
        Vacuity::NoMutants => Some(("W_VACUOUS_INVARIANT", "no applicable mutants")),
        Vacuity::Survived => Some(("W_VACUOUS_INVARIANT", "all applicable mutants survived")),
        Vacuity::Killed(_) | Vacuity::Unavailable => None,
    }
}

pub(super) fn advisories(
    access: &Access<'_>,
    raw: &Assessment<'_>,
    review: &Review,
    out: &mut Inspection,
) {
    let table = &raw.input.graph.source.table;
    for claim in raw.outcomes.keys() {
        let cause = match review.advisories.get(claim) {
            Some(Advisory::Unreachable) => "bounded unreachable trigger",
            Some(Advisory::ConstantTrue) => "constant true predicate",
            None if access.full() => match raw.vacuity.get(claim).and_then(warning) {
                Some((_, message)) => message,
                None => continue,
            },
            None => continue,
        };
        let owner = claim.operation();
        if !access.selected(owner)
            || !access.visible(table, owner)
            || claim
                .entry()
                .is_some_and(|entry| !access.visible(table, entry))
        {
            out.restricted = true;
            continue;
        }
        let primary = table
            .mark(owner)
            .and_then(|m| proof::mark_site(access, raw.input, &m));
        out.restricted |= primary.is_none();
        if !access.full() && primary.is_none() {
            continue;
        }
        let row = Diagnostic {
            code: "W_VACUOUS_INVARIANT",
            message: cause.into(),
            restricted: primary.is_none(),
            primary,
            related: vec![],
            producers: vec![],
        };
        if access.full() || !out.details.diagnostics.contains(&row) {
            out.details.diagnostics.push(row);
        }
    }
}

fn measurement(raw: &Assessment<'_>, report: &Report, entry: &DeclId) -> Option<Search> {
    let mut searches = report
        .runs
        .iter()
        .filter(|(family, _)| &family.0 == entry)
        .map(|(_, run)| proof::search(raw, run));
    let mut total = searches.next()??;
    for search in searches {
        let next = search?;
        total.roots += next.roots;
        total.visited += next.visited;
        total.depth = total.depth.max(next.depth);
        total.initial.extend(next.initial);
        total.capped |= next.capped;
        total.stopped |= next.stopped;
    }
    total.frontier = report.ledgers.get(entry)?.frontier;
    Some(total)
}

pub(super) fn coverage(
    access: &Access<'_>,
    raw: &Assessment<'_>,
    review: &Review,
    out: &mut Inspection,
) {
    let report = raw.operational.as_ref().expect("reconciled execution");
    let table = &raw.input.graph.source.table;
    for (entry, direction) in &report.directions.entries {
        if !access.selected(entry) || !access.visible(table, entry) {
            out.restricted = true;
            continue;
        }
        let mut hidden = false;
        let seeds = report
            .runs
            .iter()
            .filter(|(f, _)| &f.0 == entry && review.work.contains_key(*f))
            .flat_map(|(_, run)| &run.peer_seeds)
            .filter(|(id, _)| access.visible(table, id))
            .map(|(id, seed)| (id.into(), format!("{seed:?}")))
            .collect::<BTreeSet<_>>();
        let row = Coverage {
            entry: entry.into(),
            available: operands(access, table, &direction.available, &mut hidden),
            selected: operands(access, table, &direction.selected, &mut hidden),
            explored: operands(access, table, &direction.explored, &mut hidden),
            omitted: operands(access, table, &direction.omitted, &mut hidden),
            seeds: seeds.into_iter().collect(),
            search: if access.full() {
                measurement(raw, report, entry)
            } else {
                None
            },
        };
        out.restricted |= hidden;
        out.details.coverage.push(row);
    }
}

fn status(value: &Vacuity) -> &'static str {
    match value {
        Vacuity::Killed(_) => "killed",
        Vacuity::Survived => "survived",
        Vacuity::NoMutants => "no mutants",
        Vacuity::Unavailable => "unavailable",
    }
}
impl Trial {
    fn steps(&self) -> usize {
        self.before.record.steps.len() + self.after.as_ref().map_or(0, |t| t.record.steps.len())
    }
    /// Project only the disposition of a fully authorized explicit request.
    ///
    /// # Errors
    /// Never disclose private target identities or work across a narrowed grant.
    pub(in crate::candidate) fn projected(
        &self,
        grants: &super::Grants,
    ) -> Result<paths::Operation, RequestError> {
        if self.candidate.variant.grants != *grants
            || !Access::intersect(grants, &Selection::All).full()
        {
            return Err(INVALID);
        }
        let (disposition, why) = self.judge().map_err(|_| INVALID)?;
        let claim = &self.plan.target().0.claim;
        Ok(paths::Operation::Mutation {
            subject: paths::Subject {
                kind: proof::kind(claim),
                owner: claim.operation().into(),
                entry: claim.entry().map(Into::into),
            },
            kind: "explicit",
            status: status(&disposition),
            reason: why.description(),
            model_runs: 1,
            replay_steps: self.steps(),
        })
    }
}
impl Enumeration {
    fn append(&self, subject: &paths::Subject, rows: &mut Vec<paths::Operation>) {
        let Self::Requested {
            proposals,
            designated,
            suite,
            ..
        } = self
        else {
            return;
        };
        for (kind, list) in [("native", proposals), ("designated", designated)] {
            for p in list {
                rows.push(paths::Operation::Mutation {
                    subject: subject.clone(),
                    kind,
                    status: status(&p.disposition),
                    reason: p.reason.description(),
                    model_runs: usize::from(p.trial.is_some()),
                    replay_steps: p.trial.as_deref().map_or(0, Trial::steps),
                });
            }
        }
        if !designated.is_empty() {
            rows.push(paths::Operation::Mutation {
                subject: subject.clone(),
                kind: "suite",
                status: status(suite),
                reason: "native and designated rules",
                model_runs: 0,
                replay_steps: 0,
            });
        }
    }
}
