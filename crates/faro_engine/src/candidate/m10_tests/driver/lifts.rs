//! Authorization and scratch controls over the pinned managed revisions.
use super::{Case, CaseRecord, Comparison, Preimage, Replacement, cases, run_authorized, run_case};
use crate::{
    candidate::{
        Stage, analyze,
        inspection::{
            Access, COMPILES, Capability, ClaimRequest, EXPLORES, FileRights, Grants, INVALID,
            Inspection, LOOKUPS, Probe, ProofOptions, RequestError, SPAWN_ATTEMPTS, SPAWNS, Scope,
            Selection, UNRESOLVED, Validation, Verdict,
        },
        operational::overrides,
    },
    catalog::snapshot::Snapshot,
};

fn case(id: &'static str) -> Case {
    Case {
        mutation: None,
        paths: vec![],
        id,
        changes: vec![],
        request: ClaimRequest::All,
        selection: Selection::All,
        options: ProofOptions::default(),
        budget: usize::MAX,
        origin: Comparison::Proof,
        lifts: vec![],
    }
}
fn local(name: &str) -> Scope {
    Scope::Local(name.into())
}

fn input(base: &Snapshot, id: &str) -> Snapshot {
    let (name, _) = cases::inventory(id).expect("frozen request");
    cases::fixture(base, name).expect("exact managed input")
}

fn work() -> [usize; 4] {
    [
        SPAWN_ATTEMPTS.get(),
        SPAWNS.get(),
        COMPILES.get(),
        EXPLORES.get(),
    ]
}
fn rejected(code: &str, no_binding: bool, call: impl FnOnce() -> Result<CaseRecord, RequestError>) {
    let before = work();
    let lookups = LOOKUPS.get();
    let error = call().expect_err("no validation view, partial result or baseline");
    assert_eq!(error.code, code);
    if code == UNRESOLVED.code {
        assert_eq!(error, UNRESOLVED);
        assert_eq!(
            error.message,
            "No accessible binding. Check the spelling or use a visible export."
        );
    }
    assert_eq!(before, work());
    if no_binding {
        assert_eq!(LOOKUPS.get(), lookups);
    } else {
        assert!(LOOKUPS.get() > lookups);
    }
}

fn identities(base: &Snapshot) {
    let analysis = analyze(input(base, "rights"));
    let options = ProofOptions::default();
    let earlier = |cap| {
        analysis
            .assess_for(&Scope::Full, &ClaimRequest::All, options, cap)
            .expect("previous context")
    };
    let operational = || {
        analysis
            .assess_operational(&Scope::Full, &ClaimRequest::All, options)
            .expect("operational inspection")
    };
    let before = operational();
    assert!(before.raw.inventory.requested.is_empty());
    assert!(before.inputs.versions().0.ends_with("/operational-f"));
    for (cap, suffix) in [
        (Capability::Reference, "/checked-m9i-1"),
        (Capability::Operational, "/operational-c"),
        (Capability::Actors, "/operational-d"),
        (Capability::Effects, "/operational-e"),
    ] {
        let first = earlier(cap);
        let current = operational();
        let second = earlier(cap);
        assert!(first.inputs.versions().0.ends_with(suffix));
        assert_eq!(first.inputs, second.inputs);
        assert_eq!(before.inputs, current.inputs);
        assert_ne!(first.inputs, current.inputs);
        assert_eq!(first.raw.status, second.raw.status);
        assert_eq!(
            first.inspect(&Scope::Full, &Selection::All, usize::MAX),
            second.inspect(&Scope::Full, &Selection::All, usize::MAX)
        );
    }
}

fn denied(base: &Snapshot) {
    denied_requests(base);
    for (id, origin) in [
        ("sensitivity/denied", Comparison::Sensitivity),
        ("what_if/denied", Comparison::WhatIf),
    ] {
        let attempt = Case {
            origin,
            lifts: vec![
                Probe::new("App::Pay", "nc"),
                Probe::new("Other", "elsewhere"),
            ],
            ..case(id)
        };
        rejected(UNRESOLVED.code, true, || {
            run_case(input(base, id), local("App::Pay"), &attempt)
        });
    }
    let mut zero = case("zero");
    zero.options.max_states = 0;
    rejected(INVALID.code, true, || {
        run_case(input(base, zero.id), Scope::Full, &zero)
    });
    let unavailable = Case {
        origin: Comparison::WhatIf,
        lifts: vec![Probe::new("App::Commerce::Checkout", "nc")],
        ..case("invalid.lift")
    };
    rejected(UNRESOLVED.code, true, || {
        run_case(input(base, unavailable.id), Scope::Full, &unavailable)
    });
    invalid_checkout(base);
}

