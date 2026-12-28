//! Private authorization, structural mutation binding and actual build inventory.
//! The variant is immutable. The engine owns its per-execution build records.
pub(in crate::candidate) mod delta;
use super::{
    CheckedModel, Claim, DeclId, Edition,
    report::{Family, Report},
};
use crate::{
    candidate::{
        Analysis, analyze,
        binding::k2::tests::{
            capture_selection, capture_visit,
            cases::measure::{expecting, gated, passed, sited},
        },
        evidence::{Assessment, Inputs},
        inspection::{
            Access, Capability, ClaimRequest, Grants, INVALID, Probe, ProofOptions, RequestError,
            Selection, operations::claims::INVALID_EVIDENCE,
        },
    },
    catalog::snapshot::{Change, Revision, Snapshot, Source},
    check::e3::model::{FlowModel, checked::CoverageGap as Gap},
};
use std::{collections::BTreeSet, rc::Rc, sync::Arc};

/// Trusted operation that selected these particular verification inputs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) enum Comparison {
    Proof,
    Refresh,
    Reinspect,
    WhatIf,
    Sensitivity,
    Mutation,
    Edit(Probe),
    Navigation(Probe),
    Exclusion(Probe),
}

/// Caller selection and ordered lift bindings, before semantic resolution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Intent {
    pub(super) id: Option<&'static str>,
    pub origin: Comparison,
    pub(super) selection: Selection,
    pub(super) ordered: Option<Vec<Probe>>,
    change: Option<Rc<Mutation>>,
    plan: Option<Rc<Plan>>,
}
impl Default for Intent {
    fn default() -> Self {
        Self {
            id: None,
            origin: Comparison::Proof,
            selection: Selection::All,
            ordered: None,
            change: None,
            plan: None,
        }
    }
}
impl Intent {
    /// Originating request for private producer and evidence joins.
    pub(in crate::candidate) const fn owner(&self) -> Option<&'static str> {
        self.id
    }

    /// Record the authorized host request separately from its resolved IDs.
    pub(in crate::candidate) fn request(
        id: &'static str,
        origin: Comparison,
        selection: Selection,
        ordered: Vec<Probe>,
    ) -> Self {
        Self {
            id: Some(id),
            origin,
            selection,
            ordered: Some(ordered),
            change: None,
            plan: None,
        }
    }
    /// Both sides retain the same prerequisite and the same exact ordered lifts.
    pub(in crate::candidate) fn proposal(change: Rc<Mutation>, plan: Option<Rc<Plan>>) -> Self {
        let request = Self::request(
            change.id,
            change.origin.clone(),
            Selection::All,
            change.ordered.clone(),
        );
        Self {
            plan,
            change: Some(change),
            ..request
        }
    }
}

/// A checked execution context, shared by every family and admission attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::candidate) struct Variant {
    pub revision: Arc<Revision>,
    capability: Capability,
    edition: Edition,
    pub request: ClaimRequest,
    pub targets: BTreeSet<DeclId>,
    pub focus: Option<BTreeSet<Claim>>,
    pub requested: ProofOptions,
    pub effective: ProofOptions,
    pub grants: Grants,
    pub lifted: BTreeSet<DeclId>,
    pub intent: Intent,
}
impl Variant {
    /// Proposal controls and their fresh validations never generate another tree.
    pub(in crate::candidate) const fn subsidiary(&self) -> bool {
        self.intent.change.is_some()
    }

    /// Bind an eligible source proposal to its exact authorized parent.
    ///
    /// # Errors
    /// Reject mismatched contexts or changed overrides before any child run.
    pub(in crate::candidate) fn automatic(&self, mut child: Mutation) -> ResultOf<Mutation> {
        require(
            self.requested.check_vacuity
                && !self.subsidiary()
                && self.intent.origin == Comparison::Proof
                && self.intent.selection == Selection::All
                && self.request == ClaimRequest::All
                && self.request == child.request
                && self.focus.is_none()
                && self.revision == child.base
                && self.revision == child.before
                && self.grants == child.grants
                && self.lifted == child.lifted
                && self.intent.ordered.as_deref().unwrap_or_default() == child.ordered
                && child.control.is_none()
                && !child.eligible,
            Rejection::Context,
        )?;
        child.options = self.requested;
        Ok(child)
    }

