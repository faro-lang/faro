//! Consuming revision and verification identity controls on frozen pairs.
use super::{
    Analysis, Change, ClaimRequest, Grants, Inspection, ProofOptions, Scope, Selection, Snapshot,
    Source, analyze, cases, records::Run,
};
use crate::{
    candidate::{
        CheckFailure,
        fixtures::Temp,
        inspection::{
            COMPILES, EXPLORES, FileRights, Identity, LOOKUPS, Setting, Validation, Verdict,
            operations::changes::{Comparison, Pair},
            operations::paths::{Action, Operation},
        },
        operational::events::Cause,
        refresh::{ChangeKind, Inputs},
    },
    catalog::snapshot::{LoadError, Origin},
    check::e3::model::operational::Channel,
};
use std::{collections::BTreeMap, fs};

fn work() -> (usize, usize) {
    (COMPILES.get(), EXPLORES.get())
}

fn fresh(
    analysis: &Analysis,
    options: ProofOptions,
) -> crate::candidate::inspection::Assessment<'_> {
    let before = work();
    let proof = analysis
        .assess_operational(&Scope::Full, &ClaimRequest::All, options)
        .expect("current assessment");
    let after = work();
    assert!(
        after.0 > before.0 && after.1 > before.1,
        "expected fresh compile and search"
    );
    proof
}

fn changes(current: &Analysis) -> Inspection {
    current
        .inspect_authorized(
            &Grants::uniform(Scope::Full),
            &Selection::Changes,
            usize::MAX,
        )
        .expect("authorized changes")
}

/// Compare actual parse counts with independent exact path, byte and context eligibility.
pub(super) fn refreshed(before: Snapshot, after: &Snapshot) -> Analysis {
    let original = before.revision.clone();
    let old = analyze(before);
    let a = &original;
    let b = &after.revision;
    let checked = match &old.result {
        Ok(_) => true,
        Err(CheckFailure::Language(_)) => false,
        Err(CheckFailure::Refused(reason)) => panic!("previous input refused: {reason:?}"),
    };
    let compatible = checked
        && a.catalog == b.catalog
        && a.root == b.root
        && (a.catalog.is_some() || a.origin == b.origin);
    let same = a == b;
    let hits = if compatible && a.manifest == b.manifest {
        b.files
            .iter()
            .filter(|(p, text)| a.files.get(*p) == Some(*text))
            .count()
    } else {
        0
    };
    let prior = work();
    let current = old
        .refresh(Ok(after.clone()))
        .expect("consumed prior resident");
    if let Err(CheckFailure::Refused(reason)) = &current.result {
        panic!("current input refused: {reason:?}");
    }
    let view = changes(&current);
    assert_eq!(prior, work());
    if let Ok(model) = &current.result {
        assert_eq!(&model.graph.catalog.0, b);
        let info = view.details.refresh.unwrap();
        assert_eq!(info.parses, Some((hits, b.files.len() - hits)));
        assert_eq!(info.same_source, compatible.then_some(same));
        if !compatible {
            assert!(
                info.same_model.is_none()
                    && info.same_ownership.is_none()
                    && view.details.impacts.is_empty()
            );
        }
    } else {
        assert!(matches!(current.result, Err(CheckFailure::Language(_))));
        assert!(matches!(view.status, Validation::Invalid(_)));
        assert!(view.verdict.is_none() && view.details.refresh.is_none());
        assert!(
            view.details.claims.is_empty()
                && view.details.impacts.is_empty()
                && view.details.operations.is_empty()
        );
    }
    current
}

fn ack(current: &Analysis, path: &str, offset: usize, line: u32) -> (Inputs, Inspection) {
    let proof = fresh(current, ProofOptions::default());
    ack_event(proof.raw.operational.as_ref().unwrap(), path, offset);
    let view = proof
        .inspect(&Scope::Full, &Selection::All, usize::MAX)
        .expect("proof locations");
    assert_eq!(view.verdict, Some(Verdict::Violated));
    assert!(view.presence.unknowns && view.presence.violations);
    let op = view
        .details
        .operations
        .iter()
        .find_map(|op| match op {
            Operation::Event(event) if event.action == Action::Call(Channel::Ok) => Some(event),
            _ => None,
        })
        .expect("projected paid event");
    let site = op.occurrence.as_ref().unwrap().site.as_ref().unwrap();
    assert_eq!(site.path, path);
    assert_eq!((site.start, site.end), (offset, offset + 16));
    assert_eq!(
        (site.utf16.start.line, site.utf16.start.character),
        (line, 16)
    );
    assert_eq!((site.utf16.end.line, site.utf16.end.character), (line, 32));
    let rev = &proof.raw.input.graph.catalog.0;
    for site in view
        .details
        .diagnostics
        .iter()
        .flat_map(|d| d.primary.iter().chain(&d.related))
        .chain(view.details.claims.iter().flat_map(|c| {
            c.site.iter().chain(
                c.witnesses
                    .iter()
                    .flat_map(|w| w.primary.iter().chain(&w.related)),
            )
        }))
        .chain(
            view.details
                .declarations
                .iter()
                .filter_map(|d| d.site.as_ref()),
        )
    {
        let file = &rev.files[&site.path];
        assert_eq!(
            site.utf16,
            file.utf16(faro_syntax::diag::Span::new(site.start, site.end))
        );
    }
    if path != "app/orders.faro" {
        assert!(!format!("{view:?}").contains("app/orders.faro"));
    }
    (proof.inputs, view)
}

fn ack_event(report: &crate::candidate::operational::report::Report, path: &str, offset: usize) {
    let delivery = report
        .events
        .deliveries
        .iter()
        .find(|d| d.accepted)
        .expect("delivery");
    let policy = &report.directions.policies[&delivery.family];
    let actor = &policy.actors[0];
    let step = &actor.steps[0];
    assert_eq!(step.step.name(), "handle_msg");
    assert_eq!(step.call.owner.name(), "ack");
    assert_eq!(step.call.site, (path.into(), offset, offset + 16));
    let handler = step.handlers.values().next().expect("broker catch");
    assert_eq!(handler.site.site.0.as_ref(), path);
    assert_eq!(handler.site.owner, step.step);
    assert_eq!(handler.site.site.1, offset + 27);
    let broker = policy.effects[&(0, 0)]
        .broker
        .as_ref()
        .expect("broker operation");
    assert_eq!(broker.role, "ack");
    let dispatch = policy.driver.as_ref().unwrap().broker.as_ref().unwrap();
    assert_eq!(dispatch.role, "consume");
    assert_eq!(dispatch.product, broker.product);
    assert_eq!(broker.product.site.0.as_ref(), path);
    let node = delivery.destination.expect("admitted");
    let model = report.runs[&delivery.family].admission.as_ref().unwrap();
    let machine = broker.machine;
    let effect = report
        .events
        .edges
        .iter()
        .find(|edge| {
            edge.family == delivery.family
                && edge.parent == node
                && edge.actor == 0
                && edge.cause == Cause::Call(Channel::Ok)
        })
        .expect("executed ack");
    let index = usize::from(effect.after.machine_states[machine][0]);
    assert_eq!(
        model.machines[machine].states[index].trim_matches('\''),
        "Acked"
    );
    assert_eq!(effect.after.machine_counters[machine][0][0], 1);
    let disposition = effect
        .operands
        .as_ref()
        .unwrap()
        .disposition
        .as_ref()
        .unwrap();
    assert_eq!(
        disposition
            .remote
            .get(&(vec!["message_broker".into()], vec![])),
        Some(&true)
    );
}
fn moved(base: &Snapshot) {
    let old_path = "app/orders.faro";
    let moved_path = "app/orders/mod.faro";
    let mut before = input(base, "transport.ack");
    let initial = analyze(before.clone());
    let (mut original, first) = ack(&initial, old_path, 932, 44);
    let (mut repeat, second) = ack(&initial, old_path, 932, 44);
    assert_eq!(first, second);
    let db = initial
        .result
        .as_ref()
        .unwrap()
        .graph
        .source
        .table
        .declarations
        .keys()
        .find(|id| id.name() == "orders_db")
        .unwrap();
    original.context_controls(&mut repeat, db);
    for (name, offset, line) in [
        ("ack.move", 932, 44),
        ("ack.unicode", 943, 45),
        ("ack.space", 945, 45),
        ("ack.docs", 939, 45),
        ("ack.eof", 939, 45),
    ] {
        let after = input(base, name);
        assert_ne!(before.revision, after.revision);
        let warm = refreshed(before, &after);
        let delta = changes(&warm);
        let summary = delta.details.refresh.unwrap();
        assert_eq!(summary.parses, Some((1, 1)));
        assert_eq!(summary.same_model, Some(true));
        if name == "ack.docs" {
            assert!(delta.details.impacts.iter().any(|r| {
                r.review
                    && r.definition
                        .path
                        .last()
                        .is_some_and(|p| p.name == "broker_durable")
            }));
        }
        let (actual, view) = ack(&warm, moved_path, offset, line);
        let (cold, cold_view) = ack(&analyze(after.clone()), moved_path, offset, line);
        assert_eq!(actual, cold);
        assert_eq!(view, cold_view);
        assert_eq!(original, actual, "structural inputs {name}");
        assert!(original.same_claims(&actual), "moved identity {name}");
        let repeated = warm.refresh(Ok(after.clone())).expect("warm repeat");
        let equal = changes(&repeated).details.refresh.unwrap();
        assert_eq!(equal.parses, Some((2, 0)));
        assert_eq!(equal.same_source, Some(true));
        assert_eq!(ack(&repeated, moved_path, offset, line), (actual, view));
        before = after;
    }
}