fn denied_requests(base: &Snapshot) {
    for [claim, view, lift, changes, paths, mutation] in [
        [
            "rights.deny.claim",
            "rights.deny.view",
            "rights.deny.lift",
            "rights.deny.changes",
            "rights.deny.paths",
            "rights.deny.mutation",
        ],
        [
            "checkout.invalid.deny.claim",
            "checkout.invalid.deny.view",
            "checkout.invalid.deny.lift",
            "checkout.invalid.deny.changes",
            "checkout.invalid.deny.paths",
            "checkout.invalid.deny.mutation",
        ],
    ] {
        let targets = vec![Probe::new("B", "local"), Probe::new("A", "private_a")];
        let movement = cases::fixture(base, "ack.move").expect("pinned movement");
        let text = movement
            .revision
            .files
            .get("app/orders/mod.faro")
            .expect("moved orders")
            .text
            .clone();
        let replacements = vec![
            Replacement {
                occurrence: 0,
                path: ".faro/app/orders.faro".into(),
                text: None,
            },
            Replacement {
                occurrence: 1,
                path: ".faro/app/orders/mod.faro".into(),
                text: Some(text),
            },
        ];
        for attempt in [
            Case {
                request: ClaimRequest::Targets(targets.clone()),
                ..case(claim)
            },
            Case {
                selection: Selection::Targets(targets.clone()),
                ..case(view)
            },
            Case {
                lifts: targets,
                origin: Comparison::WhatIf,
                ..case(lift)
            },
            Case {
                changes: replacements,
                ..case(changes)
            },
            Case {
                paths: vec![super::paths::Registered::Timeout],
                ..case(paths)
            },
            Case {
                mutation: Some(
                    super::mutants::descriptor("mutation.one.leak.All")
                        .expect("registered mutation"),
                ),
                ..case(mutation)
            },
        ] {
            let snapshot = input(base, attempt.id);
            let preimage = Preimage::capture(base, attempt.id).unwrap();
            let grants = Grants::uniform(local("B"));
            rejected(UNRESOLVED.code, true, || {
                run_authorized(snapshot.clone(), &grants, &preimage, &attempt)
            });
            rejected(UNRESOLVED.code, true, || {
                run_case(snapshot, local("B"), &attempt)
            });
        }
    }
}

fn invalid_checkout(base: &Snapshot) {
    let invalid = case("checkout.invalid");
    let before = work();
    let projection = run_case(input(base, invalid.id), Scope::Full, &invalid)
        .expect("validation only")
        .inspection;
    assert_eq!(work(), before);
    assert_eq!(projection.status, Validation::Invalid(Some(Stage::Static)));
    assert!(projection.verdict.is_none());
    assert!(
        projection
            .details
            .diagnostics
            .iter()
            .any(|d| d.code == "E_UNKNOWN_OUTCOME_TAG")
    );
}

fn routes(base: &Snapshot) {
    let wrong = "E_WRONG_KIND";
    let ambiguous = "E_AMBIGUOUS_ROUTE";
    let hidden = UNRESOLVED.code;
    for (ids, names, expected) in [
        (
            ["probe.mixed.fwd", "probe.mixed.rev"],
            vec!["local", "A::private_a"],
            [hidden, hidden],
        ),
        (
            ["probe.missing.fwd", "probe.missing.rev"],
            vec!["local", "A::missing"],
            [hidden, hidden],
        ),
        (
            ["probe.wrong.fwd", "probe.wrong.rev"],
            vec!["private_b"],
            [wrong, wrong],
        ),
        (
            ["probe.ambiguous.fwd", "probe.ambiguous.rev"],
            vec!["X::permit"],
            [ambiguous, ambiguous],
        ),
        (
            ["probe.precedence.fwd", "probe.precedence.rev"],
            vec!["private_b", "X::permit"],
            [wrong, ambiguous],
        ),
        (
            ["probe.opaqueFirst.fwd", "probe.opaqueFirst.rev"],
            vec!["private_b", "X::permit", "A::private_a"],
            [hidden, hidden],
        ),
    ] {
        let mut probes = names
            .iter()
            .map(|name| Probe::new("B", name))
            .collect::<Vec<_>>();
        for (id, code) in ids.into_iter().zip(expected) {
            let attempt = Case {
                origin: Comparison::WhatIf,
                lifts: probes.clone(),
                ..case(id)
            };
            rejected(code, false, || {
                run_case(input(base, id), local("B"), &attempt)
            });
            probes.reverse();
        }
    }
    let mut aliases = None;
    for (id, names) in [
        ("rights.noalias", vec!["X::permit"]),
        ("probe.alias.fwd", vec!["X::permit", "Y::permit"]),
        ("probe.alias.rev", vec!["Y::permit", "X::permit"]),
        ("probe.opaque.fwd", vec!["X::permit"]),
        ("probe.opaque.rev", vec!["X::permit"]),
    ] {
        let attempt = Case {
            origin: Comparison::WhatIf,
            lifts: names.iter().map(|s| Probe::new("B", s)).collect(),
            ..case(id)
        };
        let snapshot = input(base, id);
        let grant = Grants::uniform(local("B"));
        let checked = analyze(snapshot.clone());
        let access = Access::intersect(&grant, &Selection::All);
        let resolved = overrides::resolve(
            &access,
            checked.result.as_ref().expect("checked rights"),
            &attempt.lifts,
        )
        .expect("visible premise");
        assert_eq!(resolved.len(), 1);
        let target = resolved.first().expect("one premise");
        assert_eq!(target.namespace, ["A"]);
        assert_eq!(target.owners.last().expect("owner").name, "permit");
        let record = run_case(snapshot, local("B"), &attempt).expect("permitted lift");
        assert_eq!(record.inspection.status, Validation::Checked);
        if !id.starts_with("probe.opaque") {
            assert_eq!(
                aliases.get_or_insert_with(|| record.inspection.clone()),
                &record.inspection
            );
        }
    }
}