    /// Rebind every requested target against the checked input and all grants.
    ///
    /// # Errors
    /// Reject mismatched or stale contexts before starting a solver or compilation.
    pub(in crate::candidate) fn authorize(
        input: &CheckedModel,
        grants: &Grants,
        request: &ClaimRequest,
        lifted: &BTreeSet<DeclId>,
        requested: ProofOptions,
        controls: &Inputs,
    ) -> Result<Rc<Self>, RequestError> {
        let probes = match request {
            ClaimRequest::All => &[][..],
            ClaimRequest::Claims(p) | ClaimRequest::Targets(p) => p,
        };
        let intent = &controls.intent;
        let access = Access::intersect(grants, &intent.selection);
        access.authorize(probes)?;
        let targets = access.resolve(input, probes)?;
        let focus = access.claim_focus(input, request, &targets)?;
        if let Some(ordered) = &intent.ordered
            && super::overrides::resolve(&access, input, ordered)? != *lifted
        {
            return Err(INVALID);
        }
        let current = Self {
            revision: input.graph.catalog.0.clone(),
            capability: Capability::Effects,
            edition: controls.edition,
            request: request.clone(),
            targets,
            focus,
            requested,
            effective: ProofOptions {
                max_trace_steps: usize::MAX,
                exhaustive_reachability: true,
                validate_bindings: false,
                ..requested
            },
            grants: grants.clone(),
            lifted: lifted.clone(),
            intent: intent.clone(),
        };
        if !current.matches(
            input,
            current.focus.as_ref(),
            current.effective,
            intent,
            Edition::Effects,
        ) {
            return Err(INVALID_EVIDENCE);
        }
        match &controls.variant {
            Some(original) if **original == current => Ok(original.clone()),
            Some(_) => Err(INVALID_EVIDENCE),
            None => Ok(Rc::new(current)),
        }
    }

    /// Check the actual execution options and activation again at engine entry.
    pub(super) fn matches(
        &self,
        input: &CheckedModel,
        focus: Option<&BTreeSet<Claim>>,
        effective: ProofOptions,
        intent: &Intent,
        edition: Edition,
    ) -> bool {
        self.revision == input.graph.catalog.0
            && self.focus.as_ref() == focus
            && self.effective == effective
            && self.edition == edition
            && edition.effects()
            && self.capability == Capability::Effects
            && &self.intent == intent
            && input
                .facts
                .actors
                .values()
                .all(|actor| actor.lifted == self.lifted)
            && match (&intent.change, &intent.plan) {
                (None, None) => true,
                (None, Some(_)) => false,
                (Some(m), plan) => {
                    let changed = plan.is_some();
                    let options_match = self.requested == m.options;
                    self.request == m.request
                        && self.grants == m.grants
                        && self.lifted == m.lifted
                        && options_match
                        && intent.id == Some(m.id)
                        && intent.origin == m.origin
                        && intent.ordered.as_ref() == Some(&m.ordered)
                        && intent.selection == Selection::All
                        && self
                            .focus
                            .as_ref()
                            .is_none_or(|s| s.contains(&m.site.claim))
                        && self.revision
                            == if changed {
                                m.after.clone()
                            } else {
                                m.before.clone()
                            }
                        && plan.as_ref().is_none_or(|p| p.change == **m)
                        && m.rule.resolve(input, changed).as_ref() == Ok(&m.site)
                }
            }
    }