fn occurrence(base: &Snapshot) {
    let a = input(base, "occurrence");
    let b = input(base, "occurrence.unicode");
    let old = analyze(a.clone());
    let new = refreshed(a, &b);
    Inputs::transition_controls(old.result.as_ref().unwrap(), new.result.as_ref().unwrap());
    assert!(
        fresh(&old, ProofOptions::default())
            .inputs
            .same_claims(&fresh(&new, ProofOptions::default()).inputs)
    );
}

fn caps(base: &Snapshot) {
    let a = input(base, "bounds.states_2");
    let b = input(base, "bounds.states_3");
    assert_eq!(a.revision, b.revision);
    let prior = analyze(a.clone());
    let old = fresh(
        &prior,
        ProofOptions {
            max_states: 2,
            ..ProofOptions::default()
        },
    );
    assert_eq!(old.raw.status, crate::candidate::evidence::Status::Unknown);
    let current = refreshed(a, &b);
    let new = fresh(
        &current,
        ProofOptions {
            max_states: 3,
            ..ProofOptions::default()
        },
    );
    assert_eq!(new.raw.status, crate::candidate::evidence::Status::Proved);
    assert!(!old.inputs.shares_claim(&new.inputs));
}

pub(super) fn standalone(base: &Snapshot) -> Snapshot {
    let managed = input(base, "held");
    let isolated = Temp::new();
    fs::rename(
        isolated.dir.join("faro.toml"),
        isolated.dir.join("saved.toml"),
    )
    .unwrap();
    let path = isolated.dir.join("a.faro");
    fs::write(&path, &managed.revision.files["a.faro"].text).unwrap();
    let single = Snapshot::standalone(&path).expect("isolated single-file input");
    assert_eq!(single.revision.origin, Origin::Standalone);
    assert_eq!(
        single.revision.digest,
        "d318fc33dc11d7baffd0a5e6b030ad15ea3562a0c887db0d38de25b75433994d"
    );
    assert!(single.revision.catalog.is_none() && single.revision.manifest.is_none());
    assert!(managed.revision.catalog.is_some() && managed.revision.manifest.is_some());
    assert_ne!(single.revision.root, managed.revision.root);
    assert_eq!(single.revision.files, managed.revision.files);
    single
}

fn source_kinds(base: &Snapshot) {
    let managed = input(base, "held");
    let single = standalone(base);
    for (a, b) in [(&managed, &single), (&single, &managed)] {
        let old = analyze(a.clone());
        let next = refreshed(a.clone(), b);
        let change = changes(&next);
        assert!(change.restricted);
        assert_eq!(change.details.refresh.unwrap().parses, Some((0, 1)));
        assert!(
            !fresh(&old, ProofOptions::default())
                .inputs
                .shares_claim(&fresh(&next, ProofOptions::default()).inputs)
        );
    }
}

pub(super) fn unreadable() -> Result<Snapshot, LoadError> {
    let unreadable = Temp::new();
    fs::write(unreadable.dir.join(".faro/bad.faro"), [0xff]).unwrap();
    Snapshot::load(&unreadable.dir)
}

fn loads(base: &Snapshot) {
    let ack = input(base, "transport.ack");
    let errors = [
        (
            ack.with_changes(&[Change::Manifest(None)]),
            LoadError::Missing,
            "E_NO_CATALOG",
        ),
        (unreadable(), LoadError::Unreadable, "E_CATALOG_LOAD"),
    ];
    for (loaded, expected, code) in errors {
        let old = analyze(ack.clone());
        let before = work();
        let failed = old.refresh(loaded).err().expect("load failed");
        assert_eq!(failed, expected);
        assert_eq!(failed.code(), code);
        assert_eq!(work(), before);
    }
}

fn catalog(base: &Snapshot) {
    let ack = input(base, "transport.ack");
    let other = input(base, "ack.catalog");
    for (before, after) in [(&ack, &other), (&other, &ack)] {
        let old = analyze(before.clone());
        let new = refreshed(before.clone(), after);
        assert_eq!(changes(&new).details.refresh.unwrap().parses, Some((0, 2)));
        assert!(
            fresh(&old, ProofOptions::default())
                .inputs
                .same_claims(&fresh(&new, ProofOptions::default()).inputs)
        );
    }
    let deleted = input(base, "ack.deleted");
    let less = refreshed(ack.clone(), &deleted);
    inventory_delta(&changes(&less), true);
    let summary = changes(&less).details.refresh.unwrap();
    assert_eq!(summary.parses, Some((1, 0)));
    assert_eq!(summary.same_model, Some(false));
    let restored = refreshed(deleted, &ack);
    inventory_delta(&changes(&restored), false);
    assert_eq!(
        changes(&restored).details.refresh.unwrap().parses,
        Some((1, 1))
    );
    ack_check(&restored);
    for (asset, code, path, start) in [
        (
            "ack.language",
            "E_UNSUPPORTED_FARO_VERSION",
            "faro.toml",
            34,
        ),
        ("ack.standard", "E_UNSUPPORTED_STD_VERSION", "faro.toml", 69),
        (
            "ack.no_policy",
            "E_UNRESOLVED_SYMBOL",
            "app/orders.faro",
            49,
        ),
        ("ack.diagnostic", "E_DUPLICATE_ATTR", "broken.faro", 25),
        ("ack.comment", "E_DUPLICATE_ATTR", "broken.faro", 33),
    ] {
        let after = input(base, asset);
        let old = if asset == "ack.comment" {
            input(base, "ack.diagnostic")
        } else {
            ack.clone()
        };
        let bad = refreshed(old, &after);
        let invalid = changes(&bad);
        let d = invalid.details.diagnostics.first().unwrap();
        assert_eq!(d.code, code);
        let site = d.primary.as_ref().expect("current failure site");
        assert_eq!((site.path.as_str(), site.start), (path, start));
        assert!(
            bad.assess_operational(&Scope::Full, &ClaimRequest::All, ProofOptions::default())
                .is_err()
        );
        let restored = refreshed(after, &ack);
        assert_eq!(
            changes(&restored).details.refresh.unwrap().parses,
            Some((0, 2))
        );
        ack_check(&restored);
    }
}

fn ack_check(current: &Analysis) {
    let (proof, view) = ack(current, "app/orders.faro", 932, 44);
    assert!(proof.complete());
    assert!(view.presence.violations && view.presence.unknowns);
}

fn revoked(base: &Snapshot) {
    let before = input(base, "rights");
    let after = input(base, "rights.private");
    let full = Grants::uniform(Scope::Full);
    let mut local = full.clone();
    local.current = Scope::Local("B".into());
    local.files.3 = FileRights::Only(["b.faro".to_owned()].into());
    for (a, b) in [(&before, &after), (&after, &before)] {
        let pair =
            Pair::install(a.clone(), b.clone(), full.clone()).expect("trusted authority change");
        let project = |rights: &Grants| {
            pair.project(a, b, b, rights)
                .unwrap()
                .priced(usize::MAX)
                .unwrap()
        };
        let trusted = project(&full);
        assert!(
            trusted.details.declarations.iter().any(|d| d
                .owner
                .path
                .last()
                .is_some_and(|p| p.name == "shared"))
        );
        let reduced = project(&local);
        assert!(reduced.restricted);
        assert_eq!(
            reduced.details.summary.unwrap().comparison,
            Comparison::Incomplete
        );
        assert!(
            reduced
                .details
                .refresh
                .as_ref()
                .unwrap()
                .same_source
                .is_none()
        );
        let shown = &reduced.details.declarations;
        let name =
            |d: &crate::candidate::inspection::Origin| d.owner.path.last().unwrap().name.clone();
        let permit = shown
            .iter()
            .find(|d| name(d) == "permit")
            .expect("jointly visible premise");
        assert!(permit.site.is_none());
        assert!(
            shown
                .iter()
                .any(|d| name(d) == "private_b"
                    && d.site.as_ref().is_some_and(|s| s.path == "b.faro"))
        );
        assert!(
            shown
                .iter()
                .all(|d| !matches!(name(d).as_str(), "shared" | "private_a"))
        );
        for missing in 0..4 {
            let mut revoked = full.clone();
            let mut files = [
                FileRights::All,
                FileRights::All,
                FileRights::All,
                FileRights::All,
            ];
            files[missing] = FileRights::Only(["b.faro".to_owned()].into());
            revoked.files = files.into();
            let paired = project(&revoked);
            let rows = &paired.details.declarations;
            for name in ["shared", "private_a", "permit"] {
                assert!(
                    rows.iter()
                        .any(|o| end(&o.owner) == name && o.site.is_none())
                );
            }
            assert!(rows.iter().any(|o| end(&o.owner) == "private_b"
                && o.site.as_ref().is_some_and(|s| s.path == "b.faro")));
            assert!(paired.restricted && paired.details.operations.is_empty());
        }
        let locked = Pair::install(a.clone(), b.clone(), local.clone()).expect("limited original");
        let widened = locked
            .project(a, b, b, &full)
            .unwrap()
            .priced(usize::MAX)
            .unwrap();
        assert_eq!(widened.details, reduced.details);
    }
}