fn billing(base: &Snapshot) {
    // The two authored failures stop at binding. Neither has a checked
    // table on which to look up even an authorized external probe.
    let hidden = Some("E_VISIBILITY_VIOLATION");
    let missing = Some("E_UNRESOLVED_SYMBOL");
    for (id, binding_failure) in [
        ("billing.probe.G::audit_ok", None),
        ("billing.probe.G::audit_typo", None),
        ("billing.audit_ok.probe.G::audit_ok", hidden),
        ("billing.audit_ok.probe.G::audit_typo", hidden),
        ("billing.audit_typo.probe.G::audit_ok", missing),
        ("billing.audit_typo.probe.G::audit_typo", missing),
        ("billing.same.lift", None),
        ("billing.absent.same.lift", None),
    ] {
        let spelling = if id.ends_with("G::audit_typo") {
            "G::audit_typo"
        } else {
            "G::audit_ok"
        };
        let attempt = Case {
            origin: Comparison::WhatIf,
            lifts: vec![Probe::new("App::Billing", spelling)],
            ..case(id)
        };
        let snapshot = input(base, id);
        let analysis = analyze(snapshot.clone());
        if let Some(code) = binding_failure {
            let errors = analysis
                .result
                .expect_err("frozen invalid Billing source")
                .language();
            assert_eq!(errors.stage, Stage::Binding);
            let [issue] = errors.issues.as_slice() else {
                panic!("one authored binding error")
            };
            assert_eq!(issue.code, code);
        } else {
            assert!(analysis.result.is_ok(), "{id}");
        }
        let before = LOOKUPS.get();
        rejected(UNRESOLVED.code, binding_failure.is_some(), || {
            run_case(snapshot, local("App::Billing"), &attempt)
        });
        assert_eq!(
            LOOKUPS.get() - before,
            usize::from(binding_failure.is_none()),
            "{id}"
        );
    }
    for [edit, nav, exclude] in [
        [
            "billing.same.edit",
            "billing.same.navigation",
            "billing.same.exclusion",
        ],
        [
            "billing.absent.same.edit",
            "billing.absent.same.navigation",
            "billing.absent.same.exclusion",
        ],
    ] {
        let probe = || Probe::new("App::Billing", "G::audit_ok");
        for (id, origin) in [
            (edit, Comparison::Edit(probe())),
            (nav, Comparison::Navigation(probe())),
            (exclude, Comparison::Exclusion(probe())),
        ] {
            let attempt = Case { origin, ..case(id) };
            rejected(UNRESOLVED.code, false, || {
                run_case(input(base, id), local("App::Billing"), &attempt)
            });
        }
    }
    let generated = Case {
        origin: Comparison::Edit(Probe::new("App::Orders", "OrderCreated.ack")),
        ..case("generated.edit")
    };
    rejected("E_PATTERN_OWNED", false, || {
        run_case(input(base, generated.id), Scope::Full, &generated)
    });
}

fn host(base: &Snapshot, grants: &Grants, attempt: &Case) -> Result<CaseRecord, RequestError> {
    let snapshot = input(base, attempt.id);
    let preimage = Preimage::capture(base, attempt.id)?;
    run_authorized(snapshot, grants, &preimage, attempt)
}

fn split(base: &Snapshot) {
    let grants = Grants {
        before: local("A"),
        after: local("B"),
        current: local("B"),
        ..Grants::uniform(Scope::Full)
    };
    let view = host(base, &grants, &case("split.local"))
        .expect("joint audience")
        .inspection;
    assert!(view.restricted);
    for declaration in &view.details.declarations {
        assert!(declaration.site.is_none() && declaration.spelling.is_none());
    }
    let names = view
        .details
        .declarations
        .iter()
        .filter_map(|d| d.owner.path.last().map(|m| m.name.as_str()))
        .collect::<Vec<_>>();
    for visible in ["shared", "permit"] {
        assert!(names.contains(&visible));
    }
    for denied in ["private_a", "private_b", "local"] {
        assert!(!names.contains(&denied));
    }
    for (id, binding, name) in [
        ("split.act.A", "A", "private_a"),
        ("split.act.B", "B", "private_b"),
    ] {
        let attempt = Case {
            request: ClaimRequest::Targets(vec![Probe::new(binding, name)]),
            ..case(id)
        };
        rejected(UNRESOLVED.code, true, || host(base, &grants, &attempt));
    }
    let checked = analyze(input(base, "split.local"));
    let proof = checked
        .assess_authorized(&grants, &ClaimRequest::All, ProofOptions::default())
        .expect("joint inspection");
    let widened = proof
        .inspect(&Scope::Full, &Selection::All, usize::MAX)
        .expect("retained ceiling");
    assert_eq!(view.details, widened.details);
    let reduced = proof
        .reinspect(&Grants::uniform(Scope::Full), &Selection::All, usize::MAX)
        .expect("retained locals");
    assert_eq!(widened, reduced);
}