    /// Semantic verification identity excludes coordinates, source bytes and authority.
    pub(in crate::candidate) fn mutation(&self) -> Option<Site> {
        self.intent
            .plan
            .as_ref()
            .map(|plan| plan.change.site.clone())
    }
    /// Re-run the exact same request through normal authorization on a fresh resident.
    ///
    /// # Errors
    /// No replacement options, grants or targets can be supplied.
    pub(in crate::candidate) fn assess<'a>(
        self: &Rc<Self>,
        input: &'a Analysis,
    ) -> Result<crate::candidate::Assessment<'a>, RequestError> {
        self.traverse(input, false)
    }

    /// Repeat authorization for the unchanged variant before observing the kernel.
    ///
    /// # Errors
    /// Reject mismatched authority, scope, revision, request or compilation.
    pub(super) fn traverse<'a>(
        self: &Rc<Self>,
        input: &'a Analysis,
        lineage: bool,
    ) -> Result<crate::candidate::Assessment<'a>, RequestError> {
        input.assess_with(
            &self.grants.ceiling,
            &self.request,
            self.requested,
            self.capability,
            Inputs {
                operational_grants: Some(self.grants.clone()),
                intent: self.intent.clone(),
                variant: Some(self.clone()),
                lineage,
                ..Inputs::default()
            },
        )
    }
}

/// A failed precondition or mismatch in private, unpublished evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::candidate) enum Rejection {
    Refused,
    Authority,
    Revision,
    Site,
    Operand,
    Context,
    Compilation,
    Collateral,
}

pub(super) type ResultOf<T> = Result<T, Rejection>;
pub(super) fn require(ok: bool, reason: Rejection) -> ResultOf<()> {
    if ok { Ok(()) } else { Err(reason) }
}
pub(super) fn single<T>(mut values: impl Iterator<Item = T>) -> ResultOf<T> {
    let value = values.next().ok_or(Rejection::Site)?;
    require(values.next().is_none(), Rejection::Site)?;
    Ok(value)
}

/// One checked operation, with distinct generated and authored prerequisites.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::candidate) enum Rule {
    Ack { start: usize },
    Bounded,
    Source(Edit),
    Capture,
}

/// Structural operand independent of raw coordinates and kernel numbering.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) enum Target {
    Source {
        edit: Edit,
        owner: DeclId,
        port: DeclId,
    },
    Conditional {
        port: DeclId,
        pending: DeclId,
    },
    Delta {
        machine: DeclId,
        member: usize,
        counter: DeclId,
        port: DeclId,
    },
}
/// A unique structural operand and the exact claim that observes it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Site {
    pub claim: Claim,
    pub target: Target,
    pub trigger: &'static str,
}

/// A descriptor cannot be constructed before authorization and structural rebinding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Mutation {
    id: &'static str,
    base: Arc<Revision>,
    before: Arc<Revision>,
    after: Arc<Revision>,
    ordered: Vec<Probe>,
    lifted: BTreeSet<DeclId>,
    grants: Grants,
    origin: Comparison,
    request: ClaimRequest,
    options: ProofOptions,
    rule: Rule,
    pub site: Site,
    control: Option<Rc<Reference>>,
    eligible: bool,
}

/// Checked plan with its immutable unmodified control record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Plan {
    change: Mutation,
}
impl Plan {
    /// Require the very control checked before compilation, not a similar run.
    ///
    /// # Errors
    /// Reject a changed context, a stale prerequisite, or a missing plan.
    pub(in crate::candidate) fn joined(
        before: &Assessment<'_>,
        after: &Assessment<'_>,
    ) -> ResultOf<Self> {
        let control = &trace(before)?.variant.intent;
        let child = &trace(after)?.variant.intent;
        let change = control
            .change
            .as_ref()
            .ok_or(Rejection::Context)?
            .controlled(before)?;
        let actual = prepare(before.input, &change)?;
        require(
            child.plan.as_deref() == Some(&actual) && child.change.as_deref() == Some(&change),
            Rejection::Context,
        )?;
        validate(after)?;
        Ok(actual)
    }