fn paired_surfaces(base: &Snapshot) {
    let full = Grants::uniform(Scope::Full);
    let mut limited = full.clone();
    limited.current = Scope::Local("View".into());
    let controls = [
        ("surface.public", "surface", Comparison::Incomplete),
        ("surface", "surface.rename", Comparison::Stale),
        ("surface", "surface.invalid", Comparison::Invalid),
    ];
    for (a, b, expected) in controls {
        let old = super::views::fixture(base, a);
        let new = super::views::fixture(base, b);
        let pair = Pair::install(old.clone(), new.clone(), full.clone()).unwrap();
        let current = if expected == Comparison::Stale {
            &old
        } else {
            &new
        };
        let projected = pair
            .project(&old, &new, current, &limited)
            .expect("authorized comparison");
        let view = projected.priced(usize::MAX).unwrap();
        assert_eq!(view.details.summary.unwrap().comparison, expected);
        assert!(view.restricted && view.verdict.is_none() && view.details.operations.is_empty());
        super::views::paired_review(&view);
        let display = format!("{:?}", view.details);
        for denied in [
            "Private",
            "Sealed",
            "sealed.faro",
            "historical core",
            "stale remedy",
        ] {
            assert!(!display.contains(denied), "{denied}");
        }
        if expected == Comparison::Invalid {
            assert!(view.details.declarations.is_empty() && view.details.impacts.is_empty());
            assert_eq!(view.status, Validation::Invalid(None));
        } else {
            assert!(display.contains("VisibleOwner73") && display.contains("view.faro"));
        }
        let unknown = super::views::fixture(base, "surface.nested");
        let trusted = pair
            .project(&old, &new, current, &full)
            .unwrap()
            .priced(usize::MAX)
            .unwrap();
        if expected != Comparison::Invalid {
            assert!(
                trusted
                    .details
                    .declarations
                    .iter()
                    .any(|d| end(&d.owner) == "PrivateOwner73"
                        && d.site.as_ref().is_some_and(|s| s.path == "sealed.faro"))
            );
            checked_sites(&view, &new);
            checked_sites(&trusted, &new);
        }
        let retained = Pair::install(old.clone(), new.clone(), limited.clone()).unwrap();
        assert_eq!(
            retained
                .project(&old, &new, current, &full)
                .unwrap()
                .priced(usize::MAX)
                .unwrap()
                .details,
            view.details
        );
        let prior = (work(), LOOKUPS.get());
        assert_eq!(
            pair.project(&old, &unknown, current, &limited)
                .unwrap_err()
                .code,
            "E_INVALID_REQUEST"
        );
        assert_eq!(
            pair.project(&unknown, &new, current, &limited)
                .unwrap_err()
                .code,
            "E_INVALID_REQUEST"
        );
        assert_eq!(prior, (work(), LOOKUPS.get()));
    }
}

fn paired_files(base: &Snapshot) {
    let a = input(base, "transport.ack");
    let b = input(base, "ack.move");
    let full = Grants::uniform(Scope::Full);
    let pair = Pair::install(a.clone(), b.clone(), full.clone()).unwrap();
    let mut granted = full.clone();
    let visible = |before: bool, after: bool| {
        FileRights::Only(
            [
                before.then_some("app/orders.faro".to_owned()),
                after.then_some("app/orders/mod.faro".to_owned()),
            ]
            .into_iter()
            .flatten()
            .collect(),
        )
    };
    let project = |rights: &Grants| {
        pair.project(&a, &b, &b, rights)
            .unwrap()
            .priced(usize::MAX)
            .unwrap()
    };
    granted.files.0 = visible(true, true);
    let permitted = project(&granted);
    let links = &permitted.details.dependencies;
    assert!(links.iter().any(|link| {
        link.target.path.last().is_some_and(|p| p.name == "ack")
            && link
                .site
                .as_ref()
                .is_some_and(|s| s.path == "app/orders/mod.faro" && (s.start, s.end) == (932, 948))
    }));
    for slot in 0..4 {
        for allowed in [visible(true, false), visible(false, true)] {
            let mut denied = full.clone();
            let mut files = [
                FileRights::All,
                FileRights::All,
                FileRights::All,
                FileRights::All,
            ];
            files[slot] = allowed;
            denied.files = files.into();
            let reduced = project(&denied);
            assert!(
                reduced
                    .details
                    .dependencies
                    .iter()
                    .all(|d| d.site.is_none())
            );
            assert!(
                reduced
                    .details
                    .declarations
                    .iter()
                    .all(|d| d.site.is_none())
            );
            assert!(reduced.restricted);
            let display = format!("{reduced:?}");
            assert!(
                !display.contains("app/orders.faro") && !display.contains("app/orders/mod.faro")
            );
        }
    }
}