fn restricted_files(view: &Inspection) {
    assert!(view.restricted);
    let named = |name: &str| {
        view.details
            .declarations
            .iter()
            .find(|row| row.owner.path.last().is_some_and(|m| m.name == name))
            .expect("visible declaration")
    };
    let shared = named("shared");
    assert!(shared.site.is_none() && shared.spelling.is_none());
    let permitted = named("private_b");
    assert_eq!(permitted.site.as_ref().expect("B location").path, "b.faro");
    assert_eq!(permitted.spelling.as_deref(), Some("private_b"));
    assert!(
        view.details
            .declarations
            .iter()
            .all(|d| d.site.as_ref().is_none_or(|s| s.path == "b.faro"))
    );
}

fn restricted_changes(view: &Inspection) {
    assert!(view.restricted);
    assert!(view.verdict.is_none());
    assert_eq!(
        view.details.refresh.as_ref().expect("compared").same_source,
        None
    );
    for row in &view.details.impacts {
        for app in row.before.iter().chain(&row.after) {
            assert!(
                app.site
                    .iter()
                    .chain(&app.via)
                    .all(|site| site.path == "b.faro")
            );
        }
    }
}

fn revocations(base: &Snapshot) {
    let rights = analyze(input(base, "rights"));
    let proof = rights
        .assess_operational(&Scope::Full, &ClaimRequest::All, ProofOptions::default())
        .expect("full original");
    let mut grants = Grants::uniform(Scope::Full);
    let only_b = || FileRights::Only(["b.faro".into()].into());
    for (n, [file, change, lift]) in [
        ["file.revoked.0", "change.revoked.0", "lift.revoked.0"],
        ["file.revoked.1", "change.revoked.1", "lift.revoked.1"],
        ["file.revoked.2", "change.revoked.2", "lift.revoked.2"],
        ["file.revoked.3", "change.revoked.3", "lift.revoked.3"],
    ]
    .into_iter()
    .enumerate()
    {
        let restricted = |right: FileRights| {
            let mut list = [
                FileRights::All,
                FileRights::All,
                FileRights::All,
                FileRights::All,
            ];
            *list.get_mut(n).expect("one grant") = right;
            list.into()
        };
        grants.files = restricted(only_b());
        let attempt = Case {
            origin: Comparison::Reinspect,
            ..case(file)
        };
        let view = host(base, &grants, &attempt)
            .expect("file-scoped execution")
            .inspection;
        restricted_files(&view);
        let reduced = proof
            .reinspect(&grants, &Selection::All, usize::MAX)
            .expect("current viewer");
        assert_eq!(view, reduced);
        let comparison = Case {
            origin: Comparison::Reinspect,
            selection: Selection::Changes,
            ..case(change)
        };
        restricted_changes(
            &host(base, &grants, &comparison)
                .expect("reduced comparison")
                .inspection,
        );
        grants.files = restricted(FileRights::Only(std::collections::BTreeSet::new()));
        let ledger = Case {
            origin: Comparison::WhatIf,
            lifts: vec![Probe::new("App::Ledger", "r")],
            ..case(lift)
        };
        let invalid = host(base, &grants, &ledger)
            .expect("withheld ledger")
            .inspection;
        assert_eq!(invalid.status, Validation::Invalid(None));
        assert!(invalid.restricted && invalid.verdict.is_none());
        assert!(invalid.details.diagnostics.iter().all(|d| {
            d.primary.is_none()
                && d.related.is_empty()
                && d.producers
                    .iter()
                    .flatten()
                    .all(|o| o.site.is_none() && o.spelling.is_none())
        }));
    }
    grants.current = local("B");
    grants.files = (FileRights::All, FileRights::All, FileRights::All, only_b());
    let comparison = Case {
        origin: Comparison::Reinspect,
        selection: Selection::Changes,
        ..case("refresh.revoke")
    };
    let hidden = host(base, &grants, &comparison)
        .expect("public to private")
        .inspection;
    restricted_changes(&hidden);
    assert!(hidden.details.impacts.iter().all(|impact| {
        [&impact.definition, &impact.consumer]
            .iter()
            .all(|id| id.path.iter().all(|m| m.name != "shared"))
    }));
}