    /// Operational target and rule name. Neither value is a viewer credential.
    pub(in crate::candidate) const fn target(&self) -> (&Site, Rule, &'static str) {
        (&self.change.site, self.change.rule, self.change.id)
    }
    /// Only a complete, positively proved control can proceed towards credit.
    /// A replay and independent failure check are still required.
    pub(in crate::candidate) const fn eligible(&self) -> bool {
        self.change.eligible
    }
}

/// One reviewed operation, on a host-selected base and independent scratch revision.
pub(in crate::candidate) struct Proposal {
    pub permit: Option<super::overrides::Permit>,
    pub id: &'static str,
    pub origin: Comparison,
    pub request: ClaimRequest,
    pub ordered: Vec<Probe>,
    pub rule: Rule,
}

impl Proposal {
    /// Validate old and new bytes and resolve both sides under the same grants.
    ///
    /// # Errors
    /// Invalid sources, extra changes and independently unresolved selectors are rejected.
    pub(in crate::candidate) fn authorize(
        self,
        base: &Snapshot,
        before: &Snapshot,
        after: &Snapshot,
        grants: &Grants,
    ) -> ResultOf<(Mutation, Analysis, Analysis)> {
        let access = Access::intersect(grants, &Selection::All);
        require(gated("full", access.full()), Rejection::Authority)?;
        let probes = match &self.request {
            ClaimRequest::All => &[][..],
            ClaimRequest::Claims(p) | ClaimRequest::Targets(p) => p,
        };
        passed("authorizeClaims", access.authorize(probes))
            .and_then(|()| passed("authorizeOrdered", access.authorize(&self.ordered)))
            .map_err(|_| Rejection::Authority)?;
        self.validate_revisions(base, before, after, grants)?;
        let bind = |snapshot: &Snapshot, changed: bool| -> ResultOf<_> {
            let raw = capture_visit(changed, None, || analyze(snapshot.clone()));
            let model = passed("cold", raw.authorized_model())?;
            let ids = passed("resolveClaims", access.resolve(model, probes))
                .map_err(|_| Rejection::Authority)?;
            let lifted = super::overrides::resolve(&access, model, &self.ordered);
            let lifted = passed("resolveLifts", lifted).map_err(|_| Rejection::Authority)?;
            capture_selection(&lifted);
            let resident = capture_visit(changed, Some(&lifted.clone()), || raw.with_lift(lifted));
            let model = passed("lift", resident.authorized_model())?;
            let stable = access.resolve(model, probes).as_ref() == Ok(&ids);
            require(gated("stableClaims", stable), Rejection::Authority)?;
            let focus = passed("focus", access.claim_focus(model, &self.request, &ids))
                .map_err(|_| Rejection::Authority)?;
            let site = passed("site", self.rule.resolve(model, changed))?;
            let inside = focus.as_ref().is_none_or(|f| f.contains(&site.claim));
            require(gated("contains", inside), Rejection::Authority)?;
            sited(&site);
            Ok((resident, ids, focus, site))
        };
        let (original, ids, focus, site) = bind(before, false)?;
        let (candidate, other, new_focus, new_site) = bind(after, true)?;
        require(
            gated("sameIds", ids == other)
                && gated("sameFocus", focus == new_focus)
                && gated("sameSite", site == new_site)
                && gated("sameLift", original.lifted == candidate.lifted),
            Rejection::Site,
        )?;
        let mutation = Mutation {
            id: self.id,
            base: base.revision.clone(),
            before: before.revision.clone(),
            after: after.revision.clone(),
            ordered: self.ordered,
            lifted: original.lifted.clone(),
            grants: grants.clone(),
            origin: self.origin,
            request: self.request,
            options: ProofOptions::default(),
            rule: self.rule,
            site,
            control: None,
            eligible: false,
        };
        Ok((mutation, original, candidate))
    }
}
pub(super) fn replacement(snapshot: &Snapshot, text: String) -> ResultOf<Snapshot> {
    let edits = [Change::Put(Source {
        path: ".faro/a.faro".into(),
        text,
    })];
    expecting(&edits, snapshot, || snapshot.with_changes(&edits)).map_err(|_| Rejection::Revision)
}

