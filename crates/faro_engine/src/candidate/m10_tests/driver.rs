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
        diagnostics::Location,
        identity::Origin,
        inspection::{
            Access, ClaimRequest, Grants, INVALID, Inspection, Probe, ProofOptions, RequestError,
            Scope, Selection, UNRESOLVED,
        },
        operational::overrides,
    },
    catalog::snapshot::{Change, Revision, Snapshot, Source},
};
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
        if !request_matches || snapshot.revision != self.before {
            return Err(INVALID);
        }
        // Only exact, inventoried managed paths can reach the snapshot API.
        if !case.changes.is_empty() {
            let changes = case
                .changes
                .iter()
                .map(Replacement::change)
                .collect::<Vec<_>>();
            let revised = snapshot.with_changes(&changes).map_err(|_| INVALID)?;
            if self
                .paired
                .as_ref()
                .is_none_or(|p| p.revision != revised.revision)
            {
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
        for probes in [
            self.targets(),
            self.viewers(),
            self.object(),
            self.lifts.as_slice(),
        ] {
            access.authorize(probes)?;
            required |= !probes.is_empty();
        }
        if (!self.changes.is_empty() || !self.paths.is_empty() || self.mutation.is_some())
            && !access.full()
        {
            return Err(UNRESOLVED);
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
        let ids = access.resolve(model, self.targets())?;
        access.claim_focus(model, &self.request, &ids)?;
        let views = access.resolve(model, self.viewers())?;
        let objects = access.resolve(model, self.object())?;
        if let Some(old) = earlier {
            // A formerly hidden owner or route cannot become a comparison oracle.
            for (probes, targets) in [
                (self.targets(), &ids),
                (self.viewers(), &views),
                (self.object(), &objects),
            ] {
                if &access.resolve(old, probes)? != targets {
                    return Err(UNRESOLVED);
                }
            }
        }
        let lifted = overrides::resolve(access, model, &self.lifts)?;
        if let Some(old) = earlier
            && overrides::resolve(access, old, &self.lifts)? != lifted
        {
            return Err(UNRESOLVED);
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
}

fn run_case(snapshot: Snapshot, grant: Scope, case: &Case) -> Result<CaseRecord, RequestError> {
    let grants = Grants::uniform(grant);
    case.authorize(&Access::intersect(&grants, &case.selection))?;
    let preimage = Preimage::capture(&snapshot, case.id)?;
    run_authorized(snapshot, &grants, &preimage, case)
}

fn inspect(
    source: &Snapshot,
    analysis: &Analysis,
    grants: &Grants,
    case: &Case,
    journal: &mut records::Journal,
    observe: &mut impl FnMut(&Analysis, Option<crate::candidate::inspection::Assessment<'_>>),
) -> Result<Inspection, RequestError> {
    if analysis.result.is_err() {
        let view = analysis.projected(grants, &case.selection)?;
        if journal.recording() {
            journal.phase(source, analysis, &view, None);
        } else {
            observe(analysis, None);
        }
        return Ok(view);
    }
    let proof = analysis.assess_with(
        &grants.ceiling,
        &case.request,
        case.options,
        crate::candidate::inspection::Capability::Effects,
        crate::candidate::evidence::Inputs {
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
        },
    )?;
    assert_eq!(proof.raw.lifted, analysis.lifted);
    assert!(proof.inputs.versions().0.ends_with("/operational-f"));
    let view = if case.paths.is_empty() {
        proof.projected(grants, &case.selection)?
    } else {
        paths::inspect(analysis, &proof, case, grants, journal)?
    };
    if journal.recording() {
        journal.histories(analysis, &proof, case);
        journal.phase(source, analysis, &view, Some(proof));
    } else {
        observe(analysis, Some(proof));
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
    observe: impl FnMut(&Analysis, Option<crate::candidate::inspection::Assessment<'_>>),
) -> Result<CaseRecord, RequestError> {
    run_recorded(
        snapshot,
        grants,
        preimage,
        case,
        &mut records::Journal::default(),
        observe,
    )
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
        return mutants::inspect(
            &snapshot,
            paired.as_ref().unwrap_or(&snapshot),
            grants,
            case,
            selected,
            journal,
        );
    }
    if matches!(case.selection, Selection::Changes) && paired.is_none() {
        return Err(INVALID);
    }
    let base = analyze(snapshot.clone());
    let (active, earlier, source) = if let Some(after) = paired {
        let refreshed = analyze(snapshot)
            .refresh(Ok(after.clone()))
            .map_err(|_| INVALID)?;
        (refreshed, base.result.as_ref().ok(), after)
    } else {
        (base, None, snapshot)
    };
    let Ok(model) = &active.result else {
        if required {
            return Err(UNRESOLVED);
        }
        let view = active.projected(grants, &case.selection)?;
        journal.invalid_children(&active, &source, &view);
        journal.phase(&source, &active, &view, None);
        return CaseRecord::scoped(view.priced(case.budget)?);
    };
    let lifted = case.resolve(&access, model, earlier)?;
    if journal.validation()
        || matches!(case.origin, Comparison::Reinspect | Comparison::Refresh)
            && matches!(case.selection, Selection::Changes)
    {
        let view = active.projected(grants, &case.selection)?;
        journal.phase(&source, &active, &view, None);
        return CaseRecord::scoped(view.priced(case.budget)?);
    }
    if lifted.is_empty() && !matches!(case.origin, Comparison::WhatIf | Comparison::Sensitivity) {
        return CaseRecord::scoped(
            inspect(&source, &active, grants, case, journal, &mut observe)?.priced(case.budget)?,
        );
    }
    if active.update.is_some() {
        active.projected(grants, &Selection::Changes)?;
    }
    let baseline = inspect(&source, &active, grants, case, journal, &mut observe)?;
    if matches!(case.origin, Comparison::WhatIf | Comparison::Sensitivity) {
        let empty = analyze(source.clone()).with_lift(BTreeSet::new());
        let ordinary = inspect(&source, &empty, grants, case, journal, &mut observe)?;
        assert_eq!(ordinary, baseline, "empty selection changed the baseline");
    }
    let scratch = analyze(source.clone()).with_lift(lifted);
    if let Ok(variant) = &scratch.result {
        case.resolve(&access, variant, earlier)?;
    }
    let projected = inspect(&source, &scratch, grants, case, journal, &mut observe);
    drop(scratch);
    let repeat = if active.update.is_some() {
        inspect(&source, &active, grants, case, journal, &mut observe)?
    } else {
        inspect(
            &source,
            &analyze(source.clone()),
            grants,
            case,
            journal,
            &mut observe,
        )?
    };
    assert_eq!(baseline, repeat, "scratch lift altered the baseline");
    let mut variant = projected?;
    crate::candidate::inspection::operations::changes::compare(&baseline, &mut variant);
    CaseRecord::scoped(variant.priced(case.budget)?)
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
    assert_eq!(valid.status(), Status::Checked);
    assert!(valid.result.unwrap().facts.warnings.is_empty());

    let revision = negative.revision.clone();
    let invalid = analyze(negative);
    assert_eq!(invalid.status(), Status::Invalid(Stage::Static));
    let Err(errors) = invalid.result else {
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
