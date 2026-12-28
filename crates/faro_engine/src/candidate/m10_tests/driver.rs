//! Private, isolated operational inspections. Portable observations require the complete selector group.
mod cases;
mod claims;
mod lifts;
mod mutants;
mod paths;
mod records;
mod refresh;
mod views;

use super::fixtures::Fixture;
use crate::{
    candidate::{
        Analysis, CheckedModel, DeclId, Stage, Status, analyze,
        binding::k2::tests::cases::{Batch, managed, managed_pair, measure, overlay},
        diagnostics::Location,
        identity::Origin,
        inspection::{
            Access, ClaimRequest, Grants, INVALID, Inspection, LOOKUPS, Probe, ProofOptions,
            RequestError, Scope, Selection, UNAVAILABLE, UNRESOLVED,
        },
        operational::overrides,
    },
    catalog::snapshot::{Change, Revision, Snapshot, Source},
};
pub(in crate::candidate) use records::{registered_input, registered_run};
use std::{collections::BTreeSet, env, path::PathBuf, sync::Arc};

/// One submitted replacement. The ordinal and bytes must match the host inventory.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Replacement {
    occurrence: usize,
    path: String,
    text: Option<String>,
}

impl Replacement {
    fn change(&self) -> Change {
        if self.path == "faro.toml" {
            return Change::Manifest(self.text.clone());
        }
        let path = self.path.clone();
        match &self.text {
            Some(text) => Change::Put(Source {
                path,
                text: text.clone(),
            }),
            None => Change::Delete(path),
        }
    }
}

/// Host-owned exact inputs. Never constructed from submitted change data.
struct Preimage {
    id: &'static str,
    before: Arc<Revision>,
    changes: Vec<Replacement>,
    paired: Option<Snapshot>,
}

impl Preimage {
    fn capture(base: &Snapshot, id: &'static str) -> Result<Self, RequestError> {
        let (asset, after) = cases::inventory(id).ok_or(INVALID)?;
        let before = cases::fixture(base, asset).ok_or(INVALID)?.revision;
        let paired = after
            .map(|name| cases::fixture(base, name).ok_or(INVALID))
            .transpose()?;
        let changes = match (&paired, id) {
            (Some(snapshot), "refresh.privacy.0" | "refresh.privacy.1" | "variant.scratch") => {
                vec![Replacement {
                    occurrence: 0,
                    path: ".faro/a.faro".into(),
                    text: Some(
                        snapshot
                            .revision
                            .files
                            .get("a.faro")
                            .ok_or(INVALID)?
                            .text
                            .clone(),
                    ),
                }]
            }
            _ => vec![],
        };
        Ok(Self {
            id,
            before,
            changes,
            paired,
        })
    }

    fn revision(&self, snapshot: &Snapshot, case: &Case) -> Result<Option<Snapshot>, RequestError> {
        let request_matches = self.id == case.id && self.changes == case.changes;
        measure::driver_gate("test.request-matches", case.id, request_matches);
        if !request_matches {
            return Err(INVALID);
        }
        let preimage = snapshot.revision == self.before;
        measure::driver_gate("test.preimage", case.id, preimage);
        if !preimage {
            return Err(INVALID);
        }
        // Only exact, inventoried managed paths can reach the snapshot API.
        if !case.changes.is_empty() {
            let changes = case
                .changes
                .iter()
                .map(Replacement::change)
                .collect::<Vec<_>>();
            let revised = measure::driver_load("paired.reapply", &changes, || {
                snapshot.with_changes(&changes)
            });
            measure::driver_gate("test.reapply", case.id, revised.is_ok());
            let revised = revised.map_err(|_| INVALID)?;
            let paired = self
                .paired
                .as_ref()
                .is_some_and(|p| p.revision == revised.revision);
            measure::driver_gate("test.paired", case.id, paired);
            if !paired {
                return Err(INVALID);
            }
            return Ok(Some(revised));
        }
        Ok(self.paired.clone())
    }
}

use crate::candidate::operational::mutation::{Comparison, Intent};

struct Case {
    mutation: Option<mutants::Descriptor>,
    paths: Vec<paths::Registered>,
    id: &'static str,
    changes: Vec<Replacement>,
    request: ClaimRequest,
    selection: Selection,
    options: ProofOptions,
    budget: usize,
    origin: Comparison,
    lifts: Vec<Probe>,
}