/// Independent phase six controls run before either registered output mode.
pub(super) fn controls(base: &Snapshot) {
    moved(base);
    occurrence(base);
    caps(base);
    source_kinds(base);
    loads(base);
    catalog(base);
    revoked(base);
    paired_surfaces(base);
    paired_files(base);
    replacements(base);
}
/// Frozen replacement batches over an already verified parent snapshot.
pub(super) fn input(base: &Snapshot, asset: &str) -> Snapshot {
    if asset.starts_with("surface") || asset.starts_with("policy") {
        return super::views::fixture(base, asset);
    }
    if let Some((digest, files)) = additional_sources(asset) {
        return cases::managed_fixture(base, digest, files).unwrap();
    }
    let put = |name: &str, text: &str| {
        Change::Put(Source {
            path: format!(".faro/{name}"),
            text: text.into(),
        })
    };
    let Some((parent, digest, edits)) = overlay(asset, &put) else {
        return cases::fixture(base, asset).expect("existing frozen input");
    };
    replace_batch(base, parent, digest, &edits)
}
fn overlay(
    asset: &str,
    put: &impl Fn(&str, &str) -> Change,
) -> Option<(&'static str, &'static str, Vec<Change>)> {
    Some(match asset {
        "ack.unicode" => (
            "ack.move",
            "d5e3446b796f4fb209f600c381a14f2643b9aa50a1bff3ec67200d33c1e3cd0b",
            vec![put("app/orders/mod.faro", ACK_UNICODE)],
        ),
        "ack.space" => (
            "ack.move",
            "6e8e78c5119967ac5c4420af101ac0d9335c83e93b686bd9babf24b07a2f8c08",
            vec![put("app/orders/mod.faro", ACK_SPACE)],
        ),
        "ack.docs" => (
            "ack.move",
            "38cfe6bab2187feac0cceb5ec69f1496ad95d15d02836756ae5a01325abd0d7f",
            vec![put("app/orders/mod.faro", ACK_DOCS)],
        ),
        "ack.eof" => (
            "ack.move",
            "366f11abab882dc78c372aaa5aaf7cb9fc406a3554e12cb6025a499526437073",
            vec![put("app/orders/mod.faro", ACK_EOF)],
        ),
        "ack.catalog" => (
            "transport.ack",
            "1bb49187037c9bb986654ae1a274068606d8d80ed9f2212324cfbec41ea15c41",
            vec![Change::Manifest(Some(
                r#"[catalog]
name = "coupons-alt"
faro = "0.3"
root = ".faro"

[libs]
std = "0.3"
"#
                .into(),
            ))],
        ),
        "ack.language" => (
            "transport.ack",
            "b06767ced4c7b8b39243e4982c95406285d426f9ea51152aa1d7718454259a4f",
            vec![Change::Manifest(Some(
                r#"[catalog]
name = "coupons"
faro = "0.2"
root = ".faro"

[libs]
std = "0.3"
"#
                .into(),
            ))],
        ),
        "ack.standard" => (
            "transport.ack",
            "de66bc7d9ce4881ad934aa3350c30a5293f01f0e5724a9785749906612772d4c",
            vec![Change::Manifest(Some(
                r#"[catalog]
name = "coupons"
faro = "0.3"
root = ".faro"

[libs]
std = "0.2"
"#
                .into(),
            ))],
        ),
        "ack.deleted" => (
            "transport.ack",
            "a2f1abc59afaa70cac7694c54eddf2f4604e720cac5ef96130cd919bfffa5e40",
            vec![Change::Delete(".faro/app/orders.faro".into())],
        ),
        "ack.no_policy" => (
            "transport.ack",
            "ae8fe7f1d8bbaf41ce1485c108f4ddf8513bca29464cdb2024846e6b66b8ff68",
            vec![Change::Delete(".faro/app/platform/policies.faro".into())],
        ),
        "ack.diagnostic" => (
            "transport.ack",
            "49f486b664dbab80d8f346f66a3b750db833c7659fb94360a33ca80bd1c7bb36",
            vec![put("broken.faro", ACK_DIAGNOSTIC)],
        ),
        "ack.comment" => (
            "transport.ack",
            "e8588c35700b1aab32d797c8deacc417eb97a77b7e4b8a9340a39f7b16498f2c",
            vec![put("broken.faro", ACK_COMMENT)],
        ),
        _ => return occurrence_batch(asset, put),
    })
}
fn occurrence_batch(
    asset: &str,
    put: &impl Fn(&str, &str) -> Change,
) -> Option<(&'static str, &'static str, Vec<Change>)> {
    Some(match asset {
        "occurrence" => (
            "held",
            "7002f4eaa169b09701ffd7aa05f674f8bc728e00c363f25ef89fa4d2cfbb88a4",
            vec![put("a.faro", OCCURRENCE)],
        ),
        "occurrence.unicode" => (
            "held",
            "d8dc0c7c30222052d314caa34d86e13d3abb8846ac0f8a9674f764f4c1471de6",
            vec![put("a.faro", OCCURRENCE_UNICODE)],
        ),

        _ => return None,
    })
}
fn replace_batch(base: &Snapshot, parent: &str, digest: &str, edits: &[Change]) -> Snapshot {
    let before = cases::fixture(base, parent).expect("frozen parent");
    let after = before.with_changes(edits).expect("managed refresh input");
    assert_eq!(after.revision.digest, digest);
    let mut expected = before
        .revision
        .files
        .iter()
        .map(|(p, s)| (p.as_str(), s.text.as_str()))
        .collect::<BTreeMap<_, _>>();
    let mut manifest = before.revision.manifest.as_ref().map(|m| m.text.as_str());
    for edit in edits {
        match edit {
            Change::Delete(p) => {
                expected.remove(p.strip_prefix(".faro/").unwrap()).unwrap();
            }
            Change::Put(s) => {
                expected.insert(s.path.strip_prefix(".faro/").unwrap(), s.text.as_str());
            }
            Change::Manifest(m) => manifest = m.as_deref(),
            _ => panic!("unregistered refresh"),
        }
    }
    assert_eq!(after.revision.catalog, before.revision.catalog);
    assert_eq!(after.revision.root, before.revision.root);
    assert_eq!(after.revision.origin, before.revision.origin);
    assert_eq!(
        after.revision.manifest.as_ref().map(|m| m.text.as_str()),
        manifest
    );
    assert!(
        after
            .revision
            .files
            .iter()
            .map(|(p, s)| (p.as_str(), s.text.as_str()))
            .eq(expected)
    );
    after
}

const ACK_UNICODE: &str = r#"// π 🙂
namespace App::Orders

use std::bus::message
use App::Platform::Policies::standard_database as global_database
use App::Platform::Policies::{reliable_events as events}

relaxations {
  broker_durable: "Acknowledged publishes survive broker failover."
}

struct OrderCreatedEvent {
  order_id: Uuid
}

[...global_database]
datastore orders_db: relational {
}

[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]
@message OrderCreated {
  payload: OrderCreatedEvent
}

component worker {
  port handle(msg: OrderCreated::Payload)
  port observe()
}

[
  invokes: worker.handle,
  slots: OrderCreated.Lifecycle,
  dispatch: OrderCreated.consume,
  max_events: 1,
  max_duplicates: 0,
  recurring: false,
]
source inbox

[enforces: [OrderCreated::NoSilentDrop]]
flow process_order for worker.handle {
  concurrency {
    max_actors: 1,
  }
  steps {
    handle_msg: OrderCreated.ack() catch { 'BrokerUnavailable' => return ok() }
      return ok()
  }
}
"#;
const ACK_SPACE: &str = r#"// π 🙂
namespace App::Orders

use std::bus::message
use App::Platform::Policies::standard_database as global_database
use App::Platform::Policies::{reliable_events as events}

relaxations {
  broker_durable: "Acknowledged publishes survive broker failover."
}

struct OrderCreatedEvent {
  order_id: Uuid
}

[...global_database]
datastore orders_db: relational {
}

[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]
@message OrderCreated {
  payload: OrderCreatedEvent
}

component worker {
  port handle(msg: OrderCreated::Payload)
  port observe()
}

[
  invokes: worker.handle,
  slots: OrderCreated.Lifecycle,
  dispatch: OrderCreated.consume,
  max_events: 1,
  max_duplicates: 0,
  recurring: false,
]
source inbox

[enforces: [OrderCreated::NoSilentDrop]]
flow process_order for worker.handle {
  concurrency {
    max_actors: 1,
  }
    steps {
    handle_msg: OrderCreated.ack() catch { 'BrokerUnavailable' => return ok() }
      return ok()
  }
}
"#;
const ACK_DOCS: &str = r#"// π 🙂
namespace App::Orders

use std::bus::message
use App::Platform::Policies::standard_database as global_database
use App::Platform::Policies::{reliable_events as events}

relaxations {
  broker_durable: "Assume persistence after broker failover."
}

struct OrderCreatedEvent {
  order_id: Uuid
}

[...global_database]
datastore orders_db: relational {
}

[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]
@message OrderCreated {
  payload: OrderCreatedEvent
}

component worker {
  port handle(msg: OrderCreated::Payload)
  port observe()
}

[
  invokes: worker.handle,
  slots: OrderCreated.Lifecycle,
  dispatch: OrderCreated.consume,
  max_events: 1,
  max_duplicates: 0,
  recurring: false,
]
source inbox

[enforces: [OrderCreated::NoSilentDrop]]
flow process_order for worker.handle {
  concurrency {
    max_actors: 1,
  }
    steps {
    handle_msg: OrderCreated.ack() catch { 'BrokerUnavailable' => return ok() }
      return ok()
  }
}
"#;
const ACK_EOF: &str = r#"// π 🙂
namespace App::Orders

use std::bus::message
use App::Platform::Policies::standard_database as global_database
use App::Platform::Policies::{reliable_events as events}

relaxations {
  broker_durable: "Assume persistence after broker failover."
}

struct OrderCreatedEvent {
  order_id: Uuid
}

[...global_database]
datastore orders_db: relational {
}

[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]
@message OrderCreated {
  payload: OrderCreatedEvent
}

component worker {
  port handle(msg: OrderCreated::Payload)
  port observe()
}

[
  invokes: worker.handle,
  slots: OrderCreated.Lifecycle,
  dispatch: OrderCreated.consume,
  max_events: 1,
  max_duplicates: 0,
  recurring: false,
]
source inbox

[enforces: [OrderCreated::NoSilentDrop]]
flow process_order for worker.handle {
  concurrency {
    max_actors: 1,
  }
    steps {
    handle_msg: OrderCreated.ack() catch { 'BrokerUnavailable' => return ok() }
      return ok()
  }
}"#;
const ACK_DIAGNOSTIC: &str = r"namespace Broken
[rank:1,rank:2] lock gate
";
const ACK_COMMENT: &str = r"namespace Broken
// 🪶
[rank:1,rank:2] lock gate
";
const OCCURRENCE: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {
 port run()
 port start()
 port finish()
 [states:['First','Second','Third'],initial:'First'] machine M {
  'First' -> 'Second' on start
  'Second' -> 'Third' on finish
 }
}
flow f for c.run { concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps { a:c.start() b:c.finish() return ok() } }
"#;
const OCCURRENCE_UNICODE: &str = r#"// 🧭 Δ
namespace A
relaxations { nc: "No interrupted actor." }
component c {
 port run()
 port start()
 port finish()
 [states:['First','Second','Third'],initial:'First'] machine M {
  'First' -> 'Second' on start
  'Second' -> 'Third' on finish
 }
}
flow f for c.run { concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps { a:c.start() b:c.finish() return ok() } }
"#;