fn refresh(base: &Snapshot) {
    for (id, after) in [
        ("refresh.privacy.0", "rights.private"),
        ("refresh.privacy.1", "rights"),
    ] {
        let paired = cases::fixture(base, after).expect("paired rights");
        let replacement = Replacement {
            occurrence: 0,
            path: ".faro/a.faro".into(),
            text: Some(
                paired
                    .revision
                    .files
                    .get("a.faro")
                    .expect("A source")
                    .text
                    .clone(),
            ),
        };
        let mut attempt = Case {
            origin: Comparison::Refresh,
            selection: Selection::Changes,
            changes: vec![replacement.clone()],
            ..case(id)
        };
        let snapshot = input(base, id);
        let view = run_case(snapshot.clone(), Scope::Full, &attempt)
            .expect("verified pair")
            .inspection;
        let delta = view.details.refresh.expect("paired projection");
        assert_eq!(delta.same_source, Some(false));
        assert_eq!(delta.parses, Some((1, 1)));
        for bad in [
            Replacement {
                occurrence: 1,
                ..replacement.clone()
            },
            Replacement {
                path: ".faro/../a.faro".into(),
                ..replacement.clone()
            },
            Replacement {
                text: Some("other bytes".into()),
                ..replacement
            },
        ] {
            attempt.changes = vec![bad];
            rejected(INVALID.code, true, || {
                run_case(snapshot.clone(), Scope::Full, &attempt)
            });
        }
    }
    let unpaired = Case {
        origin: Comparison::Reinspect,
        selection: Selection::Changes,
        ..case("rights")
    };
    rejected(INVALID.code, true, || {
        run_case(input(base, "rights"), Scope::Full, &unpaired)
    });
}