impl Mutation {
    /// Only a complete, validated original assessment can supply a comparison record.
    /// This does not imply eligibility for a kill.
    ///
    /// # Errors
    /// Rejects mismatched sources, options, authority, plan origin or targets.
    pub(in crate::candidate) fn controlled(&self, raw: &Assessment<'_>) -> ResultOf<Self> {
        validate(raw)?;
        let trace = trace(raw)?;
        require(
            trace.variant.intent.plan.is_none()
                && trace.variant.intent.change.as_deref() == Some(self)
                && raw.lifted == trace.variant.lifted
                && raw.review.is_some(),
            Rejection::Context,
        )?;
        let mut authorized = self.clone();
        authorized.control = Some(Rc::new(reference(raw)?));
        authorized.eligible = !matches!(self.rule, Rule::Ack { .. }) && eligible(raw, &self.site)?;
        Ok(authorized)
    }
}

/// Check the original structural operand after activation and before any candidate compile.
///
/// # Errors
/// A different resident, missing control, stale target or unapproved replacement is rejected.
pub(in crate::candidate) fn prepare(input: &CheckedModel, change: &Mutation) -> ResultOf<Plan> {
    require(
        change.control.is_some() && change.before == input.graph.catalog.0,
        Rejection::Revision,
    )?;
    require(
        input
            .facts
            .actors
            .values()
            .all(|actor| actor.lifted == change.lifted),
        Rejection::Context,
    )?;
    require(
        change.rule.resolve(input, false)? == change.site,
        Rejection::Site,
    )?;
    Ok(Plan {
        change: change.clone(),
    })
}

/// Deliberately lose one plan at the actual compiler boundary.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::candidate) enum Fault {
    Initial,
    Incremental(usize),
    RestoreConditional,
}

/// One assessment's ordered compilation attempts, including preflight gaps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::candidate) struct Trace {
    pub variant: Rc<Variant>,
    fault: Option<Fault>,
    pub attempts: Vec<Build>,
}
impl Trace {
    pub(super) const fn new(variant: Rc<Variant>, fault: Option<Fault>) -> Self {
        Self {
            variant,
            fault,
            attempts: vec![],
        }
    }

    /// The compiler receives the same immutable identity as its caller.
    pub(in crate::candidate) fn begin(
        &mut self,
        input: &CheckedModel,
        entry: &DeclId,
        peer: &DeclId,
        active: &[DeclId],
    ) -> &mut Build {
        let mut variant = self.variant.clone();
        let drop = match self.fault {
            Some(Fault::Initial) => active.is_empty(),
            Some(Fault::Incremental(n)) => active.len() == n,
            _ => false,
        };
        if drop {
            Rc::make_mut(&mut variant).intent.plan = None;
        }
        let target = variant.intent.change.as_ref().is_some_and(|m| {
            m.rule
                .resolve(input, variant.intent.plan.is_some())
                .as_ref()
                == Ok(&m.site)
        });
        self.attempts.push(Build {
            variant,
            family: (entry.clone(), peer.clone()),
            active: active.to_vec(),
            target,
            channel_applications: 0,
            restore: self.fault == Some(Fault::RestoreConditional),
            result: None,
        });
        self.attempts.last_mut().expect("new compilation")
    }
}

/// A single real compilation with its actual active set and outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::candidate) struct Build {
    pub variant: Rc<Variant>,
    pub family: Family,
    pub active: Vec<DeclId>,
    pub target: bool,
    pub channel_applications: usize,
    restore: bool,
    pub result: Option<Result<Option<delta::Record>, Gap>>,
}