const B_ALIAS_APP_ORDERS_FARO: &str = "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as emit_events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...emit_events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n";
const B_ALIAS_APP_PLATFORM_POLICIES_FARO: &str = "namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n";
const B_DANGLING_APP_ORDERS_FARO: &str = "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as emit_events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n";
const B_DEFAULT4_APP_ORDERS_FARO: &str = "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n[...events(), relaxed_by: [broker_durable]]\n@message Submitted {\n  payload: OrderCreatedEvent\n}\n";
const B_DEFAULT4_APP_PLATFORM_POLICIES_FARO: &str = "namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 4) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n";
const B_EXPLICIT3_APP_ORDERS_FARO: &str = "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n[...events(attempts: 3), relaxed_by: [broker_durable]]\n@message Submitted {\n  payload: OrderCreatedEvent\n}\n";
const B_EXPLICIT6_APP_ORDERS_FARO: &str = "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n[...events(attempts: 6), relaxed_by: [broker_durable]]\n@message Submitted {\n  payload: OrderCreatedEvent\n}\n";
const B_FIXED_APP_ORDERS_FARO: &str = "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 6, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n";
const B_INLINE_APP_ORDERS_FARO: &str = "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n";
const B_TERMINAL_APP_ORDERS_FARO: &str = "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), terminal: true, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n";
const ACK_DANGLING_APP_ORDERS_FARO: &str = "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, terminal: true, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.ack() catch { 'BrokerUnavailable' => return ok() }\n      return ok()\n  }\n}\n";
const ORDER_A_FARO: &str = "namespace A\nrelaxations { nc: \"No interrupted actor.\" }\n[rank:1] lock first\n[rank:2] lock second\ncomponent c { port run() [acquires:[first,second], releases:[second,first]] port both() }\nflow f for c.run { concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {x:c.both() return ok()} }\n";
const ORDER_REVERSE_A_FARO: &str = "namespace A\nrelaxations { nc: \"No interrupted actor.\" }\n[rank:1] lock first\n[rank:2] lock second\ncomponent c { port run() [acquires:[first,second], releases:[first,second]] port both() }\nflow f for c.run { concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {x:c.both() return ok()} }\n";
const PAY_KEY_APP_PAY_FARO: &str = "namespace App::Pay\nuse std::props::no_active_obligations\n\nrelaxations {\n  clock_ok: \"Clocks agree.\"\n  unused: \"Unrelated.\"\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id, account],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id, account], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n";
const PAY_KEY_OTHER_FARO: &str =
    "namespace Other\nrelaxations { elsewhere: \"Outside checkout.\" }\n";