fn scratch(base: &Snapshot) {
    for (id, origin) in [
        ("isolation.lift_what_if", Comparison::WhatIf),
        ("isolation.lift_sensitivity", Comparison::Sensitivity),
    ] {
        let attempt = Case {
            origin,
            lifts: vec![Probe::new("App::Ledger", "r")],
            ..case(id)
        };
        let view = run_case(input(base, id), Scope::Full, &attempt)
            .expect("ledger variant")
            .inspection;
        assert_eq!(view.status, Validation::Invalid(Some(Stage::Static)));
        assert!(
            view.verdict.is_none()
                && view.details.claims.is_empty()
                && view.details.configuration.is_none()
        );
        let [diagnostic] = view.details.diagnostics.as_slice() else {
            panic!("one stale catch")
        };
        assert_eq!(diagnostic.code, "E_UNKNOWN_OUTCOME_TAG");
        let spans = diagnostic
            .primary
            .iter()
            .chain(&diagnostic.related)
            .map(|site| {
                assert_eq!(site.path, "app/ledger.faro");
                (
                    site.start,
                    site.utf16.start.line,
                    site.utf16.start.character,
                    site.end,
                    site.utf16.end.line,
                    site.utf16.end.character,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            spans,
            [
                (971, 50, 14, 1005, 50, 48),
                (888, 46, 24, 890, 46, 26),
                (631, 31, 7, 637, 31, 13)
            ]
        );
    }
    let attempt = Case {
        origin: Comparison::WhatIf,
        lifts: vec![Probe::new("App::Pay", "debit_once")],
        ..case("limited.lift")
    };
    let view = run_case(input(base, attempt.id), local("App::Pay"), &attempt)
        .expect("limited lift")
        .inspection;
    assert_eq!(view.status, Validation::Checked);
    assert_eq!(view.verdict, Some(Verdict::Violated));
    assert!(view.presence.violations && view.presence.unknowns);
    assert!(view.details.configuration.is_none());
}

/// Exercise both selected invocation and ordinary unit execution.
pub(super) fn controls(base: &Snapshot) {
    identities(base);
    denied(base);
    routes(base);
    billing(base);
    split(base);
    refresh(base);
    revocations(base);
    scratch(base);
}

type Point = (&'static str, usize, u32, u32, usize, u32, u32);
type Chain = (&'static str, Point, &'static [Point]);
fn diagnostic_rows(id: &str) -> (&'static [Chain], &'static [Chain]) {
    match id {
        "what_if/B.spread/empty"
        | "what_if/B.spread/broker_durable"
        | "what_if/timer.both/empty"
        | "what_if/transport.dispatched/empty"
        | "what_if/transport.dispatched/broker_durable" => (CHAIN_0, CHAIN_0),
        "what_if/isolation.full/empty" => (CHAIN_1, CHAIN_1),
        "what_if/isolation.full/r" => (CHAIN_1, CHAIN_2),
        "what_if/pay.defaults/empty"
        | "what_if/pay.inline/empty"
        | "what_if/elsewhere"
        | "what_if/pay.inline/clock_ok"
        | "what_if/pay.inline/unused"
        | "what_if/pay.inline.absent/empty"
        | "what_if/pay.inline.absent/clock_ok"
        | "what_if/pay.inline.absent/debit_once" => (CHAIN_3, CHAIN_3),
        "what_if/pay.defaults/nc" => (CHAIN_3, CHAIN_4),
        "what_if/pay.defaults/rb" => (CHAIN_3, CHAIN_5),
        "what_if/pay.defaults/nc rb" => (CHAIN_3, CHAIN_6),
        "what_if/pay.inline/debit_once" | "what_if/pay.inline/clock_ok debit_once" => {
            (CHAIN_3, CHAIN_7)
        }
        "what_if/pay.inline/nc" => (CHAIN_3, CHAIN_8),
        "what_if/pay.inline/rb" => (CHAIN_3, CHAIN_9),
        "what_if/pay.inline/nc rb" => (CHAIN_3, CHAIN_10),
        "what_if/pay.inline.flow/empty"
        | "what_if/pay.inline.flow/clock_ok"
        | "what_if/pay.inline.flow/debit_once" => (CHAIN_11, CHAIN_11),
        "what_if/pay.inline.inactive/empty"
        | "what_if/pay.inline.inactive/clock_ok"
        | "what_if/pay.inline.inactive/debit_once" => (CHAIN_12, CHAIN_12),
        "what_if/pay.inline.port/empty"
        | "what_if/pay.inline.port/clock_ok"
        | "what_if/pay.inline.port/debit_once" => (CHAIN_13, CHAIN_13),
        "what_if/pay.spread/empty"
        | "what_if/pay.spread/clock_ok"
        | "what_if/pay.spread.absent/empty"
        | "what_if/pay.spread.absent/clock_ok"
        | "what_if/pay.spread.absent/debit_once" => (CHAIN_14, CHAIN_14),
        "what_if/pay.spread/debit_once" | "what_if/pay.spread/clock_ok debit_once" => {
            (CHAIN_14, CHAIN_15)
        }
        "what_if/pay.spread.flow/empty"
        | "what_if/pay.spread.flow/clock_ok"
        | "what_if/pay.spread.flow/debit_once" => (CHAIN_16, CHAIN_16),
        "what_if/pay.spread.inactive/empty"
        | "what_if/pay.spread.inactive/clock_ok"
        | "what_if/pay.spread.inactive/debit_once" => (CHAIN_17, CHAIN_17),
        "what_if/pay.spread.port/empty"
        | "what_if/pay.spread.port/clock_ok"
        | "what_if/pay.spread.port/debit_once" => (CHAIN_18, CHAIN_18),
        "what_if/timer.both/r" | "what_if/timer.both/s" | "what_if/timer.both/r s" => {
            (CHAIN_0, CHAIN_19)
        }
        "what_if/timer.veto/empty" => (CHAIN_20, CHAIN_20),
        "what_if/timer.veto/r" | "what_if/timer.veto/s" | "what_if/timer.veto/r s" => {
            (CHAIN_20, CHAIN_21)
        }
        _ => panic!("unknown diagnostic request"),
    }
}
const CHAIN_0: &[Chain] = &[];
const CHAIN_1: &[Chain] = &[(
    "W_INACTIVE_GATE",
    ("app/ledger.faro", 130, 6, 12, 157, 6, 39),
    &[
        ("app/ledger.faro", 1189, 61, 24, 1191, 61, 26),
        ("app/ledger.faro", 1038, 55, 5, 1051, 55, 18),
        ("app/ledger.faro", 39, 3, 2, 40, 3, 3),
        ("app/ledger.faro", 1146, 58, 25, 1149, 58, 28),
    ],
)];
const CHAIN_2: &[Chain] = &[(
    "E_UNKNOWN_OUTCOME_TAG",
    ("app/ledger.faro", 971, 50, 14, 1005, 50, 48),
    &[
        ("app/ledger.faro", 888, 46, 24, 890, 46, 26),
        ("app/ledger.faro", 631, 31, 7, 637, 31, 13),
    ],
)];
const CHAIN_3: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 102, 5, 2, 108, 5, 8),
        &[],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_4: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 102, 5, 2, 108, 5, 8),
        &[],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 1528, 51, 88, 1548, 51, 108),
        &[
            ("app/pay.faro", 1384, 49, 0, 1814, 62, 1),
            ("app/pay.faro", 1410, 50, 5, 1418, 50, 13),
            ("app/pay.faro", 125, 6, 2, 127, 6, 4),
        ],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_5: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 102, 5, 2, 108, 5, 8),
        &[],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 277, 10, 17, 307, 10, 47),
        &[
            ("app/pay.faro", 1599, 54, 9, 1613, 54, 23),
            ("app/pay.faro", 1410, 50, 5, 1418, 50, 13),
            ("app/pay.faro", 149, 7, 2, 151, 7, 4),
        ],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_6: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 102, 5, 2, 108, 5, 8),
        &[],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 277, 10, 17, 307, 10, 47),
        &[
            ("app/pay.faro", 1599, 54, 9, 1613, 54, 23),
            ("app/pay.faro", 1410, 50, 5, 1418, 50, 13),
            ("app/pay.faro", 149, 7, 2, 151, 7, 4),
        ],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 1528, 51, 88, 1548, 51, 108),
        &[
            ("app/pay.faro", 1384, 49, 0, 1814, 62, 1),
            ("app/pay.faro", 1410, 50, 5, 1418, 50, 13),
            ("app/pay.faro", 125, 6, 2, 127, 6, 4),
        ],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_7: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 102, 5, 2, 108, 5, 8),
        &[],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 1020, 32, 18, 1082, 32, 80),
        &[
            ("app/pay.faro", 1555, 52, 9, 1569, 52, 23),
            ("app/pay.faro", 1395, 49, 5, 1403, 49, 13),
            ("app/pay.faro", 186, 8, 2, 196, 8, 12),
        ],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_8: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 102, 5, 2, 108, 5, 8),
        &[],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 1513, 50, 88, 1533, 50, 108),
        &[
            ("app/pay.faro", 1369, 48, 0, 1770, 60, 1),
            ("app/pay.faro", 1395, 49, 5, 1403, 49, 13),
            ("app/pay.faro", 125, 6, 2, 127, 6, 4),
        ],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_9: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 102, 5, 2, 108, 5, 8),
        &[],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 277, 10, 17, 307, 10, 47),
        &[
            ("app/pay.faro", 1555, 52, 9, 1569, 52, 23),
            ("app/pay.faro", 1395, 49, 5, 1403, 49, 13),
            ("app/pay.faro", 149, 7, 2, 151, 7, 4),
        ],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_10: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 102, 5, 2, 108, 5, 8),
        &[],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 277, 10, 17, 307, 10, 47),
        &[
            ("app/pay.faro", 1555, 52, 9, 1569, 52, 23),
            ("app/pay.faro", 1395, 49, 5, 1403, 49, 13),
            ("app/pay.faro", 149, 7, 2, 151, 7, 4),
        ],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 1513, 50, 88, 1533, 50, 108),
        &[
            ("app/pay.faro", 1369, 48, 0, 1770, 60, 1),
            ("app/pay.faro", 1395, 49, 5, 1403, 49, 13),
            ("app/pay.faro", 125, 6, 2, 127, 6, 4),
        ],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_11: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 102, 5, 2, 108, 5, 8),
        &[],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 1020, 32, 18, 1082, 32, 80),
        &[
            ("app/pay.faro", 1590, 52, 9, 1604, 52, 23),
            ("app/pay.faro", 1395, 49, 5, 1403, 49, 13),
            ("app/pay.faro", 186, 8, 2, 196, 8, 12),
            ("app/pay.faro", 1521, 50, 96, 1533, 50, 108),
        ],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_12: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 102, 5, 2, 108, 5, 8),
        &[],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 1020, 32, 18, 1082, 32, 80),
        &[
            ("app/pay.faro", 1543, 52, 9, 1557, 52, 23),
            ("app/pay.faro", 1395, 49, 5, 1403, 49, 13),
            ("app/pay.faro", 186, 8, 2, 196, 8, 12),
        ],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_13: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 102, 5, 2, 108, 5, 8),
        &[],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 1055, 32, 53, 1117, 32, 115),
        &[
            ("app/pay.faro", 1590, 52, 9, 1604, 52, 23),
            ("app/pay.faro", 1430, 49, 5, 1438, 49, 13),
            ("app/pay.faro", 186, 8, 2, 196, 8, 12),
            ("app/pay.faro", 1027, 32, 25, 1039, 32, 37),
        ],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_14: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 155, 6, 2, 161, 6, 8),
        &[],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_15: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 155, 6, 2, 161, 6, 8),
        &[],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 1045, 33, 18, 1107, 33, 80),
        &[
            ("app/pay.faro", 1580, 53, 9, 1594, 53, 23),
            ("app/pay.faro", 1420, 50, 5, 1428, 50, 13),
            ("app/pay.faro", 239, 9, 2, 249, 9, 12),
        ],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_16: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 155, 6, 2, 161, 6, 8),
        &[],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 1045, 33, 18, 1107, 33, 80),
        &[
            ("app/pay.faro", 1615, 53, 9, 1629, 53, 23),
            ("app/pay.faro", 1420, 50, 5, 1428, 50, 13),
            ("app/pay.faro", 239, 9, 2, 249, 9, 12),
            ("app/pay.faro", 1546, 51, 96, 1558, 51, 108),
        ],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_17: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 155, 6, 2, 161, 6, 8),
        &[],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 1045, 33, 18, 1107, 33, 80),
        &[
            ("app/pay.faro", 1568, 53, 9, 1582, 53, 23),
            ("app/pay.faro", 1420, 50, 5, 1428, 50, 13),
            ("app/pay.faro", 239, 9, 2, 249, 9, 12),
        ],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_18: &[Chain] = &[
    (
        "W_ASSUMPTION_UNWIRED",
        ("app/pay.faro", 155, 6, 2, 161, 6, 8),
        &[],
    ),
    (
        "W_INACTIVE_GATE",
        ("app/pay.faro", 1080, 33, 53, 1142, 33, 115),
        &[
            ("app/pay.faro", 1615, 53, 9, 1629, 53, 23),
            ("app/pay.faro", 1455, 50, 5, 1463, 50, 13),
            ("app/pay.faro", 239, 9, 2, 249, 9, 12),
            ("app/pay.faro", 1052, 33, 25, 1064, 33, 37),
        ],
    ),
    (
        "W_ASSUMPTION_UNWIRED",
        ("other.faro", 30, 1, 14, 39, 1, 23),
        &[],
    ),
];
const CHAIN_19: &[Chain] = &[
    (
        "W_INACTIVE_GATE",
        ("a.faro", 338, 7, 80, 362, 7, 104),
        &[
            ("a.faro", 258, 7, 0, 396, 7, 138),
            ("a.faro", 263, 7, 5, 264, 7, 6),
            ("a.faro", 25, 1, 13, 26, 1, 14),
            ("a.faro", 37, 1, 25, 38, 1, 26),
        ],
    ),
    (
        "W_INACTIVE_GATE",
        ("a.faro", 479, 8, 82, 503, 8, 106),
        &[
            ("a.faro", 397, 8, 0, 537, 8, 140),
            ("a.faro", 402, 8, 5, 403, 8, 6),
            ("a.faro", 25, 1, 13, 26, 1, 14),
            ("a.faro", 37, 1, 25, 38, 1, 26),
        ],
    ),
];
const CHAIN_20: &[Chain] = &[(
    "W_INACTIVE_GATE",
    ("a.faro", 505, 8, 108, 529, 8, 132),
    &[
        ("a.faro", 397, 8, 0, 563, 8, 166),
        ("a.faro", 402, 8, 5, 403, 8, 6),
        ("a.faro", 25, 1, 13, 26, 1, 14),
        ("a.faro", 37, 1, 25, 38, 1, 26),
        ("a.faro", 467, 8, 70, 470, 8, 73),
    ],
)];
const CHAIN_21: &[Chain] = &[
    (
        "W_INACTIVE_GATE",
        ("a.faro", 338, 7, 80, 362, 7, 104),
        &[
            ("a.faro", 258, 7, 0, 396, 7, 138),
            ("a.faro", 263, 7, 5, 264, 7, 6),
            ("a.faro", 25, 1, 13, 26, 1, 14),
            ("a.faro", 37, 1, 25, 38, 1, 26),
        ],
    ),
    (
        "W_INACTIVE_GATE",
        ("a.faro", 505, 8, 108, 529, 8, 132),
        &[
            ("a.faro", 397, 8, 0, 563, 8, 166),
            ("a.faro", 402, 8, 5, 403, 8, 6),
            ("a.faro", 25, 1, 13, 26, 1, 14),
            ("a.faro", 37, 1, 25, 38, 1, 26),
            ("a.faro", 467, 8, 70, 470, 8, 73),
        ],
    ),
];