/// Detached public evidence only. Rejections never carry this value.
#[derive(Debug, Eq, PartialEq)]
struct CaseRecord {
    inspection: Inspection,
    // A copy of the already priced, mandatory status. No unpriced detail.
    outcome: crate::candidate::inspection::operations::changes::Summary,
}
impl CaseRecord {
    fn scoped(inspection: Inspection) -> Result<Self, RequestError> {
        let outcome = inspection.details.summary.ok_or(INVALID)?;
        Ok(Self {
            inspection,
            outcome,
        })
    }
    const fn answer(
        &self,
    ) -> (
        &Inspection,
        crate::candidate::inspection::operations::changes::Summary,
    ) {
        (&self.inspection, self.outcome)
    }
}

impl Case {
    fn targets(&self) -> &[Probe] {
        match &self.request {
            ClaimRequest::All => &[],
            ClaimRequest::Targets(items) | ClaimRequest::Claims(items) => items,
        }
    }
    fn viewers(&self) -> &[Probe] {
        match &self.selection {
            Selection::Targets(items) => items,
            _ => &[],
        }
    }
    fn object(&self) -> &[Probe] {
        match &self.origin {
            Comparison::Edit(probe)
            | Comparison::Navigation(probe)
            | Comparison::Exclusion(probe) => std::slice::from_ref(probe),
            _ => &[],
        }
    }
    fn authorize(&self, access: &Access<'_>) -> Result<bool, RequestError> {
        let mut required = false;
        for (gate, probes) in [
            ("test.authorize-claims", self.targets()),
            ("test.authorize-viewers", self.viewers()),
            ("test.authorize-object", self.object()),
            ("test.authorize-lifts", self.lifts.as_slice()),
        ] {
            let authorized = access.authorize(probes);
            measure::probe_gate(gate, probes, authorized.is_ok());
            authorized?;
            required |= !probes.is_empty();
        }
        if !self.changes.is_empty() || !self.paths.is_empty() || self.mutation.is_some() {
            measure::driver_gate("test.full", self.id, access.full());
            if !access.full() {
                return Err(UNRESOLVED);
            }
        }
        if self.mutation.is_some()
            || mutants::descriptor(self.id).is_some()
            || self.origin == Comparison::Mutation
        {
            mutants::authorize(self)?;
            required = true;
        }
        if !self.paths.is_empty() || paths::designated(self.id).is_some() {
            paths::authorize(self)?;
            required = true;
        }
        measure::driver_gate("test.max-states", self.id, self.options.max_states != 0);
        if let (true, Selection::Targets(items)) = (self.options.max_states != 0, &self.selection) {
            measure::driver_gate("test.targets", self.id, !items.is_empty());
        }
        if self.options.max_states == 0
            || matches!(&self.selection,Selection::Targets(items) if items.is_empty())
            || matches!(&self.selection,Selection::Boundary(ns)|Selection::WithBoundary(ns) if ns.is_empty())
        {
            return Err(INVALID);
        }
        Ok(required)
    }
    fn resolve(
        &self,
        access: &Access<'_>,
        model: &CheckedModel,
        earlier: Option<&CheckedModel>,
    ) -> Result<BTreeSet<DeclId>, RequestError> {
        let ids = lookup(access, model, self.targets())?;
        let focus = access.claim_focus(model, &self.request, &ids);
        measure::driver_gate("test.claim-focus", self.id, focus.is_ok());
        focus?;
        let views = lookup(access, model, self.viewers())?;
        let objects = lookup(access, model, self.object())?;
        if let Some(old) = earlier {
            // A formerly hidden owner or route cannot become a comparison oracle.
            for (gate, probes, targets) in [
                ("test.same-claims", self.targets(), &ids),
                ("test.same-viewers", self.viewers(), &views),
                ("test.same-object", self.object(), &objects),
            ] {
                let same = &lookup(access, old, probes)? == targets;
                measure::driver_gate(gate, self.id, same);
                if !same {
                    return Err(UNRESOLVED);
                }
            }
        }
        let lifted = self.lifted(access, model)?;
        if let Some(old) = earlier {
            let same = self.lifted(access, old)? == lifted;
            measure::driver_gate("test.same-lift", self.id, same);
            if !same {
                return Err(UNRESOLVED);
            }
        }
        if matches!(self.origin, Comparison::Edit(_)) {
            return Err(
                if objects
                    .iter()
                    .flat_map(|id| &id.owners)
                    .any(|owner| matches!(owner.origin, Origin::Product { .. }))
                {
                    RequestError {
                        code: "E_PATTERN_OWNED",
                        message: "Edit the authored pattern application.",
                    }
                } else {
                    INVALID
                },
            );
        }
        Ok(lifted)
    }
    fn lifted(
        &self,
        access: &Access<'_>,
        model: &CheckedModel,
    ) -> Result<BTreeSet<DeclId>, RequestError> {
        measure::resolving_lifts(self.id, || overrides::resolve(access, model, &self.lifts))
    }
}