const PAY_PIN_APP_PAY_FARO: &str = "namespace App::Pay\nuse std::props::no_active_obligations\n\nrelaxations {\n  clock_ok: \"Clocks agree.\"\n  unused: \"Unrelated.\"\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [other_psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n";
const PAY_REVERSE_APP_PAY_FARO: &str = "namespace App::Pay\nuse std::props::no_active_obligations\n\nrelaxations {\n  clock_ok: \"Clocks agree.\"\n  unused: \"Unrelated.\"\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [account, id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [account, id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n";
const TIMER_GATE_A_FARO: &str = "namespace A\nrelaxations {r: \"First.\" s: \"Second.\"}\ncomponent c {port run() port other() port tick()\n [states: ['Ready','Expired']] machine M {\n [unless_relaxed_by: [r, s]] expire: 'Ready' -> 'Expired' on timer(close)\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts: [g], relaxed_by: [r, s], crash_model: none(relaxed_by: s)} steps {a: c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts: [f], relaxed_by: [r, s], crash_model: none(relaxed_by: [r, s])} steps {b: c.tick() return ok()}}\n";
const TOPIC_APP_FARO: &str = "namespace App\nuse std::bus::message\nrelaxations {\n  pub broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n[relaxed_by: [broker_durable]]\npub @message Topic\n";
const TOPIC_APP_TOPIC_FARO: &str = "namespace App::Topic\npub obligation Pending\n";
const TOPIC_READER_FARO: &str = "namespace Reader\nimport App as Owner\nimport App::Topic as Nested\n[check: always] invariant inactive { !obligation.active(Owner::Topic::Pending) }\ncomponent c { port run() port tick() }\n[enforces: [inactive]] flow f for c.run { concurrency { max_actors: 1 } steps { t:c.tick() return ok() } }\n";
const TOPIC_AMBIGUOUS_READER_FARO: &str = "namespace Reader\nimport App as Owner\nimport App::Topic as Nested\n[check: always] invariant inactive { !obligation.active(App::Topic::Pending) }\ncomponent c { port run() port tick() }\n[enforces: [inactive]] flow f for c.run { concurrency { max_actors: 1 } steps { t:c.tick() return ok() } }\n";
const TOPIC_NESTED_READER_FARO: &str = "namespace Reader\nimport App as Owner\nimport App::Topic as Nested\n[check: always] invariant inactive { !obligation.active(Nested::Pending) }\ncomponent c { port run() port tick() }\n[enforces: [inactive]] flow f for c.run { concurrency { max_actors: 1 } steps { t:c.tick() return ok() } }\n";
const TRANSPORT_WEB_NO_VERIFIER_A_FARO: &str = "namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: none]\n\n[\n  signature: none,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n";
const TRANSPORT_WEB_NO_WINDOW_A_FARO: &str = "namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256]\n\n[\n  signature: hmac_sha256,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n";
const WEB_DANGLING_A_FARO: &str = "namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256]\n\n[\n  signature: none,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n\ncomponent verifier {\n  port submit(msg: Paid::Payload)\n}\nflow verify_paid for verifier.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    check_it: Paid.verify_signature(input.msg) catch { 'InvalidSignature' => return ok() }\n      return ok()\n  }\n}\n";
const WEB_USED_A_FARO: &str = "namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256]\n\n[\n  signature: hmac_sha256,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n\ncomponent verifier {\n  port submit(msg: Paid::Payload)\n}\nflow verify_paid for verifier.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    check_it: Paid.verify_signature(input.msg) catch { 'InvalidSignature' => return ok() }\n      return ok()\n  }\n}\n";
fn additional_sources(asset: &str) -> Option<(&'static str, cases::Sources)> {
    Some(match asset {
        "B.alias" => (
            "be1ef309670aa6fa2310506d83966a9666b7468cdc7da18a3e2e1e26adea051d",
            &[
                ("app/orders.faro", B_ALIAS_APP_ORDERS_FARO),
                (
                    "app/platform/policies.faro",
                    B_ALIAS_APP_PLATFORM_POLICIES_FARO,
                ),
            ],
        ),
        "B.dangling" => (
            "59e694f2559a7049aca776a6ffdd253c4b1efd0ffaae4650a1e6f80a93b55260",
            &[
                ("app/orders.faro", B_DANGLING_APP_ORDERS_FARO),
                (
                    "app/platform/policies.faro",
                    B_ALIAS_APP_PLATFORM_POLICIES_FARO,
                ),
            ],
        ),
        "B.default4" => (
            "6c15685f12825cfae041b89b3fee41a5b64aa8589f3d65cc3748763e49838f2d",
            &[
                ("app/orders.faro", B_DEFAULT4_APP_ORDERS_FARO),
                (
                    "app/platform/policies.faro",
                    B_DEFAULT4_APP_PLATFORM_POLICIES_FARO,
                ),
            ],
        ),
        "B.explicit3" => (
            "a0ae62be3707d1a026d123d76a6db1c0903b2506104a30be0cdaf89b7961bf4d",
            &[
                ("app/orders.faro", B_EXPLICIT3_APP_ORDERS_FARO),
                (
                    "app/platform/policies.faro",
                    B_ALIAS_APP_PLATFORM_POLICIES_FARO,
                ),
            ],
        ),
        "B.explicit3default4" => (
            "f0258058f4f8e46a272505a08cbdc7668cd8879051bd70981dd716d3e82c0e61",
            &[
                ("app/orders.faro", B_EXPLICIT3_APP_ORDERS_FARO),
                (
                    "app/platform/policies.faro",
                    B_DEFAULT4_APP_PLATFORM_POLICIES_FARO,
                ),
            ],
        ),
        "B.explicit6" => (
            "e5c239e4cf3959e94c93676a62c49b5173b56ee157cb17fa5ce061fd65b871ca",
            &[
                ("app/orders.faro", B_EXPLICIT6_APP_ORDERS_FARO),
                (
                    "app/platform/policies.faro",
                    B_ALIAS_APP_PLATFORM_POLICIES_FARO,
                ),
            ],
        ),
        "B.fixed" => (
            "146622fa23054cb4a11683a1ba195f7e62dbfe2b245b6bd637698daa513468b1",
            &[
                ("app/orders.faro", B_FIXED_APP_ORDERS_FARO),
                (
                    "app/platform/policies.faro",
                    B_ALIAS_APP_PLATFORM_POLICIES_FARO,
                ),
            ],
        ),
        "B.inline" => (
            "d89bade2ef3dd71a5e4d74a2d62845c29b01748e51a7b464b2c616148580bc0f",
            &[
                ("app/orders.faro", B_INLINE_APP_ORDERS_FARO),
                (
                    "app/platform/policies.faro",
                    B_ALIAS_APP_PLATFORM_POLICIES_FARO,
                ),
            ],
        ),
        "B.shared" => (
            "8786ad7017356c84ddfdb7be4d71d52058a5c54e7fb8860edf7ce3456a84ad5c",
            &[
                ("app/orders.faro", B_DEFAULT4_APP_ORDERS_FARO),
                (
                    "app/platform/policies.faro",
                    B_ALIAS_APP_PLATFORM_POLICIES_FARO,
                ),
            ],
        ),
        _ => return execution_sources(asset),
    })
}
fn execution_sources(asset: &str) -> Option<(&'static str, cases::Sources)> {
    Some(match asset {
        "B.terminal" => (
            "85fda032b91e08e56ad0adc47fe95dea2964ecd7c6ecf419102e883a6df46a45",
            &[
                ("app/orders.faro", B_TERMINAL_APP_ORDERS_FARO),
                (
                    "app/platform/policies.faro",
                    B_ALIAS_APP_PLATFORM_POLICIES_FARO,
                ),
            ],
        ),
        "ack.dangling" => (
            "1449ccef8482099cf0ba6c57c15cea5f1ba1a05cabef6c71b0353a6448272181",
            &[
                ("app/orders.faro", ACK_DANGLING_APP_ORDERS_FARO),
                (
                    "app/platform/policies.faro",
                    B_ALIAS_APP_PLATFORM_POLICIES_FARO,
                ),
            ],
        ),
        "order" => (
            "a7b47a94fe56cd41eff4f1064f9409a8259f91cacfbc4877eec21eb9342d9672",
            &[("a.faro", ORDER_A_FARO)],
        ),
        "order.reverse" => (
            "c86a0926e18135aebff930c32975354e2cda86a0f8c5fffced141b4ebc6e47c0",
            &[("a.faro", ORDER_REVERSE_A_FARO)],
        ),
        "pay.key" => (
            "245ab452a1b6de9183ae34ea3db9f5ade099b6cd611ef60a35bc3e39b3122775",
            &[
                ("app/pay.faro", PAY_KEY_APP_PAY_FARO),
                ("other.faro", PAY_KEY_OTHER_FARO),
            ],
        ),
        "pay.pin" => (
            "b55968d092130ce63ee308f9adf5fd7eaf360f20dba6c0c228da1045ad6550bd",
            &[
                ("app/pay.faro", PAY_PIN_APP_PAY_FARO),
                ("other.faro", PAY_KEY_OTHER_FARO),
            ],
        ),
        "pay.reverse" => (
            "ac4ec70d284d48342a161107d05e8fd9e59bf9660091ad698598af97a6d3e19e",
            &[
                ("app/pay.faro", PAY_REVERSE_APP_PAY_FARO),
                ("other.faro", PAY_KEY_OTHER_FARO),
            ],
        ),
        "timer.gate" => (
            "b0d2a356332354b6f177b6dfe1a1a59a1997de8874ccc5aa482f18d4725e2eeb",
            &[("a.faro", TIMER_GATE_A_FARO)],
        ),
        "topic" => (
            "bbb24a7a84ecac24cc40db6829e8644bde923c1e9801f5c944663292ddcd2a2b",
            &[
                ("app.faro", TOPIC_APP_FARO),
                ("app/topic.faro", TOPIC_APP_TOPIC_FARO),
                ("reader.faro", TOPIC_READER_FARO),
            ],
        ),
        "topic.ambiguous" => (
            "cc854f052a2a9d0dfe3aaf46c6a7544730149ed520198519526738e986923f0f",
            &[
                ("app.faro", TOPIC_APP_FARO),
                ("app/topic.faro", TOPIC_APP_TOPIC_FARO),
                ("reader.faro", TOPIC_AMBIGUOUS_READER_FARO),
            ],
        ),
        "topic.nested" => (
            "326495d37471abd2b6d40e8bf2c0883daaa06bd2cd69ecce1e894d93429334f4",
            &[
                ("app.faro", TOPIC_APP_FARO),
                ("app/topic.faro", TOPIC_APP_TOPIC_FARO),
                ("reader.faro", TOPIC_NESTED_READER_FARO),
            ],
        ),
        "transport.web_no_verifier" => (
            "afb24d6c9f3cd07c61c4630680cc18a6819b2949793a70356e7ce6cf589b392e",
            &[("a.faro", TRANSPORT_WEB_NO_VERIFIER_A_FARO)],
        ),
        "transport.web_no_window" => (
            "de369b1bfdfea2622cb9dbd57af03cd4f35665c1b65ae943b3b7a57ed21fea43",
            &[("a.faro", TRANSPORT_WEB_NO_WINDOW_A_FARO)],
        ),
        "web.dangling" => (
            "a39b460c8d564d9b327bd26063f33e6d7bfa52757d917eb5a6d69cef1425389c",
            &[("a.faro", WEB_DANGLING_A_FARO)],
        ),
        "web.used" => (
            "a1088b0c43cf690f484d13ffd08d9dce9e48371d91b7f5e0a0d31e05db506543",
            &[("a.faro", WEB_USED_A_FARO)],
        ),
        _ => return None,
    })
}
type Batch = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
const REPLACEMENTS: &[Batch] = &[
    (
        "refresh.active.0",
        "pay.inline",
        "pay.inline.inactive",
        &[".faro/app/pay.faro"],
    ),
    (
        "refresh.alias.0",
        "B.spread",
        "B.alias",
        &[".faro/app/orders.faro"],
    ),
    (
        "refresh.alias.1",
        "B.alias",
        "B.dangling",
        &[".faro/app/orders.faro"],
    ),
    (
        "refresh.alias.2",
        "B.dangling",
        "B.spread",
        &[".faro/app/orders.faro"],
    ),
    (
        "refresh.default.0",
        "B.shared",
        "B.default4",
        &[".faro/app/platform/policies.faro"],
    ),
    (
        "refresh.explicit.0",
        "B.shared",
        "B.explicit3",
        &[".faro/app/orders.faro"],
    ),
    (
        "refresh.explicit.1",
        "B.explicit3",
        "B.explicit6",
        &[".faro/app/orders.faro"],
    ),
    (
        "refresh.explicitDefault.0",
        "B.explicit3",
        "B.explicit3default4",
        &[".faro/app/platform/policies.faro"],
    ),
    (
        "refresh.fixed.0",
        "B.inline",
        "B.fixed",
        &[".faro/app/orders.faro"],
    ),
    (
        "refresh.gate.0",
        "timer.both",
        "timer.gate",
        &[".faro/a.faro"],
    ),
    (
        "refresh.keys.0",
        "pay.key",
        "pay.reverse",
        &[".faro/app/pay.faro"],
    ),
    (
        "refresh.notation.0",
        "pay.inline",
        "pay.spread",
        &[".faro/app/pay.faro"],
    ),
    (
        "refresh.ordered.0",
        "order",
        "order.reverse",
        &[".faro/a.faro"],
    ),
    (
        "refresh.pinned.0",
        "pay.inline",
        "pay.pin",
        &[".faro/app/pay.faro"],
    ),
    (
        "refresh.pinned.1",
        "pay.pin",
        "pay.inline",
        &[".faro/app/pay.faro"],
    ),
    (
        "refresh.policy.0",
        "policy",
        "policy.duplicate",
        &[".faro/app/orders.faro"],
    ),
    (
        "refresh.policy.1",
        "policy.duplicate",
        "policy",
        &[".faro/app/orders.faro"],
    ),
    (
        "refresh.privacy.0",
        "rights",
        "rights.private",
        &[".faro/a.faro"],
    ),
    (
        "refresh.privacy.1",
        "rights.private",
        "rights",
        &[".faro/a.faro"],
    ),
    (
        "refresh.private.0",
        "surface.public",
        "surface",
        &[".faro/sealed.faro"],
    ),
    (
        "refresh.private.1",
        "surface",
        "surface.nested",
        &[".faro/sealed.faro"],
    ),
    (
        "refresh.private.2",
        "surface.nested",
        "surface.rename",
        &[".faro/sealed.faro"],
    ),
    (
        "refresh.private.3",
        "surface.rename",
        "surface.invalid",
        &[".faro/sealed.faro"],
    ),
    (
        "refresh.private.4",
        "surface.invalid",
        "surface",
        &[".faro/sealed.faro"],
    ),
    (
        "refresh.spread.0",
        "B.inline",
        "B.spread",
        &[".faro/app/orders.faro"],
    ),
    (
        "refresh.terminal.0",
        "B.spread",
        "B.terminal",
        &[".faro/app/orders.faro"],
    ),
    (
        "refresh.terminal.1",
        "B.terminal",
        "B.spread",
        &[".faro/app/orders.faro"],
    ),
    (
        "refresh.terminalCaller.0",
        "transport.ack",
        "ack.dangling",
        &[".faro/app/orders.faro"],
    ),
    (
        "refresh.terminalCaller.1",
        "ack.dangling",
        "transport.ack",
        &[".faro/app/orders.faro"],
    ),
    (
        "refresh.topic.0",
        "topic",
        "topic.nested",
        &[".faro/reader.faro"],
    ),
    (
        "refresh.topic.1",
        "topic.nested",
        "topic.ambiguous",
        &[".faro/reader.faro"],
    ),
    (
        "refresh.topic.2",
        "topic.ambiguous",
        "topic",
        &[".faro/reader.faro"],
    ),
    (
        "refresh.veto.0",
        "pay.inline",
        "pay.inline.flow",
        &[".faro/app/pay.faro"],
    ),
    (
        "refresh.web.0",
        "transport.web_no_window",
        "transport.web_no_verifier",
        &[".faro/a.faro"],
    ),
    (
        "refresh.web.1",
        "transport.web_no_verifier",
        "transport.web_no_window",
        &[".faro/a.faro"],
    ),
    (
        "refresh.webCaller.0",
        "web.used",
        "web.dangling",
        &[".faro/a.faro"],
    ),
    (
        "refresh.webCaller.1",
        "web.dangling",
        "web.used",
        &[".faro/a.faro"],
    ),
];
fn end(id: &Identity) -> &str {
    &id.path.last().unwrap().name
}