/// Compare all ordinary/lifted issues, including the authored order of related causes.
pub(super) fn check_diagnostics(
    pair: &cases::LiftPair,
    requested: bool,
    analysis: &crate::candidate::Analysis,
) {
    use crate::candidate::diagnostics::Location;
    let (baseline, variant) = diagnostic_rows(pair.ids[0]);
    let expected = if requested { variant } else { baseline };
    let actual = match &analysis.result {
        Ok(model) => &model.facts.warnings,
        Err(errors) => {
            let errors = errors.language_ref();
            assert_eq!(errors.stage, Stage::Static);
            &errors.issues
        }
    };
    assert_eq!(actual.len(), expected.len(), "{}", pair.ids[0]);
    let check = |at: &Location, (path, start, line, col, end, last, stop): Point| {
        assert_eq!(at.path.as_ref(), path);
        assert!(at.operation.is_none());
        let utf = &at.utf16;
        assert_eq!(
            (
                at.span.start,
                utf.start.line,
                utf.start.character,
                at.span.end,
                utf.end.line,
                utf.end.character
            ),
            (start, line, col, end, last, stop)
        );
    };
    for (issue, &(code, primary, related)) in actual.iter().zip(expected) {
        assert_eq!((issue.stage, issue.code), (Stage::Static, code));
        check(&issue.primary, primary);
        assert_eq!(issue.related_sites().count(), related.len());
        for (at, &point) in issue.related_sites().zip(related) {
            assert_eq!(at.revision, issue.primary.revision);
            check(at, point);
        }
    }
}

pub(super) fn variant(pair: &cases::LiftPair, origin: Comparison) -> Case {
    let index = match origin {
        Comparison::WhatIf => 0,
        Comparison::Sensitivity => 1,
        _ => panic!("lift origin"),
    };
    Case {
        origin,
        lifts: pair
            .ordered
            .iter()
            .map(|&(ns, name)| Probe::new(ns, name))
            .collect(),
        ..case(pair.ids[index])
    }
}