fn lookup(
    access: &Access<'_>,
    model: &CheckedModel,
    probes: &[Probe],
) -> Result<BTreeSet<DeclId>, RequestError> {
    let before = LOOKUPS.get();
    let found = access.resolve(model, probes);
    measure::resolved(probes, before, found.is_ok());
    found
}

fn run_case(snapshot: Snapshot, grant: Scope, case: &Case) -> Result<CaseRecord, RequestError> {
    let grants = Grants::uniform(grant);
    case.authorize(&Access::intersect(&grants, &case.selection))?;
    let preimage = Preimage::capture(&snapshot, case.id)?;
    run_authorized(snapshot, &grants, &preimage, case)
}

type Pending<'a> = Vec<(
    &'a Analysis,
    Option<crate::candidate::inspection::Assessment<'a>>,
)>;

fn inspect<'a>(
    source: &Snapshot,
    analysis: &'a Analysis,
    grants: &Grants,
    case: &Case,
    journal: &mut records::Journal,
    pending: &mut Pending<'a>,
) -> Result<Inspection, RequestError> {
    measure::inspecting(|| inspect_phase(source, analysis, grants, case, journal, pending))
}

fn inspect_phase<'a>(
    source: &Snapshot,
    analysis: &'a Analysis,
    grants: &Grants,
    case: &Case,
    journal: &mut records::Journal,
    pending: &mut Pending<'a>,
) -> Result<Inspection, RequestError> {
    measure::check("o", "test.model", analysis.result.is_ok());
    if analysis.result.is_err() {
        let view = measure::projecting(grants, &case.selection, None, || {
            analysis.projected(grants, &case.selection)
        })?;
        measure::recording(journal.recording());
        if journal.recording() {
            journal.phase(source, analysis, &view, None);
        } else {
            measure::callback();
            pending.push((analysis, None));
        }
        return Ok(view);
    }
    let inputs = crate::candidate::evidence::Inputs {
        automatic: mutants::automatic(source, case, grants)?,
        operational_grants: Some(grants.clone()),
        intent: Intent::request(
            case.id,
            case.origin.clone(),
            case.selection.clone(),
            if analysis.lifted.is_empty() {
                vec![]
            } else {
                case.lifts.clone()
            },
        ),
        ..crate::candidate::evidence::Inputs::default()
    };
    let proof = measure::assessing_side(grants, &case.request, case.options, || {
        let effects = crate::candidate::inspection::Capability::Effects;
        let (request, options) = (&case.request, case.options);
        analysis.assess_with(&grants.ceiling, request, options, effects, inputs)
    })?;
    assert_eq!(proof.raw.lifted, analysis.lifted);
    assert!(proof.inputs.versions().0.ends_with("/operational-f"));
    let view = if case.paths.is_empty() {
        measure::projecting(grants, &case.selection, Some(grants), || {
            proof.projected(grants, &case.selection)
        })?
    } else {
        paths::inspect(analysis, &proof, case, grants, journal)?
    };
    measure::recording(journal.recording());
    if journal.recording() {
        journal.histories(analysis, &proof, case);
        journal.phase(source, analysis, &view, Some(proof));
    } else {
        measure::callback();
        pending.push((analysis, Some(proof)));
    }
    Ok(view)
}