impl Build {
    /// Intercept only the structurally bound ok operand before its slot assignment.
    ///
    /// # Errors
    /// Any second application or different original slot invalidates the compilation.
    pub(in crate::candidate) fn conditional(
        &mut self,
        id: &DeclId,
        conditional: Vec<usize>,
        slot: impl FnOnce(&DeclId) -> Result<usize, Gap>,
    ) -> Result<Vec<usize>, Gap> {
        let Some(change) = self.variant.intent.change.as_ref() else {
            return Ok(conditional);
        };
        let Target::Conditional { port, pending } = &change.site.target else {
            return Ok(conditional);
        };
        if id != port || !matches!(change.rule, Rule::Ack { .. }) {
            return Ok(conditional);
        }
        if !self.target || conditional != [slot(pending)?] || self.channel_applications != 0 {
            return Err(Gap::Unsupported("mutation_operand"));
        }
        if self.variant.intent.plan.is_none() {
            return Ok(conditional);
        }
        self.channel_applications += 1;
        if self.restore {
            Ok(conditional)
        } else {
            Ok(vec![])
        }
    }

    /// Capture preflight rejection or the complete translated model before search.
    pub(in crate::candidate) fn finish(&mut self, result: &Result<FlowModel, Gap>) {
        assert!(self.result.is_none());
        self.result = Some(match result {
            Err(gap) => Err(gap.clone()),
            Ok(model) => Ok(self.variant.intent.change.as_ref().and_then(|m| {
                delta::record(model, &m.site, self.variant.intent.plan.is_some()).ok()
            })),
        });
    }
}

/// Fetch only the private trace. It is never disclosed by inspection.
///
/// # Errors
/// Earlier contexts have no authorized trace.
pub(in crate::candidate) fn trace<'a>(raw: &'a Assessment<'_>) -> ResultOf<&'a Trace> {
    raw.operational
        .as_ref()
        .and_then(|r| r.bindings.as_ref()?.builds.as_ref())
        .ok_or(Rejection::Context)
}

/// Reconcile all attempted incremental compilations before any evidence publication.
///
/// # Errors
/// Rejects a missing context, application, rejected addition or independent policy link.
pub(in crate::candidate) fn validate(raw: &Assessment<'_>) -> ResultOf<()> {
    let log = trace(raw)?;
    let v = &log.variant;
    let r = raw.operational.as_ref().ok_or(Rejection::Context)?;
    require(
        v.requested == raw.requested
            && v.effective == raw.effective
            && raw.operational_grants.as_ref() == Some(&v.grants)
            && r.selected == *v.focus.as_ref().unwrap_or(&raw.inventory.requested)
            && v.revision == raw.input.graph.catalog.0,
        Rejection::Context,
    )?;
    for build in &log.attempts {
        require(
            Rc::ptr_eq(v, &build.variant) && build.result.is_some(),
            Rejection::Context,
        )?;
    }
    if let Some(change) = &v.intent.change {
        validate_sequence(raw.input, r, log, change)?;
        let observed = reference(raw)?;
        if let Some(plan) = &v.intent.plan {
            let original = plan.change.control.as_ref().ok_or(Rejection::Context)?;
            compare(original, &observed)?;
        }
    }
    Ok(())
}