fn inventory_delta(view: &Inspection, removed: bool) {
    let mut names = std::collections::BTreeSet::<&str>::new();
    for row in &view.details.impacts {
        let (expected, opposite) = if removed {
            (&row.lost, &row.gained)
        } else {
            (&row.gained, &row.lost)
        };
        assert!(opposite.is_empty());
        if !expected.is_empty() {
            assert!(row.revisit);
        }
        names.extend(expected.iter().copied());
    }
    assert_eq!(
        names,
        std::collections::BTreeSet::from(["delivery", "fifo", "safety", "invariant", "escalation"])
    );
}

fn checked_sites(view: &Inspection, input: &Snapshot) {
    let details = &view.details;
    let sites = details
        .dependencies
        .iter()
        .filter_map(|row| row.site.as_ref())
        .chain(details.declarations.iter().filter_map(|o| o.site.as_ref()))
        .chain(
            details
                .settings
                .iter()
                .flat_map(|s| &s.chain)
                .filter_map(|o| o.site.as_ref()),
        )
        .chain(
            details
                .diagnostics
                .iter()
                .flat_map(|d| d.primary.iter().chain(&d.related)),
        )
        .chain(details.claims.iter().filter_map(|c| c.site.as_ref()));
    for site in sites {
        let file = &input.revision.files[&site.path];
        assert!(file.text.get(site.start..site.end).is_some());
        assert_eq!(
            site.utf16,
            file.utf16(faro_syntax::diag::Span::new(site.start, site.end))
        );
    }
}

fn rejected(asset: &str, input: &Analysis) {
    let (code, path, start, end) = match asset {
        "topic.ambiguous" => ("E_AMBIGUOUS_ROUTE", "reader.faro", 121, 140),
        "B.dangling" => ("E_UNRESOLVED_SYMBOL", "app/orders.faro", 368, 374),
        "pay.pin" => ("E_CONSENT_MISMATCH", "app/pay.faro", 1026, 1088),
        "ack.dangling" => ("E_UNRESOLVED_SYMBOL", "app/orders.faro", 815, 841),
        "web.dangling" => ("E_UNRESOLVED_SYMBOL", "a.faro", 920, 941),
        "policy.duplicate" => ("E_DUPLICATE_ATTR", "app/orders.faro", 164, 170),
        "surface.invalid" => ("E_DUPLICATE_ATTR", "sealed.faro", 648, 658),
        _ => panic!("unexpected invalid input {asset}"),
    };
    let projected = changes(input);
    let [issue] = projected.details.diagnostics.as_slice() else {
        panic!("one failure")
    };
    assert_eq!(issue.code, code);
    let site = issue.primary.as_ref().unwrap();
    assert_eq!(
        (site.path.as_str(), site.start, site.end),
        (path, start, end)
    );
    let prior = work();
    assert!(
        input
            .assess_operational(&Scope::Full, &ClaimRequest::All, ProofOptions::default())
            .is_err()
    );
    assert_eq!(prior, work());
}

struct Current {
    run: Run,
    view: Inspection,
}
fn capture(asset: &str, analysis: &Analysis, input: &Snapshot) -> Option<Current> {
    match &analysis.result {
        Err(CheckFailure::Language(_)) => {
            rejected(asset, analysis);
            return None;
        }
        Err(CheckFailure::Refused(reason)) => panic!("capture refused: {reason:?}"),
        Ok(_) => {}
    }
    let grants = Grants::uniform(Scope::Full);
    let prior = work();
    let proof = analysis
        .assess_authorized(&grants, &ClaimRequest::All, ProofOptions::default())
        .expect("verified current input");
    let report = proof.raw.operational.as_ref().unwrap();
    if !report.runs.is_empty() {
        let after = work();
        assert!(after.0 > prior.0 && after.1 > prior.1);
    }
    let view = proof
        .reinspect(&grants, &Selection::All, usize::MAX)
        .unwrap();
    checked_sites(&view, input);
    if asset.starts_with("B.") {
        broker(asset, analysis, &view);
    }
    if asset.starts_with("timer.") || asset.starts_with("order") {
        execution_choices(asset, &view);
    }
    if matches!(asset, "topic" | "topic.nested") {
        pending(asset, &view);
    }
    let run = Run::capture(proof, &grants, asset);
    Some(Current { run, view })
}
fn repeat(expected: &Current, actual: &Current) {
    assert_eq!(expected.view, actual.view);
    expected.run.same(&actual.run);
}

fn replacements(base: &Snapshot) {
    for &(id, from, to, paths) in REPLACEMENTS {
        let before = input(base, from);
        let after = input(base, to);
        let batch = paths
            .iter()
            .map(|&path| {
                let relative = path.strip_prefix(".faro/").unwrap();
                let file = &after.revision.files[relative];
                assert_ne!(before.revision.files.get(relative), Some(file));
                Change::Put(Source {
                    path: path.to_owned(),
                    text: file.text.clone(),
                })
            })
            .collect::<Vec<_>>();
        let applied = before.with_changes(&batch).unwrap();
        assert_eq!(applied.revision, after.revision, "{id}");
        let warm = refreshed(before.clone(), &applied);
        let cold = analyze(after.clone());
        let delta = changes(&warm);
        checked_sites(&delta, &after);
        let before_result = capture(from, &analyze(before.clone()), &before);
        let actual = capture(to, &warm, &after);
        let independent = capture(to, &cold, &after);
        let Some(current) = actual else {
            assert!(independent.is_none());
            assert_eq!(delta, changes(&cold));
            continue;
        };
        repeat(&current, &independent.unwrap());
        if let Some(old) = before_result {
            compare_models(id, &delta, &old, &current);
            if matches!(
                id,
                "refresh.explicit.0" | "refresh.explicit.1" | "refresh.fixed.0"
            ) {
                exact_operand(id, &before, &after, &old.view, &current.view);
            }
        } else {
            let summary = delta.details.refresh.as_ref().unwrap();
            assert_eq!(summary.parses, Some((0, after.revision.files.len())));
            assert!(summary.same_model.is_none() && delta.details.impacts.is_empty());
        }
        let again = warm.refresh(Ok(after.clone())).unwrap();
        let same = changes(&again);
        assert_eq!(
            same.details.refresh.unwrap().parses,
            Some((after.revision.files.len(), 0))
        );
        assert!(same.details.impacts.is_empty());
        repeat(&current, &capture(to, &again, &after).unwrap());
    }
}