fn run_authorized(
    snapshot: Snapshot,
    grants: &Grants,
    preimage: &Preimage,
    case: &Case,
) -> Result<CaseRecord, RequestError> {
    run_observed(snapshot, grants, preimage, case, |_, _| {})
}

// The observer stays inside the test harness. Only the detached inspection leaves it.
fn run_observed(
    snapshot: Snapshot,
    grants: &Grants,
    preimage: &Preimage,
    case: &Case,
    mut observe: impl FnMut(&Analysis, Option<crate::candidate::inspection::Assessment<'_>>),
) -> Result<CaseRecord, RequestError> {
    let mut journal = records::Journal::default();
    measure::forwarding(CaseRecord::answer, || {
        run_recorded(
            snapshot,
            grants,
            preimage,
            case,
            &mut journal,
            |analysis, proof| {
                measure::delivered();
                observe(analysis, proof);
            },
        )
    })
}

/// Analyze one input which the driver keeps, and require a usable result.
fn resident(role: &'static str, input: Snapshot) -> Result<Analysis, RequestError> {
    let resident = keep(role, input);
    resident.available().map(|()| resident)
}

/// Analyze one input which the driver keeps, usable or not.
fn keep(role: &'static str, input: Snapshot) -> Analysis {
    measure::window(role, "load");
    let resident = analyze(input);
    measure::recover(&resident);
    let available = resident.available().is_ok();
    measure::driver_available("test.driver-available", role, available);
    resident
}

/// Analyze one input which the driver keeps, then lift what it is asked for.
/// Without a model there is nothing to lift.
fn relaxed([role, lift]: [&'static str; 2], input: Snapshot, lifted: BTreeSet<DeclId>) -> Analysis {
    let cold = keep(role, input);
    if cold.result.is_err() {
        return cold;
    }
    let asked = lifted.clone();
    let relaxed = measure::lifting([role, lift], &asked, || cold.with_lift(lifted));
    let available = relaxed.available().is_ok();
    measure::driver_available("test.driver-available", lift, available);
    relaxed
}

/// Analyze the older input of a pair again, and refresh it to the newer one.
/// The caller requires a usable result.
fn successor(older: Snapshot, after: &Snapshot, case: &Case) -> Result<Analysis, RequestError> {
    let seed = resident("reload-seed", older)?;
    measure::window("successor", "load");
    let refreshed = seed.refresh(Ok(after.clone())).map_err(|_| INVALID)?;
    measure::recover(&refreshed);
    measure::driver_gate("test.refresh", case.id, true);
    let available = refreshed.available().is_ok();
    measure::driver_available("test.driver-available", "successor", available);
    Ok(refreshed)
}

fn run_mutation(
    snapshot: &Snapshot,
    changed: &Snapshot,
    grants: &Grants,
    case: &Case,
    selected: mutants::Descriptor,
    journal: &mut records::Journal,
) -> Result<CaseRecord, RequestError> {
    let result = journal
        .stage(|journal| mutants::inspect(snapshot, changed, grants, case, selected, journal));
    measure::bundled(matches!(result, Err(UNAVAILABLE)));
    result
}

fn invalid_view(
    source: &Snapshot,
    active: &Analysis,
    grants: &Grants,
    case: &Case,
    journal: &mut records::Journal,
) -> Result<CaseRecord, RequestError> {
    let view = active.projected(grants, &case.selection)?;
    journal.invalid_children(active, source, &view);
    journal.phase(source, active, &view, None);
    CaseRecord::scoped(view.priced(case.budget)?)
}

fn run_recorded(
    snapshot: Snapshot,
    grants: &Grants,
    preimage: &Preimage,
    case: &Case,
    journal: &mut records::Journal,
    mut observe: impl FnMut(&Analysis, Option<crate::candidate::inspection::Assessment<'_>>),
) -> Result<CaseRecord, RequestError> {
    let access = Access::intersect(grants, &case.selection);
    let required = case.authorize(&access)?;
    let paired = preimage.revision(&snapshot, case)?;
    if let Some(selected) = case.mutation {
        let changed = paired.as_ref().unwrap_or(&snapshot);
        return run_mutation(&snapshot, changed, grants, case, selected, journal);
    }
    if matches!(case.selection, Selection::Changes) {
        measure::driver_gate("test.paired-present", case.id, paired.is_some());
        if paired.is_none() {
            return Err(INVALID);
        }
    }
    let role = if paired.is_some() { "base" } else { "active" };
    let base = resident(role, snapshot.clone())?;
    let (active, earlier, source) = if let Some(after) = paired {
        let refreshed = successor(snapshot, &after, case)?;
        (refreshed, base.result.as_ref().ok(), after)
    } else {
        (base, None, snapshot)
    };
    active.available()?;
    let empty = std::cell::OnceCell::new();
    let scratch = std::cell::OnceCell::new();
    let repeated = std::cell::OnceCell::new();
    let mut pending = Vec::new();
    let result = journal.stage(|journal| {
        measure::driver_gate("test.model", case.id, active.result.is_ok());
        let Ok(model) = &active.result else {
            measure::driver_gate("test.required", case.id, required);
            if required {
                return Err(UNRESOLVED);
            }
            return invalid_view(&source, &active, grants, case, journal);
        };
        let lifted = case.resolve(&access, model, earlier)?;
        if journal.validation()
            || matches!(case.origin, Comparison::Reinspect | Comparison::Refresh)
                && matches!(case.selection, Selection::Changes)
        {
            let view = measure::projecting(grants, &case.selection, None, || {
                active.projected(grants, &case.selection)
            })?;
            journal.phase(&source, &active, &view, None);
            let priced = measure::priced("current.operational", view, case.budget)?;
            return CaseRecord::scoped(priced);
        }
        if lifted.is_empty() && !matches!(case.origin, Comparison::WhatIf | Comparison::Sensitivity)
        {
            let view = inspect(&source, &active, grants, case, journal, &mut pending)?;
            let priced = measure::priced("parent.operational", view, case.budget)?;
            return CaseRecord::scoped(priced);
        }
        if active.update.is_some() {
            active.projected(grants, &Selection::Changes)?;
        }
        let baseline = inspect(&source, &active, grants, case, journal, &mut pending)?;
        measure::holding(&baseline);
        if matches!(case.origin, Comparison::WhatIf | Comparison::Sensitivity) {
            let roles = ["empty", "empty.lift"];
            let empty = empty.get_or_init(|| relaxed(roles, source.clone(), BTreeSet::new()));
            empty.available()?;
            let ordinary = inspect(&source, empty, grants, case, journal, &mut pending)?;
            assert_eq!(ordinary, baseline, "empty selection changed the baseline");
        }
        let roles = ["scratch", "scratch.lift"];
        let scratch = scratch.get_or_init(|| relaxed(roles, source.clone(), lifted));
        scratch.available()?;
        measure::driver_gate("test.model", case.id, scratch.result.is_ok());
        if let Ok(variant) = &scratch.result {
            case.resolve(&access, variant, earlier)?;
        }
        let projected = inspect(&source, scratch, grants, case, journal, &mut pending);
        if matches!(projected, Err(UNAVAILABLE)) {
            return Err(UNAVAILABLE);
        }
        projected.iter().for_each(measure::holding);
        let repeat = if active.update.is_some() {
            inspect(&source, &active, grants, case, journal, &mut pending)?
        } else {
            let repeated = repeated.get_or_init(|| keep("repeat", source.clone()));
            repeated.available()?;
            inspect(&source, repeated, grants, case, journal, &mut pending)?
        };
        assert_eq!(baseline, repeat, "scratch lift altered the baseline");
        let mut variant = projected?;
        let earlier = variant.details.operations.len();
        crate::candidate::inspection::operations::changes::compare(&baseline, &mut variant);
        measure::compared_view(&variant, earlier);
        let priced = measure::priced("comparison.operational", variant, case.budget)?;
        CaseRecord::scoped(priced)
    });
    measure::bundled(matches!(result, Err(UNAVAILABLE)));
    if !matches!(result, Err(UNAVAILABLE)) {
        for (analysis, proof) in pending {
            observe(analysis, proof);
        }
    }
    result
}

fn selectors() -> Option<(PathBuf, String)> {
    let group = env::var_os("M10_GROUP");
    let run = env::var_os("M10_RUN");
    let output = env::var_os("M10_OUTPUT");
    match (group, run, output) {
        (None, None, None) => None,
        (Some(group), Some(run), Some(output)) => {
            assert_eq!(group, "f");
            let run = run.into_string().expect("ASCII run ID");
            assert!(
                run.len() == 32
                    && run
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            );
            let dir = PathBuf::from(output);
            assert_eq!(dir.canonicalize().unwrap().as_os_str(), dir.as_os_str());
            assert_eq!(
                dir.file_name().unwrap().to_str(),
                Some(format!("m10-f-{run}").as_str())
            );
            let meta = dir.symlink_metadata().unwrap();
            assert!(meta.is_dir());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(meta.permissions().mode() & 0o777, 0o700);
            }
            assert!(dir.read_dir().unwrap().next().is_none());
            Some((dir, run))
        }
        _ => panic!("M10_GROUP, M10_RUN and M10_OUTPUT must be supplied together"),
    }
}

type Site = (usize, u32, u32, usize, u32, u32);

fn pair([positive, negative]: [Snapshot; 2], digests: [&str; 2], path: &str, expected: [Site; 3]) {
    assert_eq!(positive.revision.digest, digests[0]);
    assert_eq!(negative.revision.digest, digests[1]);
    let valid = analyze(positive);
    assert_eq!(valid.status().expect("unexpected refusal"), Status::Checked);
    assert!(valid.result.unwrap().facts.warnings.is_empty());

    let revision = negative.revision.clone();
    let invalid = analyze(negative);
    assert_eq!(
        invalid.status().expect("unexpected refusal"),
        Status::Invalid(Stage::Static)
    );
    let Err(crate::candidate::CheckFailure::Language(errors)) = invalid.result else {
        panic!("negative checked")
    };
    let [issue] = errors.issues.as_slice() else {
        panic!("expected exactly one diagnostic")
    };
    assert_eq!(issue.stage, Stage::Static);
    assert_eq!(issue.code, "E_UNKNOWN_OUTCOME_TAG");
    let site = |loc: &Location| {
        assert_eq!(loc.revision, revision);
        assert_eq!(loc.path.as_ref(), path);
        assert!(loc.operation.is_none());
        let range = &loc.utf16;
        (
            loc.span.start,
            range.start.line,
            range.start.character,
            loc.span.end,
            range.end.line,
            range.end.character,
        )
    };
    let found = std::iter::once(&issue.primary)
        .chain(issue.related_sites())
        .map(site)
        .collect::<Vec<_>>();
    assert_eq!(found, expected);
}

#[test]
fn registered() {
    let output = selectors();
    let fixture = Fixture::new("first-spec");
    let base = Snapshot::load(&fixture.0).unwrap();
    pair(
        cases::checkout(&base),
        [
            "f5fcaeb4eabc8e7a3723fc7f031e27d626bcc22d4e06758abc59e0ef1d9277c6",
            "841890fde8c2b5bf97d06e1f23ae698ab9ab1f1131b730c6d6edff28cd92f0ab",
        ],
        "app/commerce/checkout.faro",
        [
            (3213, 122, 9, 3269, 122, 65),
            (2892, 113, 4, 2909, 113, 21),
            (1600, 61, 7, 1613, 61, 20),
        ],
    );
    pair(
        cases::handlers(&base),
        [
            "3098f973c0098b3eeeb2e732099d1356c27b2e581059e2479e4161fe17015511",
            "68144b34905cd1daa38bcd0d51359b75d9e74ec1431326336f6076f1c62ffdc8",
        ],
        "app/ledger.faro",
        [
            (1284, 63, 14, 1301, 63, 31),
            (1126, 57, 24, 1128, 57, 26),
            (945, 46, 7, 951, 46, 13),
        ],
    );
    lifts::controls(&base);
    let native = claims::controls(&base);
    records::comparisons(&base);
    views::controls(&base);
    refresh::controls(&base);
    mutants::propagation(&base);
    mutants::eligibility(&base);
    paths::lineage(&base);
    paths::executions(&base);
    claims::vacuity(&base);
    records::write_frames(&base, output, native.as_deref());
}

/// Exact suffix from the frozen owner asset, dropping only its namespace.
pub(super) fn extended_capture(template: &Snapshot) -> [Snapshot; 2] {
    use crate::catalog::snapshot::Origin as SourceOrigin;
    const SUFFIX: &str = "pub type HoldKey = opaque
pub type TwinKey = opaque
pub datastore commerce_db: relational {
  schema holds_one { [pk] hold_id: HoldKey }
  schema holds_two { [pk] hold_id: HoldKey }
  pub schema orders {
    [pk] order_id: Uuid
    hold_id: Fk<commerce_db.holds_two(hold_id)>
  }
}
";
    assert_eq!(SUFFIX.len(), 282);
    ["held", "held.two"].map(|asset| {
        let input = cases::pinned(template, asset);
        let text = &input.revision.files["a.faro"].text;
        assert!(text.len() == 623 && text.ends_with('\n'));
        let change = Change::Put(Source {
            path: ".faro/a.faro".into(),
            text: format!("{text}{SUFFIX}"),
        });
        let edits = [change];
        let extended = overlay(&input, &edits, "extend", || input.with_changes(&edits)).unwrap();
        let new = &extended.revision;
        assert_eq!(new.origin, SourceOrigin::Overlay);
        assert!(new.catalog.is_some());
        assert_eq!(new.catalog, template.revision.catalog);
        assert_eq!(new.root, template.revision.root);
        assert_eq!(new.manifest, input.revision.manifest);
        assert_eq!(new.files.len(), 1);
        assert_eq!(
            &new.files["a.faro"].text[855..898],
            "hold_id: Fk<commerce_db.holds_two(hold_id)>"
        );
        extended
    })
}

/// Every direct authorization of the capture, each with the inputs which its
/// host prepares.
pub(super) fn capture_controls(
    template: &super::CaptureTemplate,
    record: &mut measure::Directs<'_>,
) {
    use crate::candidate::operational::mutation::{Rejection, Rule};
    use Rejection::{Authority, Context, Refused, Revision};
    use measure::Made::Rebuilt;
    let original = &template.0;
    let owner = cases::OWNERS
        .iter()
        .find(|o| o.id == "variant.lift")
        .unwrap();
    let registered = owner.submitted(vec![]);
    let grants = owner.grants();
    let ([held, two], fixtures) = managed_pair(original, || {
        [
            cases::pinned(original, "held"),
            cases::pinned(original, "held.two"),
        ]
    });
    registered
        .authorize(&Access::intersect(&grants, &registered.selection))
        .unwrap();
    let preimage = Preimage::capture(original, owner.id).unwrap();
    assert!(preimage.revision(&held, &registered).unwrap().is_none());
    let ordinary = || mutants::proposal(owner.id, Rule::Capture);
    // The original pair is admitted once before anything is recorded.
    let (admitted, admission) =
        managed(|| overrides::direct_capture(None, ordinary(), &held, &two, &grants, false));
    admitted.unwrap();
    let ([before, after], extension) = managed(|| extended_capture(original));
    let extension = extension.iter().filter(|batch| batch.operation == "extend");
    let extension: Vec<_> = extension.collect();
    let lift = || {
        let mut proposal = ordinary();
        proposal.id = "k2.lift.capture";
        proposal
    };
    let assets = [
        ("held", &held),
        ("held.two", &two),
        ("extended-before", &before),
        ("extended-after", &after),
    ];
    // A submitted input which is not one of the assets has its own batch.
    let mut run = |label, permit: bool, proposal, sides: [&Snapshot; 2], rights: &Grants, own| {
        let own: Option<&Batch> = own;
        let [a, b] = sides;
        let other = a.revision != held.revision;
        let other = other.then(|| (a.revision == after.revision, extension.as_slice()));
        let mut prepared = prepared_inputs(fixtures.iter().chain(&admission), other, own);
        let permitted = permit.then(|| template.expected().map(|made| made.revision));
        if let Some([before, after]) = &permitted {
            prepared.extend([("base", Rebuilt(before)), ("after", Rebuilt(after))]);
        }
        let input = measure::Authorization {
            label,
            base: original,
            assets,
            prepared,
            sides,
            permitted: permitted.as_ref(),
            grants: rights,
        };
        let template = permit.then_some(template);
        let omit = label == "lift-hit";
        let direct = |proposal| overrides::direct_capture(template, proposal, a, b, rights, omit);
        record(input, proposal, Box::new(direct))
    };
    let (first, pair) = ([&held, &two], [&before, &after]);
    run("lift-registered", false, ordinary(), first, &grants, None).unwrap();
    run("lift-clean", true, lift(), pair, &grants, None).unwrap();
    let mut missing = lift();
    missing.origin = Comparison::Mutation;
    missing.ordered.clear();
    let mut wrong = lift();
    wrong.ordered.clear();
    for (label, permit, proposal, sides, why) in [
        ("lift-hit", true, lift(), pair, Refused),
        ("lift-unpermitted-context", false, lift(), pair, Context),
        ("lift-unpermitted-id", false, missing, pair, Revision),
        ("lift-cross-id", true, ordinary(), pair, Context),
        ("lift-cross-original", true, ordinary(), first, Context),
        ("lift-wrong-lift", true, wrong, pair, Context),
    ] {
        let found = run(label, permit, proposal, sides, &grants, None);
        assert_eq!(found, Err(why), "{label}");
    }
    let (scratch, rebuilt) = managed(|| scratch_capture(&after));
    let (edited, edit) = managed(|| edited_capture(&after));
    for (label, sides, own) in [
        ("lift-swapped", [&after, &before], None),
        ("lift-scratch", [&before, &scratch], rebuilt.first()),
        ("lift-edit", [&before, &edited], edit.first()),
    ] {
        assert_eq!(run(label, true, lift(), sides, &grants, own), Err(Revision));
    }
    for (label, narrow) in narrowed(&grants) {
        assert_eq!(
            run(label, true, lift(), pair, &narrow, None),
            Err(Authority)
        );
    }
}

/// The rights of the capture, each time with one of them taken away.
fn narrowed(grants: &Grants) -> [(&'static str, Grants); 9] {
    let none = crate::candidate::inspection::FileRights::Only(BTreeSet::new());
    let with = |change: &dyn Fn(&mut Grants)| {
        let mut narrow = grants.clone();
        change(&mut narrow);
        narrow
    };
    [
        ("lift-narrow", Grants::uniform(Scope::Public)),
        ("lift-scope-ceiling", with(&|g| g.ceiling = Scope::Public)),
        ("lift-scope-before", with(&|g| g.before = Scope::Public)),
        ("lift-scope-after", with(&|g| g.after = Scope::Public)),
        ("lift-scope-current", with(&|g| g.current = Scope::Public)),
        ("lift-file-ceiling", with(&|g| g.files.0 = none.clone())),
        ("lift-file-before", with(&|g| g.files.1 = none.clone())),
        ("lift-file-after", with(&|g| g.files.2 = none.clone())),
        ("lift-file-current", with(&|g| g.files.3 = none.clone())),
    ]
}

/// The inputs which the host prepares for one direct authorization.
fn prepared_inputs<'a>(
    batches: impl Iterator<Item = &'a Batch>,
    extension: Option<(bool, &[&'a Batch])>,
    own: Option<&'a Batch>,
) -> Vec<(&'static str, measure::Made<'a>)> {
    use measure::Made::Edited;
    let made = batches.map(Edited);
    let mut prepared: Vec<_> = ["base", "after", "after"].into_iter().zip(made).collect();
    assert_eq!(prepared.len(), 3);
    if let Some((swapped, batches)) = extension {
        let roles = if swapped {
            ["after", "base"]
        } else {
            ["base", "after"]
        };
        let made = batches.iter().copied().map(Edited);
        prepared.extend(roles.into_iter().zip(made));
    }
    prepared.extend(own.map(|batch| ("after", Edited(batch))));
    prepared
}

fn scratch_capture(after: &Snapshot) -> Snapshot {
    let scratch = overlay(after, &[], "scratch", || after.with_changes(&[])).unwrap();
    assert_eq!(scratch.revision.digest, after.revision.digest);
    let origin = crate::catalog::snapshot::Origin::Scratch;
    assert_eq!(scratch.revision.origin, origin);
    scratch
}

fn edited_capture(after: &Snapshot) -> Snapshot {
    let mut text = after.revision.files["a.faro"].text.clone();
    text.replace_range(381..382, "3");
    let edits = [Change::Put(Source {
        path: ".faro/a.faro".into(),
        text,
    })];
    overlay(after, &edits, "edit", || after.with_changes(&edits)).unwrap()
}