fn validate_sequence(
    input: &CheckedModel,
    r: &Report,
    log: &Trace,
    change: &Mutation,
) -> ResultOf<()> {
    let entry = change.site.claim.entry().ok_or(Rejection::Site)?;
    let family = (entry.clone(), entry.clone());
    let run = r.runs.get(&family).ok_or(Rejection::Compilation)?;
    let changed = log.variant.intent.plan.is_some();
    let mut builds = log.attempts.iter();
    let mut active = vec![];
    let mut last = None;
    let increments = input.enforced(entry).iter().filter(|id| {
        r.selected
            .contains(&Claim::Invariant(entry.clone(), (*id).clone()))
    });
    for addition in std::iter::once(None).chain(increments.map(Some)) {
        if let Some(id) = addition {
            active.push(id.clone());
        }
        let build = builds.next().ok_or(Rejection::Compilation)?;
        require(
            build.family == family && build.active == active && build.target,
            Rejection::Compilation,
        )?;
        match build.result.as_ref().ok_or(Rejection::Compilation)? {
            Err(reason) => {
                let id = active.pop().ok_or(Rejection::Compilation)?;
                require(
                    build.channel_applications == 0
                        && run
                            .excluded
                            .get(&id)
                            .is_some_and(|reasons| reasons.contains(reason)),
                    Rejection::Compilation,
                )?;
            }
            Ok(Some(record)) => {
                require(
                    build.channel_applications
                        == usize::from(changed && matches!(change.rule, Rule::Ack { .. })),
                    Rejection::Operand,
                )?;
                record.check(&change.site, changed)?;
                last = Some(record);
            }
            Ok(None) => return Err(Rejection::Operand),
        }
    }
    let final_model = run.admission.as_ref().map_err(|_| Rejection::Compilation)?;
    require(
        builds.next().is_none()
            && last == Some(&delta::record(final_model, &change.site, changed)?),
        Rejection::Compilation,
    )?;
    require(
        final_model.invariants.iter().map(|inv| &inv.fqn).eq(active
            .iter()
            .map(DeclId::kernel_key)
            .collect::<Vec<_>>()
            .iter()),
        Rejection::Compilation,
    )
}

use super::overrides::Edit;
use crate::{
    candidate::{
        claims::Inventory,
        evidence::{Status, Trigger},
        identity::RefId,
        operational::report::Directions,
        routes::{Expected, Lookup},
    },
    catalog::sha256_hex,
    check::e3::model::CompiledInvTrigger,
};
use delta::{Record, authored, authored_delta};
use std::collections::BTreeMap;
#[derive(Clone, Debug, Eq, PartialEq)]
struct Attempt {
    family: Family,
    active: Vec<DeclId>,
    result: Result<Record, Gap>,
}
pub(super) type SourceBinding = (Expected, Lookup, String, usize, usize);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Reference {
    pub(super) site: Site,
    builds: Vec<Attempt>,
    inventory: Inventory,
    pub(super) directions: Directions,
    pub(super) calls: BTreeMap<DeclId, DeclId>,
    imports: BTreeMap<DeclId, DeclId>,
    aliases: BTreeMap<DeclId, Lookup>,
    pub(super) references: BTreeMap<RefId, SourceBinding>,
    excluded: BTreeMap<DeclId, BTreeSet<Gap>>,
}
/// A control can only open the next checkpoint. No execution or credit is implied.
pub(super) fn eligible(raw: &Assessment<'_>, site: &Site) -> ResultOf<bool> {
    let report = raw.operational.as_ref().ok_or(Rejection::Context)?;
    let review = raw.review.as_ref().ok_or(Rejection::Context)?;
    let target = raw.outcomes.get(&site.claim).ok_or(Rejection::Context)?;
    let (family, run) = single(report.runs.iter())?;
    let work = review.work.get(family).ok_or(Rejection::Context)?;
    Ok(raw.status == Status::Proved
        && target.status == Status::Proved
        && target.trigger == Trigger::Reached
        && !review.advisories.contains_key(&site.claim)
        && !report.vacuous.contains(&site.claim)
        && target.reasons.is_empty()
        && target.witnesses.is_empty()
        && report.omissions.is_empty()
        && run.excluded.is_empty()
        && run.gaps.is_empty()
        && !work.stopped
        && !work.capped
        && work.pending == 0
        && work.visited > 0
        && run
            .audit
            .triggers
            .contains(&site.claim.operation().kernel_key())
        && report
            .directions
            .entries
            .get(&family.0)
            .is_some_and(|e| e.omitted.is_empty())
        && report
            .ledgers
            .get(&family.0)
            .is_some_and(|l| l.denied.is_empty()))
}