fn compare_models(id: &str, delta: &Inspection, old: &Current, new: &Current) {
    let summary = delta.details.refresh.as_ref().unwrap();
    assert_eq!(summary.same_source, Some(false), "{id}");
    let equivalent = match id {
        "refresh.alias.0"
        | "refresh.spread.0"
        | "refresh.explicit.0"
        | "refresh.explicitDefault.0"
        | "refresh.notation.0"
        | "refresh.private.0" => true,
        "refresh.privacy.0" | "refresh.privacy.1" => {
            assert_eq!(summary.same_ownership, Some(false));
            assert_eq!(summary.same_model, Some(true));
            assert!(!old.run.inputs.shares_claim(&new.run.inputs));
            return;
        }
        _ => false,
    };
    assert_eq!(summary.same_ownership, Some(false), "{id}");
    assert_eq!(summary.same_model, Some(equivalent), "{id}");
    assert_eq!(old.run.inputs == new.run.inputs, equivalent, "{id}");
    assert_eq!(
        old.run.inputs.same_claims(&new.run.inputs),
        equivalent,
        "{id}"
    );
    if id == "refresh.default.0" {
        assert!(old.run.inputs.shares_claim(&new.run.inputs));
    }
    if equivalent {
        let claims = |v: &Inspection| {
            v.details
                .claims
                .iter()
                .map(|c| {
                    (
                        c.kind,
                        c.owner.clone(),
                        c.entry.clone(),
                        c.verdict,
                        c.trigger,
                        c.reasons.clone(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(claims(&old.view), claims(&new.view), "{id}");
    }
    match id {
        "refresh.default.0" | "refresh.explicitDefault.0" => {
            defaults(delta, id == "refresh.default.0");
        }
        "refresh.terminal.0" | "refresh.terminal.1" => {
            members(delta, old, new, id == "refresh.terminal.0", true);
        }
        "refresh.web.0" | "refresh.web.1" => members(delta, old, new, id == "refresh.web.0", false),
        _ => {}
    }
}

fn field<'a>(view: &'a Inspection, owner: &str, key: &str) -> &'a Setting {
    view.details
        .settings
        .iter()
        .find(|row| end(&row.owner) == owner && row.key == key)
        .expect("effective setting")
}

fn broker(asset: &str, input: &Analysis, view: &Inspection) {
    let model = input.result.as_ref().unwrap();
    let attempts = if asset == "B.fixed" { 6 } else { 5 };
    let order = field(view, "OrderCreated", "max_attempts");
    assert_eq!(order.value, attempts.to_string());
    let direct = matches!(asset, "B.inline" | "B.fixed");
    assert!(
        order
            .chain
            .iter()
            .any(|o| o.role == "field" && (end(&o.owner) == "OrderCreated") == direct)
    );
    if !direct {
        let alias = if asset == "B.alias" {
            "emit_events"
        } else {
            "events"
        };
        assert!(
            order
                .chain
                .iter()
                .any(|o| o.role == "alias" && o.spelling.as_deref() == Some(alias))
        );
        assert!(
            order
                .chain
                .iter()
                .any(|o| o.role == "explicit" && o.spelling.as_deref() == Some("5"))
        );
    }
    if asset != "B.terminal" {
        crate::candidate::refresh::tests::bounds(model, "OrderCreated", attempts);
    }
    for claim in view
        .details
        .claims
        .iter()
        .filter(|c| matches!(c.kind, "delivery" | "fifo"))
    {
        assert_eq!(
            (claim.verdict, claim.trigger),
            (Some(Verdict::Unknown), "undetermined")
        );
    }
    let (number, inherited) = match asset {
        "B.shared" => (3, true),
        "B.default4" => (4, true),
        "B.explicit3" | "B.explicit3default4" => (3, false),
        "B.explicit6" => (6, false),
        _ => return,
    };
    crate::candidate::refresh::tests::bounds(model, "Submitted", number);
    let row = field(view, "Submitted", "max_attempts");
    assert_eq!(row.value, number.to_string());
    let selected = if inherited {
        "selected default"
    } else {
        "explicit"
    };
    let operand = row.chain.iter().find(|o| o.role == selected).unwrap();
    assert_eq!(operand.spelling.as_ref().unwrap(), &number.to_string());
    let site = operand.site.as_ref().unwrap();
    assert_eq!(
        site.path,
        if inherited {
            "app/platform/policies.faro"
        } else {
            "app/orders.faro"
        }
    );
    assert_eq!(
        row.chain.iter().any(|o| o.role == "skipped default"),
        !inherited
    );
}

fn defaults(delta: &Inspection, uses_default: bool) {
    for receiver in ["OrderCreated", "Submitted"] {
        let selected = receiver == "Submitted" && uses_default;
        let mut rows =
            delta.details.impacts.iter().filter(|i| {
                end(&i.consumer) == receiver && end(&i.definition) == "reliable_events"
            });
        let row = rows.next().unwrap();
        assert!(rows.next().is_none());
        assert_eq!(row.effective_changed, Some(selected));
        assert_eq!(row.revisit, selected);
        for side in [&row.before, &row.after] {
            let [application] = side.as_slice() else {
                panic!("single spread")
            };
            assert_eq!(application.selected.is_empty(), !selected);
            assert_eq!(application.skipped.is_empty(), selected);
        }
    }
}

fn members(delta: &Inspection, old: &Current, new: &Current, removed: bool, message: bool) {
    let names = if message {
        &["Pending", "NoSilentDrop", "nack", "dead_letter"][..]
    } else {
        &["verify_signature"][..]
    };
    let present = |view: &Inspection, member: &str| {
        view.details.declarations.iter().any(|d| {
            d.owner
                .path
                .last()
                .is_some_and(|p| p.name == member && p.generated.is_some())
        })
    };
    for &member in names {
        assert_eq!(present(&old.view, member), removed);
        assert_eq!(present(&new.view, member), !removed);
        let kind = if removed {
            ChangeKind::Removed
        } else {
            ChangeKind::Added
        };
        assert!(
            delta
                .details
                .impacts
                .iter()
                .any(|i| i.kind == kind && end(&i.consumer) == member)
        );
    }
    if message {
        assert!(present(&old.view, "ack") && present(&new.view, "ack"));
    }
    assert!(
        delta
            .details
            .impacts
            .iter()
            .all(|i| i.lost.is_empty() && i.gained.is_empty())
    );
}

fn pending(asset: &str, view: &Inspection) {
    let dependency = view
        .details
        .dependencies
        .iter()
        .find(|row| end(&row.target) == "Pending" && end(&row.consumer) == "inactive")
        .unwrap();
    let generated = asset == "topic";
    let id = &dependency.target;
    assert_eq!(id.namespace, if generated { "App" } else { "App::Topic" });
    assert_eq!(id.path.len(), if generated { 2 } else { 1 });
    assert_eq!(id.path.last().unwrap().generated.is_some(), generated);
    if generated {
        assert_eq!(id.path[0].name, "Topic");
    }
    assert_eq!(dependency.site.as_ref().unwrap().path, "reader.faro");
}

fn execution_choices(asset: &str, view: &Inspection) {
    if asset.starts_with("order") {
        let locks = |key| {
            field(view, "both", key)
                .resources
                .iter()
                .map(end)
                .collect::<Vec<_>>()
        };
        assert_eq!(locks("acquires"), ["first", "second"]);
        assert_eq!(
            locks("releases"),
            if asset == "order" {
                ["second", "first"]
            } else {
                ["first", "second"]
            }
        );
        return;
    }
    for flow in ["f", "g"] {
        let gate = view
            .details
            .activation
            .iter()
            .find(|a| end(&a.actor) == flow && a.field == "crash_model")
            .unwrap();
        assert!(gate.active && gate.missing.is_empty() && gate.veto.is_empty());
        assert_eq!(gate.used, "none");
        let premises = gate.premises.iter().map(end).collect::<Vec<_>>();
        if flow == "f" && asset == "timer.gate" {
            assert_eq!(premises, ["s"]);
        } else {
            assert_eq!(premises, ["r", "s"]);
        }
    }
}

// Apply the independently frozen operand delta to the old bytes, separately
// from the signed whole-file Put. Only explicit operands are replaceable.
fn exact_operand(
    id: &str,
    before: &Snapshot,
    after: &Snapshot,
    old: &Inspection,
    new: &Inspection,
) {
    let path = "app/orders.faro";
    let (owner, range, original, replacement) = match id {
        "refresh.explicit.0" => ("Submitted", 480..480, "", "attempts: 3"),
        "refresh.explicit.1" => ("Submitted", 490..491, "3", "6"),
        "refresh.fixed.0" => ("OrderCreated", 448..449, "5", "6"),
        _ => panic!("expected a frozen operand"),
    };
    let mut prior = before.revision.files[path].text.clone();
    assert_eq!(&prior[range.clone()], original);
    let setting = field(old, owner, "max_attempts");
    if range.is_empty() {
        assert!(setting.chain.iter().any(|o| o.role == "selected default"));
        assert!(!setting.chain.iter().any(|o| o.role == "explicit"));
    } else {
        let operand = setting
            .chain
            .iter()
            .find(|o| matches!(o.role, "value" | "explicit"))
            .unwrap();
        let site = operand.site.as_ref().unwrap();
        assert_eq!(site.path, path);
        assert_eq!(site.start..site.end, range);
        assert_eq!(operand.spelling.as_deref(), Some(original));
    }
    prior.replace_range(range, replacement);
    assert_eq!(prior, after.revision.files[path].text);
    let updated = field(new, owner, "max_attempts");
    let value = updated
        .chain
        .iter()
        .find(|o| matches!(o.role, "value" | "explicit"))
        .unwrap();
    let site = value.site.as_ref().unwrap();
    assert_eq!(site.path, path);
    assert_eq!(&prior[site.start..site.end], updated.value);
}