pub(super) fn reference(raw: &Assessment<'_>) -> ResultOf<Reference> {
    let trace = trace(raw)?;
    let site = &trace
        .variant
        .intent
        .change
        .as_ref()
        .ok_or(Rejection::Context)?
        .site;
    let input = raw.input;
    let report = raw.operational.as_ref().ok_or(Rejection::Context)?;
    let (family, run) = single(report.runs.iter())?;
    let model = run.admission.as_ref().map_err(|_| Rejection::Compilation)?;
    let entry = site.claim.entry().ok_or(Rejection::Site)?;
    require(family.0 == *entry && family.1 == *entry, Rejection::Site)?;
    let inv = single(
        model
            .invariants
            .iter()
            .filter(|inv| inv.fqn == site.claim.operation().kernel_key()),
    )?;
    require(
        matches!(
            (&inv.trigger, site.trigger),
            (CompiledInvTrigger::FlowExit, "on_flow_exit")
                | (CompiledInvTrigger::Always, "always")
                | (CompiledInvTrigger::Quiescence, "on_quiescence")
        ),
        Rejection::Site,
    )?;
    // Reconstruct every actor/PC, transfer, effect, source, resource and
    // occurrence link from the actual admitted compilation.
    let mut verified = report.directions.clone();
    verified.policies.clear();
    let rebound = verified
        .bind_policies(input, family, model)
        .map_err(|_| Rejection::Collateral)?;
    require(
        verified == report.directions
            && rebound.actors.iter().all(|actor| {
                input
                    .facts
                    .actors
                    .get(&actor.flow)
                    .is_some_and(|active| active.active == actor.active)
            }),
        Rejection::Collateral,
    )?;
    let mut builds = Vec::new();
    for build in &trace.attempts {
        let result = match &build.result {
            Some(Ok(Some(record))) => Ok(record.clone()),
            Some(Err(gap)) => Err(gap.clone()),
            _ => return Err(Rejection::Compilation),
        };
        builds.push(Attempt {
            family: build.family.clone(),
            active: build.active.clone(),
            result,
        });
    }
    let source = &input.graph.source;
    let references = source
        .references
        .iter()
        .map(|(key, value)| {
            let at = &value.mark.location;
            (
                key.clone(),
                (
                    value.expected,
                    value.lookup.clone(),
                    at.path.to_string(),
                    at.span.start,
                    at.span.end,
                ),
            )
        })
        .collect();
    Ok(Reference {
        site: site.clone(),
        builds,
        inventory: raw.inventory.clone(),
        directions: verified,
        calls: input.facts.callees.clone(),
        imports: source.table.imports.clone(),
        aliases: source.table.uses.clone(),
        references,
        excluded: run.excluded.clone(),
    })
}

pub(super) fn compare(before: &Reference, after: &Reference) -> ResultOf<()> {
    require(
        before.site == after.site
            && before.inventory == after.inventory
            && (matches!(before.site.target, Target::Source { .. }) || before.calls == after.calls)
            && before.imports == after.imports
            && before.aliases == after.aliases
            && before.excluded == after.excluded
            && before.builds.len() == after.builds.len(),
        Rejection::Collateral,
    )?;
    if let Target::Source { edit, .. } = before.site.target {
        edit.tables(before, after)?;
    } else if authored(&before.site) {
        authored_delta(before, after)?;
    } else {
        require(
            before.references == after.references && before.directions == after.directions,
            Rejection::Collateral,
        )?;
    }
    let mut changed = false;
    for (a, b) in before.builds.iter().zip(&after.builds) {
        require(
            a.family == b.family && a.active == b.active,
            Rejection::Compilation,
        )?;
        match (&a.result, &b.result) {
            (Ok(old), Ok(new)) => {
                old.check(&before.site, false)?;
                new.check(&after.site, true)?;
                require(
                    old.common == new.common
                        && old.bytes != new.bytes
                        && old.fingerprint == sha256_hex(&old.bytes)
                        && new.fingerprint == sha256_hex(&new.bytes),
                    Rejection::Collateral,
                )?;
                changed = true;
            }
            (Err(a), Err(b)) if a == b => {}
            _ => return Err(Rejection::Compilation),
        }
    }
    require(changed, Rejection::Operand)
}
