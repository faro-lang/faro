//! Frozen no-path comparisons. All private joins are checked before detachment.
use super::{Case, Comparison, cases, run_case};
use crate::{
    candidate::{
        Analysis, analyze,
        claims::Claim,
        evidence::{Assessment, Reason, Status, Trigger, Vacuity},
        inspection::{
            ClaimRequest, Probe, ProofOptions, Scope, Selection, UNRESOLVED, Verdict,
            operations::{
                Advisory, Enumeration,
                claims::{INVALID_EVIDENCE, reconcile},
                classify,
            },
        },
        operational::report::{Origin, Report},
    },
    catalog::snapshot::Snapshot,
};

fn source(base: &Snapshot, id: &str) -> Snapshot {
    let (asset, _) = cases::inventory(id).expect("frozen request");
    cases::fixture(base, asset).expect("exact managed revision")
}

fn request(id: &'static str, request: ClaimRequest) -> Case {
    Case {
        mutation: None,
        paths: vec![],
        id,
        request,
        options: ProofOptions::default(),
        selection: Selection::All,
        origin: Comparison::Proof,
        changes: vec![],
        lifts: vec![],
        budget: usize::MAX,
    }
}

fn assessment(analysis: &Analysis, options: ProofOptions) -> crate::candidate::Assessment<'_> {
    analysis
        .assess_operational(&Scope::Full, &ClaimRequest::All, options)
        .expect("reconciled operational proof")
}

fn report<'a>(raw: &'a Assessment<'_>) -> &'a Report {
    raw.operational.as_ref().expect("checked effects")
}

fn invalid_join(raw: &Assessment<'_>) {
    assert_eq!(
        reconcile(raw, report(raw), None, raw.requested),
        Err(INVALID_EVIDENCE)
    );
}

fn simultaneous(base: &Snapshot) {
    let input = analyze(source(base, "pop.leak"));
    let mut proof = assessment(&input, ProofOptions::default());
    let raw = &mut proof.raw;
    let valid = report(raw).bindings.clone().expect("joins");
    assert_eq!(valid.witnesses.len(), 2);
    let mut terminals = vec![];
    for ((claim, ordinal), (origin, witness)) in &valid.witnesses {
        assert_eq!(*ordinal, 0);
        let Origin::Hit {
            terminal: Some(edge),
            ..
        } = origin
        else {
            panic!("terminal witness")
        };
        terminals.push(*edge);
        let (code, primary, related) = match claim {
            Claim::Invariant(entry, id) => {
                assert_eq!((entry.name(), id.name()), ("f", "closed"));
                (
                    "E_INVARIANT_VIOLATED",
                    (224, 230),
                    vec![(407, 408), (161, 164), (67, 72), (287, 288), (409, 414)],
                )
            }
            Claim::Safety(entry) => {
                assert_eq!(entry.name(), "f");
                (
                    "E_OBLIGATION_LEAK",
                    (67, 72),
                    vec![(134, 149), (417, 428), (398, 404), (287, 288)],
                )
            }
            _ => panic!("independent invariant and obligation"),
        };
        let span = |mark: &crate::candidate::identity::Mark| {
            assert_eq!(mark.location.path.as_ref(), "a.faro");
            (mark.location.span.start, mark.location.span.end)
        };
        assert_eq!(witness.code, code);
        assert_eq!(span(&witness.primary), primary);
        assert_eq!(
            witness.related.iter().map(span).collect::<Vec<_>>(),
            related
        );
    }
    assert_eq!(terminals.first(), terminals.last());
    // Each mutation is a separate copy of the complete validated joins.
    let mut missing = valid.clone();
    let (key, value) = missing.witnesses.pop_first().expect("first witness");
    let mut extra = valid.clone();
    extra
        .witnesses
        .insert((key.0.clone(), key.1 + 1), value.clone());
    let mut swapped = valid.clone();
    let (other, second) = swapped.witnesses.pop_last().expect("second witness");
    swapped.witnesses.insert(other, value);
    swapped.witnesses.insert(key, second);
    let mut lost = valid.clone();
    lost.occurrences.clear();
    for corrupted in [missing, extra, swapped, lost] {
        raw.operational.as_mut().expect("report").bindings = Some(corrupted);
        invalid_join(raw);
    }
    raw.operational.as_mut().expect("report").bindings = Some(valid);
    assert!(reconcile(raw, report(raw), None, raw.requested).is_ok());
}

fn focused(base: &Snapshot) {
    let probe = Probe::new("B", "private_b");
    let wrong = request("nonowner", ClaimRequest::Claims(vec![probe.clone()]));
    assert_eq!(
        run_case(source(base, wrong.id), Scope::Full, &wrong),
        Err(UNRESOLVED)
    );
    for case in [
        request("empty.claim", ClaimRequest::Targets(vec![probe])),
        request("empty.vector", ClaimRequest::Targets(vec![])),
        request("bounds.no_claims", ClaimRequest::All),
    ] {
        let view = run_case(source(base, case.id), Scope::Full, &case)
            .expect("empty selection")
            .inspection;
        assert_eq!(view.verdict, Some(Verdict::Unknown));
        assert_eq!(view.reasons, ["no_claims"]);
        assert!(view.details.claims.iter().all(|c| c.verdict.is_none()));
    }
    for (ids, binding, target, status) in [
        (
            ["pay.inline", "pay.inline.Targets", "pay.inline.Claims"],
            "App::Pay",
            "checkout",
            Verdict::Violated,
        ),
        (
            ["one", "one.Targets", "one.Claims"],
            "A",
            "process",
            Verdict::Proved,
        ),
        (
            [
                "paths.late_return",
                "paths.late_return.Targets",
                "paths.late_return.Claims",
            ],
            "A",
            "f",
            Verdict::Violated,
        ),
        (
            [
                "transport.ack",
                "transport.ack.Targets",
                "transport.ack.Claims",
            ],
            "App::Orders",
            "process_order",
            Verdict::Violated,
        ),
    ] {
        let probe = Probe::new(binding, target);
        for (id, focus) in ids.into_iter().zip([
            ClaimRequest::All,
            ClaimRequest::Targets(vec![probe.clone()]),
            ClaimRequest::Claims(vec![probe]),
        ]) {
            let case = request(id, focus);
            let view = run_case(source(base, id), Scope::Full, &case)
                .expect("authorized scope")
                .inspection;
            assert_eq!(view.verdict, Some(status), "{id}");
            if target == "checkout" {
                assert!(view.presence.violations);
                assert_eq!(view.presence.unknowns, id == "pay.inline");
                let requirement = view
                    .details
                    .claims
                    .iter()
                    .find(|c| c.kind == "idempotence")
                    .expect("inventory");
                assert_eq!(
                    requirement.verdict,
                    (id == "pay.inline").then_some(Verdict::Unknown)
                );
            }
            if target == "f" {
                let exits = view
                    .details
                    .claims
                    .iter()
                    .filter(|c| c.kind == "return")
                    .map(|c| c.verdict)
                    .collect::<Vec<_>>();
                assert_eq!(exits, [Some(Verdict::Proved), Some(Verdict::Violated)]);
            }
        }
    }
}

fn ownership(base: &Snapshot) {
    let input = analyze(source(base, "paths.late_return"));
    let proof = assessment(&input, ProofOptions::default());
    let exits = proof
        .raw
        .outcomes
        .iter()
        .filter_map(|(c, o)| match c {
            Claim::Return(entry, exit) => Some((entry.name(), *exit, o.status, o.trigger)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        exits,
        [
            ("f", 296, Status::Proved, Trigger::Reached),
            ("f", 335, Status::Violated, Trigger::Reached)
        ]
    );
    let links = report(&proof.raw).bindings.as_ref().expect("bindings");
    assert!(
        links
            .witnesses
            .iter()
            .any(
                |((claim, n), (origin, _))| matches!(claim, Claim::Return(_, 335))
                    && *n == 0
                    && matches!(origin, Origin::Site { .. })
            )
    );
    let input = analyze(source(base, "coverage.escalation_direct"));
    let proof = assessment(&input, ProofOptions::default());
    let raw = &proof.raw;
    let review = raw.review.as_ref().expect("validated");
    assert!(review.presence.violations && review.presence.unknowns);
    assert!(
        report(raw)
            .bindings
            .as_ref()
            .expect("joins")
            .witnesses
            .iter()
            .any(|((c, _), (origin, w))| matches!(c, Claim::Escalation(_))
                && matches!(origin, Origin::Static)
                && w.runtime.is_none())
    );
    for id in ["held.skip", "held.loose.skip"] {
        let input = analyze(source(base, id));
        let proof = assessment(&input, ProofOptions::default());
        let bindings = report(&proof.raw).bindings.as_ref().expect("joins");
        assert_eq!(bindings.witnesses.len(), 1);
        let ((c, n), (site, w)) = bindings
            .witnesses
            .first_key_value()
            .expect("invalid Held precondition");
        assert!(
            matches!(c,Claim::Call(step) if step.name()=="b")
                && *n == 0
                && matches!(site, Origin::Site { .. })
        );
        assert_eq!(w.code, "E_REQUIRES_VIOLATED");
        assert_eq!(
            (w.primary.location.span.start, w.primary.location.span.end),
            (128, 150)
        );
        assert!(proof.raw.vacuity.is_empty());
    }
}

fn pressure(base: &Snapshot) {
    for (id, n) in [("bounds.states_2", 2), ("bounds.states_3", 3)] {
        let input = analyze(source(base, id));
        let options = ProofOptions {
            max_states: n,
            ..ProofOptions::default()
        };
        let mut proof = assessment(&input, options);
        let raw = &mut proof.raw;
        let r = report(raw);
        assert_eq!(r.directions.caps, [4096, 16384, 65536, 4096, 1_000_000]);
        let (_, ledger) = r.ledgers.first_key_value().expect("entry");
        assert_eq!((ledger.states, ledger.limit), (n, n));
        let (_, work) = raw
            .review
            .as_ref()
            .expect("review")
            .work
            .first_key_value()
            .expect("work");
        assert_eq!(
            (work.roots, work.visited, work.pending, work.merges),
            (1, n, 0, 0)
        );
        assert_eq!(work.capped, n == 2);
        if n == 2 {
            assert_eq!(raw.status, Status::Unknown);
            let [suffix] = ledger.denied.as_slice() else {
                panic!("one denied destination")
            };
            assert_eq!(suffix.kind, "destination");
            assert_eq!(suffix.reason, Reason::ProofBudget("max_states", 3, 2));
            assert_eq!(suffix.at[4], 2);
            let warning = raw.warnings.pop_first().expect("budget warning");
            assert_eq!(warning.code, "W_UNKNOWN_VERDICT");
            invalid_join(raw);
        } else {
            assert_eq!(raw.status, Status::Proved);
            assert!(ledger.denied.is_empty());
        }
    }
}
fn pressure_held(raw: &Assessment<'_>) {
    let r = report(raw);
    assert_eq!(raw.status, Status::Unknown);
    let (_, ledger) = r.ledgers.first_key_value().expect("Held pressure");
    assert_eq!((ledger.states, ledger.limit, ledger.frontier), (1, 1, 1));
    let [suffix] = ledger.denied.as_slice() else {
        panic!("one unpaid destination")
    };
    assert_eq!(
        (suffix.segment, suffix.kind, suffix.end),
        (2, "destination", 1)
    );
    assert_eq!(suffix.position, [0, 0, 0, 0]);
    assert_eq!(suffix.at, [1, 2, 0, 1, 1, 0]);
    assert_eq!(suffix.reason, Reason::ProofBudget("max_states", 2, 1));
    assert_eq!(raw.warnings.len(), 3);
    for warning in &raw.warnings {
        assert_eq!(warning.reason, suffix.reason);
        assert!(warning.site.as_ref().is_some_and(
            |(path, start, end)| path.as_ref() == "a.faro" && (*start, *end) == (580, 593)
        ));
    }
    for (claim, o) in &raw.outcomes {
        let expected = match claim {
            Claim::Invariant(..) | Claim::Safety(_) => (Status::Unknown, Trigger::Reached),
            Claim::Call(_) => (Status::Unknown, Trigger::Undetermined),
            Claim::Escalation(_) => (Status::Proved, Trigger::Reached),
            _ => panic!("unexpected Held claim"),
        };
        assert_eq!((o.status, o.trigger), expected);
    }
}

fn toggle_view(
    proof: &crate::candidate::Assessment<'_>,
    off: &str,
    id: &str,
    labels: &[&str],
    advisory: Option<Advisory>,
    check_vacuity: bool,
) -> crate::candidate::Inspection {
    let raw = &proof.raw;
    if off == "cap.auto.False" {
        pressure_held(raw);
    }
    let review = raw.review.as_ref().expect("review");
    let (claim, record) = review
        .enumeration
        .first_key_value()
        .expect("registered invariant");
    assert_eq!(review.enumeration.len(), 1);
    assert_eq!(review.advisories.get(claim).copied(), advisory, "{off}");
    let view = proof
        .inspect(&Scope::Full, &Selection::All, usize::MAX)
        .expect("parent projection");
    assert_eq!(
        view.details
            .diagnostics
            .iter()
            .filter(|d| d.code == "W_VACUOUS_INVARIANT")
            .count(),
        usize::from(advisory.is_some())
    );
    if !check_vacuity {
        assert_eq!(record, &Enumeration::NotRequested);
        assert!(raw.vacuity.is_empty());
    } else if off == "held.unselected.False" {
        assert_eq!(record, &Enumeration::Skipped);
        assert_eq!(raw.trigger(claim), Some(Trigger::Skipped));
        assert!(raw.vacuity.is_empty());
    } else {
        let Enumeration::Requested {
            proposals,
            summary,
            designated,
            suite,
        } = record
        else {
            panic!("expected enumeration")
        };
        assert_eq!(summary, &Vacuity::Unavailable);
        assert_eq!(raw.vacuity.get(claim), Some(summary));
        let actual = proposals
            .iter()
            .enumerate()
            .map(|(i, p)| {
                assert_eq!(p.ordinal, i);
                assert_eq!(p.disposition, Vacuity::Unavailable);
                assert!(report(raw).runs.contains_key(&p.family));
                p.label.as_str()
            })
            .collect::<Vec<_>>();
        assert_eq!(actual, labels, "{off}");
        check_trials(id, raw, proposals, designated, suite);
    }
    view
}

fn toggle(base: &Snapshot, ids: [&'static str; 2], labels: &[&str], advisory: Option<Advisory>) {
    let [off, on] = ids;
    let snapshot = source(base, off);
    assert_eq!(snapshot.revision, source(base, on).revision);
    let input = analyze(snapshot.clone());
    let cap = off == "cap.auto.False";
    let skipped = off == "held.unselected.False";
    let request = if skipped {
        ClaimRequest::Targets(vec![Probe::new("A", "c")])
    } else {
        ClaimRequest::All
    };
    let mut work = vec![];
    let [plain, automatic] = [false, true].map(|check_vacuity| {
        let options = ProofOptions {
            check_vacuity,
            max_states: if cap { 1 } else { 100_000 },
            ..ProofOptions::default()
        };
        let id = if check_vacuity { on } else { off };
        let grants = super::Grants::uniform(Scope::Full);
        let case = Case {
            options,
            ..self::request(id, request.clone())
        };
        let controls = crate::candidate::evidence::Inputs {
            automatic: super::mutants::automatic(&snapshot, &case, &grants).unwrap(),
            intent: super::Intent::request(id, Comparison::Proof, Selection::All, vec![]),
            operational_grants: Some(grants),
            ..Default::default()
        };
        let measure = || {
            [
                crate::candidate::inspection::COMPILES.get(),
                crate::candidate::inspection::EXPLORES.get(),
            ]
        };
        let start = measure();
        let proof = input
            .assess_with(
                &Scope::Full,
                &request,
                options,
                crate::candidate::inspection::Capability::Effects,
                controls,
            )
            .expect("authorized toggle");
        let done = measure();
        work.push((done[0] - start[0], done[1] - start[1]));
        let view = toggle_view(&proof, off, id, labels, advisory, check_vacuity);
        let result = run_case(snapshot.clone(), Scope::Full, &case).unwrap();
        assert_eq!(result.inspection, view);
        mutation_budget(&proof, &view);
        proof
    });
    let planned = matches!(on, "held.auto.True" | "held.loose.auto.True");
    // Each admitted descriptor has its own control, candidate and two fresh
    // validations. All four include initial and incremental compilations.
    assert_eq!(
        work[1],
        (
            work[0].0 + 16 * usize::from(planned),
            work[0].1 + 8 * usize::from(planned)
        ),
        "{off}"
    );
    let (a, b) = (&plain.raw, &automatic.raw);
    assert_eq!(a.outcomes, b.outcomes);
    assert_eq!(a.warnings, b.warnings);
    assert_eq!(a.status, b.status);
    let (ra, rb) = (report(a), report(b));
    assert_eq!(ra.directions, rb.directions);
    assert_eq!(ra.events, rb.events);
    assert_eq!(ra.ledgers, rb.ledgers);
    super::records::same_bindings(ra, rb);
    for (raw, enabled) in [(a, false), (b, true)] {
        let variant = &crate::candidate::operational::mutation::trace(raw)
            .unwrap()
            .variant;
        assert_eq!(variant.request, request);
        assert_eq!(variant.requested.check_vacuity, enabled);
        assert_eq!(variant.effective.check_vacuity, enabled);
    }
    assert_eq!(ra.checks, rb.checks);
    assert_eq!(ra.omissions, rb.omissions);
    assert!(ra.runs.keys().eq(rb.runs.keys()));
    for (family, run) in &ra.runs {
        assert_eq!(Some(&run.audit), rb.runs.get(family).map(|r| &r.audit));
    }
}

/// Run only after all explicit execution checks have completed.
pub(super) fn vacuity(base: &Snapshot) {
    assert_eq!(classify(true, &[]), Vacuity::NoMutants);
    assert!(classify(true, &[]).advisory());
    assert_eq!(
        crate::candidate::inspection::operations::warning(&classify(true, &[])),
        Some(("W_VACUOUS_INVARIANT", "no applicable mutants"))
    );
    assert_eq!(classify(false, &[]), Vacuity::Unavailable);
    let held = [
        "skip_step(a)",
        "skip_step(b)",
        "relax_derived_perm(Hold.hold)",
    ];
    toggle(base, ["held.auto.False", "held.auto.True"], &held, None);
    toggle(
        base,
        ["held.loose.auto.False", "held.loose.auto.True"],
        &held,
        None,
    );
    toggle(base, ["cap.auto.False", "cap.auto.True"], &held, None);
    toggle(
        base,
        ["held.unselected.False", "held.unselected.True"],
        &[],
        None,
    );
    toggle(
        base,
        ["one.auto.False", "one.auto.True"],
        &["skip_step(finish)", "relax_derived_perm(Slot.complete)"],
        None,
    );
    toggle(
        base,
        ["transport.ack.auto.False", "transport.ack.auto.True"],
        &[
            "skip_step(handle_msg)",
            "relax_derived_perm(Lifecycle.t_ack)",
        ],
        None,
    );
    toggle(
        base,
        ["loop.auto.False", "loop.auto.True"],
        &["skip_step(x)"],
        Some(Advisory::Unreachable),
    );
    toggle(
        base,
        ["bounds.vacuity.auto.False", "bounds.vacuity.auto.True"],
        &["skip_step(a)", "skip_step(b)"],
        Some(Advisory::ConstantTrue),
    );
}

fn parity(base: &Snapshot) -> Option<String> {
    let native = protocol::native();
    for (id, live) in [
        ("parity.empty_tuple", Status::Violated),
        ("parity.empty_domain", Status::Proved),
        ("parity.unique", Status::Proved),
        ("parity.least", Status::Violated),
    ] {
        let input = analyze(source(base, id));
        let p = assessment(&input, ProofOptions::default());
        let raw = &p.raw;
        let (claim, o) = raw.outcomes.first_key_value().expect("realizability");
        assert!(matches!(claim, Claim::Realizability(_)));
        assert_eq!(raw.outcomes.len(), 1);
        let absent = p.solver == "none" && matches!(id, "parity.least" | "parity.unique");
        protocol::parity(&input, id, &p, native.as_deref());
        if absent {
            assert_eq!(o.status, Status::Unknown);
            assert!(o.reasons.contains(&Reason::MissingEvidence("solver")));
        } else {
            assert_eq!(o.status, live);
        }
        assert_eq!(
            o.trigger,
            if absent {
                Trigger::Undetermined
            } else if id == "parity.empty_domain" {
                Trigger::Unreachable
            } else {
                Trigger::Reached
            }
        );
    }
    protocol::exercise(native.is_some());
    native
}

// The c watchdog remains an isolated sacrificial invocation. Its exit
// status belongs to the coordinator. No child failure can select an
// assessment mode, emit a case frame or return a model verdict here.
mod protocol {
    use super::{
        Analysis, Claim, ClaimRequest, Probe, ProofOptions, Reason, Scope, Selection, Snapshot,
        Status, Verdict, analyze, report,
    };
    use crate::{
        candidate::{
            Assessment,
            calls::domains::{self, Domain},
            destination::Context,
            evidence::Inputs,
            fixtures::Temp,
            graph::Index,
            identity::File,
            inspection::{COMPILES, Capability, EXPLORES, Grants, LOOKUPS, UNRESOLVED},
            operational::{
                limits::QUERIES,
                partition::fresh_bytes,
                report::Report,
                values::{self, Value, enumerate},
            },
        },
        catalog::snapshot::Source,
        check::{
            e2_smt::{
                assignment,
                paths::{Error, GuardControl, GuardInjection, Solver},
            },
            smt_solver::staged::{Backend, Direction, ProtocolError},
        },
    };
    use std::{process::Command, sync::atomic::Ordering};

    // Keep a single copy of c's private status-only transport. This is
    // compile-time test source, never a request, oracle or discovered file.
    const C_PROTOCOL: &str = include_str!("../../m10c_tests/protocol.rs");
    const NO: &str = "(set-logic QF_LIA)\n(assert false)\n";
    const YES: &str = "(set-logic QF_LIA)\n(assert true)\n";

    fn double(name: &str) -> Command {
        if name == "unavailable" {
            return Command::new("absent\0z3");
        }
        let (_, body) = C_PROTOCOL
            .split_once("const DOUBLE: &str = r#\"")
            .expect("c protocol double");
        let (script, _) = body.split_once("\"#;").expect("end of c double");
        let mut command = Command::new("python3");
        command.args(["-I", "-B", "-u", "-c", script, name]);
        command
    }

    fn ordinary(body: &str) -> Analysis {
        let input = analyze(
            Snapshot::synthetic(&[Source {
                path: "a.faro".into(),
                text: format!("namespace A\n{body}"),
            }])
            .expect("c protocol source"),
        );
        assert!(input.result.is_ok(), "{:?}", input.result.as_ref().err());
        input
    }

    fn controls(baseline: Command, name: &str) -> Inputs {
        Inputs {
            operational_grants: Some(Grants::uniform(Scope::Full)),
            guards: Some(GuardControl {
                baseline,
                first: GuardInjection {
                    command: double(name),
                    abort_after: (name == "abort_after_unsat").then_some(1),
                    fault: match name {
                        "write_io" => Some(Direction::Write),
                        "read_io" => Some(Direction::Read),
                        "simultaneous_write_failure" => Some(Direction::Both),
                        _ => None,
                    },
                },
            }),
            ..Inputs::default()
        }
    }

    fn injected(input: &Analysis, controls: Inputs) -> Assessment<'_> {
        let grants = controls.operational_grants.clone().unwrap();
        let p = input
            .assess_with(
                &grants.ceiling,
                &ClaimRequest::All,
                ProofOptions::default(),
                Capability::Effects,
                controls,
            )
            .expect("authorized protocol assessment");
        assert_eq!(p.raw.operational_grants, Some(grants));
        assert!(p.raw.review.is_some() && report(&p.raw).directions.edition.effects());
        p
    }

    /// Identify the native solver independently of every proof obligation.
    pub(super) fn native() -> Option<String> {
        let mut backend = Backend::default();
        match backend.start() {
            Err(ProtocolError::Absent) => {
                assert!(backend.versions().is_empty());
                assert_eq!(backend.reaped.load(Ordering::SeqCst), 0);
                None
            }
            Err(error) => panic!("invalid native solver identity: {error:?}"),
            Ok(session) => {
                let batch = session.finish().expect("native EOF and clean exit");
                assert!(batch.statuses.is_empty());
                assert_eq!(backend.versions(), std::slice::from_ref(&batch.version));
                assert_eq!(backend.reaped.load(Ordering::SeqCst), 1);
                Some(batch.version)
            }
        }
    }

    fn parity_queries(unique: bool) -> Vec<(String, &'static str)> {
        const CHALLENGE: &str = "(set-logic LIA)\n(declare-const v0 Int)\n";
        const FIXED: &str = "(set-logic QF_LIA)\n(declare-const v0 Int)\n(declare-const v1 Int)\n(declare-const v2 Int)\n";
        const LEGAL: &str =
            "(and (<= 0 v1) (<= v1 10) (<= 0 v2) (<= v2 10) (= (+ v1 v2) v0) (= (- v1 v2) 1))";
        let domain = if unique {
            "(<= 3 v0) (<= v0 3)"
        } else {
            "(<= 0 v0) (<= v0 10)"
        };
        let condition = format!("(and {domain} (not (exists ((v1 Int) (v2 Int)) {LEGAL})))");
        let x = if unique { 3 } else { 0 };
        let yes = if unique { "unsat" } else { "sat" };
        let mut expected = vec![(format!("{CHALLENGE}(assert {condition})\n"), yes)];
        if !unique {
            for n in [5, 2, 1, 0] {
                expected.push((
                    format!("{CHALLENGE}(assert (and {condition} (<= v0 {n})))\n"),
                    "sat",
                ));
            }
        }
        expected.push((
            format!("{CHALLENGE}(assert (and {condition} (= v0 {x})))\n"),
            yes,
        ));
        let challenge = format!("(and (= v0 {x}) {LEGAL})");
        expected.push((
            format!("{FIXED}(assert {challenge})\n"),
            if unique { "sat" } else { "unsat" },
        ));
        if unique {
            for (extra, answer) in [
                ("(<= v1 5)", "sat"),
                ("(<= v1 2)", "sat"),
                ("(<= v1 1)", "unsat"),
                ("(= v1 2) (<= v2 5)", "sat"),
                ("(= v1 2) (<= v2 2)", "sat"),
                ("(= v1 2) (<= v2 1)", "sat"),
                ("(= v1 2) (<= v2 0)", "unsat"),
                ("(= v1 2) (= v2 1)", "sat"),
            ] {
                expected.push((
                    format!("{FIXED}(assert (and {challenge} {extra}))\n"),
                    answer,
                ));
            }
        }
        expected
    }

    fn work(r: &Report, queries: usize, typed: usize, identity: Option<&str>, sessions: usize) {
        assert_eq!(r.solver.scripts().count(), queries);
        assert_eq!(r.solver.statuses().count(), queries);
        assert_eq!(r.solver.backend.reaped.load(Ordering::SeqCst), sessions);
        assert_eq!(r.directions.versions, r.solver.versions());
        assert_eq!(r.solver.versions().len(), sessions);
        assert!(
            r.solver
                .versions()
                .iter()
                .all(|v| Some(v.as_str()) == identity)
        );
        assert!(r.solver.guards.is_empty() && r.runs.is_empty());
        assert_eq!(r.ledgers.len(), 1);
        let ledger = r.ledgers.values().next().unwrap();
        assert_eq!(QUERIES - ledger.remaining, queries);
        assert_eq!(ledger.typed, typed);
        assert_eq!(
            (
                ledger.states,
                ledger.combinations,
                ledger.frontier,
                ledger.seed_assignments
            ),
            (0, 0, 0, 0)
        );
    }

    fn missing(p: &Assessment<'_>, unique: bool) {
        let raw = &p.raw;
        let r = report(raw);
        let (id, outcome) = raw.outcomes.first_key_value().unwrap();
        assert_eq!(
            (raw.status, outcome.status),
            (Status::Unknown, Status::Unknown)
        );
        assert!(outcome.witnesses.is_empty() && r.checks.is_empty());
        let [(owner, site, reason)] = r.omissions.as_slice() else {
            panic!("one missing obligation")
        };
        assert_eq!(owner, id);
        assert_eq!(reason, &Reason::MissingEvidence("solver"));
        let span = site.mark.location.span;
        assert_eq!(
            (span.start, span.end),
            if unique { (175, 233) } else { (176, 234) }
        );
        let warning = raw.warnings.first().unwrap();
        assert_eq!(raw.warnings.len(), 1);
        assert_eq!(warning.claim.as_ref(), Some(owner));
        assert_eq!(warning.code, "W_UNKNOWN_VERDICT");
        assert_eq!(&warning.reason, reason);
        assert_eq!(
            warning.site,
            Some(("app/z3probe.faro".into(), span.start, span.end))
        );
        let expected = if unique { (122, 154) } else { (123, 155) };
        assert_eq!(
            warning.related,
            [("app/z3probe.faro".into(), expected.0, expected.1)]
        );
        let view = p
            .inspect(&Scope::Full, &Selection::All, usize::MAX)
            .unwrap();
        assert_eq!(view.verdict, Some(Verdict::Unknown));
        assert!(view.presence.unknowns && !view.presence.violations);
    }

    fn contract(p: &Assessment<'_>, unique: bool, empty: bool) {
        let r = report(&p.raw);
        let [(claim, site, what, row, output)] = r.checks.as_slice() else {
            panic!("one contract check")
        };
        let outcome = &p.raw.outcomes[claim];
        assert!(r.omissions.is_empty());
        if empty {
            assert!(row.is_empty());
        } else {
            let x = if unique { 3 } else { 0 };
            assert_eq!(row.len(), 1);
            assert_eq!(row["x"], Value::Int(x));
            // Check every pair independently, including uniqueness and
            // the contradiction at x=0 implied by 2a=x+1.
            let legal = (0..=10)
                .flat_map(|a| (0..=10).map(move |b| (a, b)))
                .filter(|&(a, b)| a + b == x && a - b == 1)
                .collect::<Vec<_>>();
            assert_eq!(legal, if unique { vec![(2, 1)] } else { vec![] });
        }
        if unique {
            assert_eq!(*what, "legal");
            let Some(Value::Record(pair)) = output else {
                panic!("concrete output")
            };
            assert_eq!(pair.len(), 2);
            assert_eq!(pair["a"], Value::Int(2));
            assert_eq!(pair["b"], Value::Int(1));
            assert!(outcome.witnesses.is_empty());
        } else {
            assert_eq!(*what, "impossible");
            assert!(output.is_none());
            let [hit] = outcome.witnesses.as_slice() else {
                panic!("one impossible input")
            };
            assert_eq!(hit.code, "E_CONTRACT_MISMATCH");
            assert_eq!(hit.primary, site.mark);
            let [related] = hit.related.as_slice() else {
                panic!("output type")
            };
            let a = hit.primary.location.span;
            let b = related.location.span;
            assert_eq!(
                (a.start, a.end, b.start, b.end),
                if empty {
                    (76, 87, 57, 66)
                } else {
                    (176, 234, 123, 155)
                }
            );
        }
    }

    /// Join the frozen source, native assessment and unanswered challenge.
    pub(super) fn parity(input: &Analysis, id: &str, p: &Assessment<'_>, native: Option<&str>) {
        assert_eq!(p.solver, if native.is_some() { "z3" } else { "none" });
        let r = report(&p.raw);
        let startup = usize::from(native.is_some());
        if matches!(id, "parity.empty_domain" | "parity.empty_tuple") {
            let empty = id == "parity.empty_tuple";
            work(r, 0, if empty { 3 } else { 1 }, native, startup);
            if empty {
                contract(p, false, true);
            } else {
                assert!(r.checks.is_empty() && r.omissions.is_empty());
            }
            return;
        }
        let unique = id == "parity.unique";
        let ordered = parity_queries(unique);
        if native.is_some() {
            work(r, if unique { 11 } else { 7 }, 0, native, 2);
            assert_eq!(
                r.solver
                    .scripts()
                    .zip(r.solver.statuses())
                    .collect::<Vec<_>>(),
                ordered
            );
            contract(p, unique, false);
        } else {
            work(r, 0, 0, None, 0);
            missing(p, unique);
        }
        // A protocol double answers only the first challenge with unknown.
        // Its framed identity must never be treated as a native proof.
        let unanswered = injected(input, controls(double("unanswered"), "normal"));
        missing(&unanswered, unique);
        let lost = report(&unanswered.raw);
        work(lost, 1, 0, Some("4.0"), 2);
        assert_eq!(lost.solver.scripts().next().unwrap(), ordered[0].0);
        assert_eq!(lost.solver.statuses().next(), Some("unknown"));
        assert!(!lost.solver.last_committed());
        let repeated = super::assessment(input, ProofOptions::default());
        let rerun = report(&repeated.raw);
        work(rerun, ordered.len() * startup, 0, native, 2 * startup);
        assert_eq!(repeated.raw.outcomes, p.raw.outcomes);
        assert_eq!(rerun.checks, r.checks);
        assert_eq!(rerun.omissions, r.omissions);
        assert_eq!(rerun.ledgers, r.ledgers);
        assert!(rerun.solver.scripts().eq(r.solver.scripts()));
        assert!(rerun.solver.statuses().eq(r.solver.statuses()));
        assert!(!std::sync::Arc::ptr_eq(
            &r.solver.backend.reaped,
            &rerun.solver.backend.reaped
        ));
    }

    fn guards(restart: bool) -> Analysis {
        let extra = if restart {
            "flow z for c.next {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)}
             steps {t:c.tick() if input.x == 1 {return ok()} else {return ok()}}}"
        } else {
            ""
        };
        ordinary(&format!(
            r#"
        relaxations {{nc:"One step completes."}}
        component c {{
            port first(x:Int(0..0)) port next(x:Int(1..1))
            port tick() port independent() port take(x:Int(1..10))
        }}
        flow a for c.first {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}}
            steps {{p:c.tick() if input.x == 1 {{return ok()}} else {{return ok()}}}}}}
        flow b for c.independent {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}}
            steps {{s:c.take(0) return ok()}}}}
        {extra}
    "#
        ))
    }

    fn denied(input: &Analysis) {
        // A spawn marker is independent of the compile/explore counters.
        let temp = Temp::new();
        let marker = temp.dir.join("unexpected-launch");
        let mut baseline = Command::new("python3");
        baseline
            .args([
                "-I",
                "-B",
                "-u",
                "-c",
                "import sys; open(sys.argv[1],'xb').close()",
            ])
            .arg(&marker);
        let mut setup = controls(baseline, "normal");
        setup.operational_grants.as_mut().unwrap().current = Scope::Public;
        let before = (LOOKUPS.get(), COMPILES.get(), EXPLORES.get());
        let result = input.assess_with(
            &Scope::Full,
            &ClaimRequest::Claims(vec![Probe::new("A", "a")]),
            ProofOptions::default(),
            Capability::Effects,
            setup,
        );
        assert!(matches!(result, Err(error) if error == UNRESOLVED));
        assert_eq!((LOOKUPS.get(), COMPILES.get(), EXPLORES.get()), before);
        assert!(!marker.try_exists().unwrap());
    }

    fn independent(p: &Assessment<'_>, failed: bool) {
        let r = report(&p.raw);
        let bad = r
            .checks
            .iter()
            .filter(|(_, _, what, ..)| *what == "bad_argument")
            .collect::<Vec<_>>();
        let [(claim, site, _, row, _)] = bad.as_slice() else {
            panic!("independent call")
        };
        let Claim::Call(step) = claim else {
            panic!("wrong owner")
        };
        assert_eq!(step.name(), "s");
        assert_eq!(step.parent().unwrap().name(), "b");
        let outcome = &p.raw.outcomes[claim];
        let [witness] = outcome.witnesses.as_slice() else {
            panic!("lost independent witness")
        };
        assert_eq!(witness.code, "E_REQUIRES_VIOLATED");
        assert_eq!(witness.primary, site.mark);
        assert_eq!(witness.runtime, site.node);
        let files = File::all(&p.raw.input.graph.catalog);
        let mut ctx = Context::new(
            Index::new(&p.raw.input.graph.source, &files),
            &p.raw.input.lowered.expansion,
        );
        ctx.declarations
            .primary
            .clone_from(&p.raw.input.lowered.primary);
        let bound = domains::parameters(&ctx, &p.raw.input.facts.callees[step]).unwrap();
        let [(name, Domain::Int(lo, hi))] = bound.as_slice() else {
            panic!("required interval")
        };
        assert_eq!((name.as_str(), *lo, *hi), ("x", 1, 10));
        assert_eq!(row[name], Value::Int(0));
        assert_eq!(outcome.status, Status::Violated);
        assert_eq!(p.raw.status, Status::Violated);
        let view = p
            .inspect(&Scope::Full, &Selection::All, usize::MAX)
            .unwrap();
        assert_eq!(view.verdict, Some(Verdict::Violated));
        assert!(view.presence.violations);
        assert_eq!(view.presence.unknowns, failed);
    }

    fn guard_outcome(
        name: &str,
        failure: Option<ProtocolError>,
        probes: usize,
        tentative: &[bool],
    ) {
        use ProtocolError::{Absent, Identity, Version};
        let restart = failure.is_some() && !matches!(failure, Some(Absent | Identity));
        let input = guards(restart);
        let counts = (COMPILES.get(), EXPLORES.get());
        let p = injected(&input, controls(double("normal"), name));
        assert!(COMPILES.get() > counts.0 && EXPLORES.get() > counts.1);
        let r = report(&p.raw);
        let attempts = &r.solver.guards;
        assert_eq!(attempts.len(), 1 + usize::from(restart), "{name}");
        let first = &attempts[0];
        assert_eq!(first.failure, failure, "{name}");
        assert_eq!(first.scripts, [NO, YES]);
        assert_eq!(first.queries, probes);
        assert_eq!(first.tentative, tentative);
        assert_eq!(first.reaped, failure != Some(Absent));
        let version = match failure {
            Some(Absent) => vec!["4.0"],
            Some(Identity) => vec!["4.0", "4.1"],
            Some(Version) | None => vec!["4.0", "4.0"],
            _ => vec!["4.0", "4.0", "4.0"],
        };
        assert_eq!(r.directions.versions, version);
        assert_eq!(r.solver.versions(), version);
        assert_eq!(
            r.solver.backend.reaped.load(Ordering::SeqCst),
            1 + usize::from(first.reaped) + usize::from(restart)
        );
        assert_eq!(
            r.ledgers
                .values()
                .map(|w| QUERIES - w.remaining)
                .sum::<usize>(),
            probes + 2 * usize::from(restart)
        );
        let edge = |label: &str| {
            r.edges
                .iter()
                .any(|(s, ..)| s.step.as_ref().is_some_and(|id| id.name() == label))
        };
        let pruned = r
            .branches
            .iter()
            .filter_map(|(site, arm, n)| {
                (site.step.as_ref()?.name() == "p" && *n == 0).then_some(*arm)
            })
            .collect::<Vec<_>>();
        if failure.is_some() {
            assert!(first.committed.is_none() && pruned.is_empty() && !edge("p"));
            let [(claim, site, reason)] = r.omissions.as_slice() else {
                panic!("{name}: {:?}", r.omissions)
            };
            assert_eq!(site.node, Some(0));
            assert_eq!(site.step.as_ref().unwrap().name(), "p");
            assert_eq!(*reason, Reason::MissingEvidence("uncommitted_batch"));
            assert_eq!(p.raw.outcomes[claim].status, Status::Unknown);
            assert!(p.raw.outcomes[claim].witnesses.is_empty());
            assert_eq!(
                QUERIES - r.ledgers[&site.family.as_ref().unwrap().0].remaining,
                probes
            );
        } else {
            assert_eq!(pruned, [0]);
            assert!(edge("p") && r.omissions.is_empty());
            let batch = first.committed.as_ref().unwrap();
            assert_eq!(batch.statuses, [false, true]);
            assert_eq!(batch.version, "4.0");
            assert_eq!(batch.id, 2);
        }
        assert_eq!(edge("t"), restart);
        if restart {
            let next = &attempts[1];
            assert_eq!(next.scripts, [YES, NO]);
            assert_eq!(next.queries, 2);
            assert!(next.reaped && next.failure.is_none());
            let committed = next.committed.as_ref().unwrap();
            assert_eq!(committed.id, 3);
            assert_eq!(committed.statuses, [true, false]);
            assert_eq!(committed.version, "4.0");
        }
        independent(&p, failure.is_some());
    }

    fn guard_faults() {
        use ProtocolError as P;
        denied(&guards(false));
        guard_outcome("normal", None, 2, &[false, true]);
        let cases: [(&str, P, usize, &[bool]); 19] = [
            ("before_start", P::Start, 1, &[]),
            ("malformed_status", P::Status, 1, &[]),
            ("duplicate_status", P::End, 1, &[]),
            ("wrong_end", P::End, 1, &[]),
            ("eof", P::Eof, 1, &[]),
            ("read_io", P::Io, 1, &[]),
            ("write_io", P::Io, 1, &[]),
            ("stale_between", P::Start, 2, &[false]),
            ("missing_second", P::Status, 2, &[false]),
            ("bad_second_end", P::End, 2, &[false]),
            ("sat_trailer", P::Trailer, 2, &[false, true]),
            ("nonzero_exit", P::Exit, 2, &[false, true]),
            ("unknown", P::Unknown, 2, &[false]),
            ("identity_change", P::Identity, 2, &[false, true]),
            ("identity_invalid", P::Version, 0, &[]),
            ("unavailable", P::Absent, 0, &[]),
            ("abort_after_unsat", P::Abort, 1, &[false]),
            ("flood", P::Oversize, 1, &[]),
            ("simultaneous_write_failure", P::Io, 1, &[]),
        ];
        for (name, error, queries, tentative) in cases {
            guard_outcome(name, Some(error), queries, tentative);
        }
        guard_outcome("normal", None, 2, &[false, true]);
    }

    fn frame_limits() {
        for padding in [4096, 4097] {
            let mut backend = Backend::default();
            backend.command = Some(double("normal"));
            backend.padding = padding;
            let mut session = backend.start().expect("frame double");
            let reply = session.check(NO).and_then(|_| session.finish());
            assert_eq!(backend.versions(), ["4.0"]);
            assert_eq!(backend.reaped.load(Ordering::SeqCst), 1);
            if padding == 4096 {
                let batch = reply.expect("exact frame limit");
                assert_eq!(batch.statuses, [false]);
                assert_eq!(batch.version, "4.0");
                assert_eq!(batch.id, 1);
            } else {
                assert_eq!(reply, Err(ProtocolError::Oversize));
            }
        }
    }

    fn model_queries(invalid: bool) -> Vec<String> {
        const HEADER: &str = "(set-logic QF_LIA)\n(declare-const v0 Int)\n(declare-const v1 Int)\n";
        const QUESTION: &str = "(and (<= 0 v0) (<= v0 2) (<= 0 v1) (<= v1 2) (= (+ v0 v1) 2))";
        let mut scripts = vec![format!("{HEADER}(assert {QUESTION})\n")];
        let mut checks = vec!["(<= v0 1)", "(<= v0 0)", "(= v0 0) (<= v1 1)"];
        if invalid {
            checks.extend(["(= v0 0) (<= v1 0)", "(= v0 0) (= v1 0)"]);
        } else {
            checks.push("(= v0 0) (= v1 2)");
        }
        scripts.extend(
            checks
                .into_iter()
                .map(|extra| format!("{HEADER}(assert (and {QUESTION} {extra}))\n")),
        );
        scripts
    }

    fn model(name: &str, expected: &[&str], attempt: Option<&[i64]>) {
        let dir = Temp::new();
        let log = dir.dir.join("private-model-order");
        let commit = matches!(name, "forward" | "reverse");
        let mut command = double(name);
        if commit {
            command.arg(&log);
        }
        let mut solver = Solver::default();
        solver.backend.command = Some(command);
        solver.interrupt = match name {
            "bare_sat" => Some(1),
            "partial" => Some(2),
            _ => None,
        };
        let mut budget = 20;
        let mut evaluated = None;
        let result = solver.solve_checked(&[(0, 2); 2], "(= (+ v0 v1) 2)", &mut budget, |row| {
            let Some([a, b]) = row else {
                return false;
            };
            let checks = [
                (0..=2).contains(a),
                (0..=2).contains(b),
                a.checked_add(*b) == Some(2),
            ];
            evaluated = Some(checks);
            checks.into_iter().all(|test| test)
        });
        assert_eq!(solver.last_committed(), commit);
        assert_eq!(solver.versions(), ["4.0"]);
        assert_eq!(solver.backend.reaped.load(Ordering::SeqCst), 1);
        assert_eq!(20 - budget, expected.len());
        assert_eq!(solver.statuses().collect::<Vec<_>>(), expected);
        let scripts = model_queries(name == "invalid_model");
        assert_eq!(
            solver.scripts().collect::<Vec<_>>(),
            &scripts[..expected.len()]
        );
        assert_eq!(solver.last_values().filter(|v| v.len() == 2), attempt);
        if commit {
            let internal = std::fs::read_to_string(log).unwrap();
            let first = if name == "forward" {
                "[0, 2]\n[0, 2]\n"
            } else {
                "[2, 0]\n[1, 1]\n"
            };
            assert_eq!(internal, format!("{first}[0, 2]\nnull\n[0, 2]\n"));
            assert_eq!(result, Ok(Some(vec![0, 2])));
            assert_eq!(evaluated, Some([true; 3]));
        } else {
            assert_eq!(result, Err(Error::Missing));
            assert_eq!(
                evaluated,
                (name == "invalid_model").then_some([true, true, false])
            );
        }
    }

    fn models() {
        for name in ["forward", "reverse"] {
            model(name, &["sat", "sat", "sat", "unsat", "sat"], Some(&[0, 2]));
        }
        model("bare_sat", &["sat"], None);
        model("partial", &["sat", "sat"], None);
        model(
            "contradiction",
            &["sat", "sat", "sat", "unsat", "unsat"],
            Some(&[0, 2]),
        );
        model("invalid_model", &["sat"; 6], Some(&[0, 0]));
        model("unanswered", &["unknown"], None);
    }

    fn typed() {
        use faro_syntax::syntax::ast::BinaryOp as Op;
        let input = ordinary(
            "datastore db:relational {schema orders {[pk] id:Uuid} schema users {[pk] id:Uuid}} component c {port f(order_id:Id<db.orders>,user_id:Id<db.users>,color:Enum['Blue','Amber'],flag:Bool,n:Int(-4..3),maybe:Int(1..1)?,text:Text(1..2,bytes),blob:Bytes(1..1))}",
        );
        let p = super::assessment(&input, ProofOptions::default());
        let r = report(&p.raw);
        assert!(r.solver.scripts().next().is_none() && r.solver.guards.is_empty());
        let m = p.raw.input;
        let files = File::all(&m.graph.catalog);
        let mut ctx = Context::new(Index::new(&m.graph.source, &files), &m.lowered.expansion);
        ctx.declarations.primary.clone_from(&m.lowered.primary);
        let port = ctx.declarations.ports.keys().next().unwrap();
        let (params, _) = domains::signature(&ctx, port).unwrap();
        let domain = |i: usize| &params[i].1;
        let first = |i| enumerate(domain(i)).unwrap().remove(0);
        let Value::Tag(tag) = first(2) else {
            panic!("enum")
        };
        assert_eq!(tag.trim_matches('\''), "Blue");
        assert_eq!(first(3), Value::Bool(false));
        assert_eq!(first(4), Value::Int(-4));
        assert_eq!(first(5), Value::None);
        let classes = |values: [(usize, Value); 3], capacity| {
            let typed = values.map(|(i, v)| {
                assert!(v.accepts(domain(i)));
                (domain(i), v)
            });
            assignment::partition(&typed, capacity).unwrap()
        };
        assert_eq!(
            classes([(0, first(0)), (1, first(1)), (0, first(0))], usize::MAX),
            [0, 0, 0]
        );
        assert_eq!(
            classes(
                ["é", "ab", "ab"].map(|v| (6, Value::Text(v.into()))),
                usize::MAX
            ),
            [0, 1, 1]
        );
        assert_eq!(
            classes([0, 255, 0].map(|v| (7, Value::Bytes(vec![v]))), 256),
            [0, 1, 0]
        );
        let alias = Domain::Record(vec![
            ("a".into(), domain(0).clone()),
            ("b".into(), domain(0).clone()),
        ]);
        assert_eq!(enumerate(&alias).unwrap().len(), 2);
        assert!(!first(0).accepts(domain(1)));
        assert!(!Value::Text("é".into()).accepts(&Domain::Text(1, 1, true)));
        assert!(Value::Text("é".into()).accepts(&Domain::Text(1, 1, false)));
        assert!(!Value::Bytes(vec![]).accepts(&Domain::Bytes(1, 1)));
        let occupied = (0..=u8::MAX)
            .map(|v| Value::Bytes(vec![v]))
            .collect::<Vec<_>>();
        assert_eq!(fresh_bytes(1, 1, &occupied).unwrap(), None);
        assert!(values::checked_integer(Op::Add, i128::MAX, 1).is_err());
        let sum = values::checked_integer(Op::Add, 2, 1).unwrap();
        assert_eq!(
            values::binary(Op::Eq, Value::Int(sum), Value::Int(2)).unwrap(),
            Value::Bool(false)
        );
    }

    fn real(installed: bool) {
        let mut solver = Solver::default();
        let mut remaining = 128;
        let formula = "(not (exists ((y Int)) (and (>= y 0) (= (* y 2) v0))))";
        let odd = solver.solve(&[(0, 10)], formula, &mut remaining);
        if !installed {
            assert_eq!(odd, Err(Error::Missing));
            assert_eq!(solver.backend(), ("none", None));
            assert_eq!(remaining, 128);
            return;
        }
        assert_eq!(odd, Ok(Some(vec![1])));
        assert_eq!(solver.solve(&[(2, 2)], formula, &mut remaining), Ok(None));
        assert_eq!(
            solver.solve(&[(i64::MIN, i64::MAX)], "(= v0 (- 17))", &mut remaining),
            Ok(Some(vec![-17]))
        );
        assert_eq!(solver.solve(&[], "true", &mut 1), Err(Error::Budget));
        assert_eq!(solver.solve(&[], "false", &mut 0), Err(Error::Budget));
        assert_eq!(solver.solve(&[], "true", &mut 2), Ok(Some(vec![])));
        assert_eq!(solver.versions().len(), 5);
        assert!(solver.versions().windows(2).all(|pair| pair[0] == pair[1]));
        assert_eq!(solver.backend.reaped.load(Ordering::SeqCst), 5);
    }

    /// Repeat c's protocol controls except for the separately supervised watchdog.
    pub(super) fn exercise(installed: bool) {
        real(installed);
        guard_faults();
        frame_limits();
        models();
        typed();
    }
}

fn directional(base: &Snapshot) {
    for (id, code) in [
        ("sources.overflow", "E_COUNTER_OVERFLOW"),
        ("waits.self", "E_SELF_DEADLOCK"),
        ("waits.mutual_opposite", "E_DEADLOCK"),
    ] {
        let input = analyze(source(base, id));
        let p = assessment(&input, ProofOptions::default());
        assert_eq!(p.raw.status, Status::Violated, "{id}");
        assert!(
            p.raw
                .outcomes
                .values()
                .flat_map(|o| &o.witnesses)
                .any(|w| w.code == code),
            "{id}"
        );
    }
    for id in [
        "directions.one_way",
        "waits.implicit",
        "obligations.timer_common",
        "obligations.timer_disjoint",
    ] {
        let input = analyze(source(base, id));
        let p = assessment(&input, ProofOptions::default());
        assert_eq!(p.raw.status, Status::Proved, "{id}");
        let r = report(&p.raw);
        assert_eq!(r.directions.entries.len(), 2);
        let view = p
            .inspect(&Scope::Full, &Selection::All, usize::MAX)
            .expect("full scope");
        assert_eq!(view.details.coverage.len(), 2);
        if id == "directions.one_way" {
            for (entry, d) in &r.directions.entries {
                let selected = d
                    .selected
                    .iter()
                    .map(crate::candidate::DeclId::name)
                    .collect::<Vec<_>>();
                assert_eq!(
                    selected,
                    if entry.name() == "f" {
                        vec!["f", "g"]
                    } else {
                        vec!["g"]
                    }
                );
            }
        }
    }
}

/// Run the phase-three comparisons in both invocations of the registered root.
pub(super) fn controls(base: &Snapshot) -> Option<String> {
    antecedents(base);
    simultaneous(base);
    focused(base);
    ownership(base);
    pressure(base);
    let native = parity(base);
    directional(base);
    limits(base);
    static_orders(base);
    writers(base);
    feasible(base);
    directions(base);
    timers(base);
    schema(base);
    delivery_limits(base);
    dispatch(base);
    native
}
const POP_LEAK: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
obligation Frame
component c {
  port run()
  port push() { returns { ok:void creates [Frame] } }
  port pop() { returns { ok:void } }
}
[check:on_flow_exit] invariant closed { !obligation.active(Frame) }
[enforces: [closed]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { a:c.push() b:c.pop() return ok() }
}
"#;

const BOUNDS_NO_CLAIMS: &str = r"namespace A
component c {port run()}
";

const BOUNDS_STATES_2: &str = r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick()}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}
"#;

const BOUNDS_VACUITY: &str = r#"namespace A
relaxations { nc:"The actor finishes without crash." }
component c {port run() port tick() port take(x:Int(1..10))}
[check:always] invariant safe {true} [enforces:[safe]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if false {goto b} else {return ok()} b:c.take(1) return ok()}}
"#;

const COVERAGE_ESCALATION_DIRECT: &str = r"faro 0.3
namespace A
obligation Debt obligation Outstanding
component c {port run() port tick() port work() {returns {ok:void,logic_err:['Bad']}} [compensation] port clean() {returns {ok:void transforms [Debt] => Outstanding}}}
flow f for c.run {concurrency {max_actors:3} steps {x:c.work() catch {'Bad' => goto recover} return ok()} compensate {recover:c.clean() return ok()}}
";

const DIRECTIONS_ONE_WAY: &str = r#"namespace A
relaxations { nc:"The actor finishes without crash." }
component c {port enter() port other() port tick()}
flow f for c.enter {concurrency {conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}
flow g for c.other {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}
"#;

const LOOP: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {port run() port tick()}
obligation Frame
[check:on_flow_exit] invariant closed { !obligation.active(Frame) }
[enforces: [closed]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { x:c.tick() goto x }
}
"#;

const OBLIGATIONS_TIMER_COMMON: &str = r#"namespace A
relaxations {r: "First." s: "Second."}
component c {port run() port other() port tick()
 [states: ['Ready','Expired']] machine M {
 [unless_relaxed_by: [r, s]] expire: 'Ready' -> 'Expired' on timer(close)
 ['Ready','Expired'] -> self on tick
 }}
flow f for c.run {concurrency {conflicts: [g], relaxed_by: [s]} steps {a: c.tick() return ok()}}
flow g for c.other {concurrency {conflicts: [f], relaxed_by: [s]} steps {b: c.tick() return ok()}}
"#;

const OBLIGATIONS_TIMER_DISJOINT: &str = r#"namespace A
relaxations {r: "First." s: "Second."}
component c {port run() port other() port tick()
 [states: ['Ready','Expired']] machine M {
 [unless_relaxed_by: [r, s]] expire: 'Ready' -> 'Expired' on timer(close)
 ['Ready','Expired'] -> self on tick
 }}
flow f for c.run {concurrency {conflicts: [g], relaxed_by: [r]} steps {a: c.tick() return ok()}}
flow g for c.other {concurrency {conflicts: [f], relaxed_by: [s]} steps {b: c.tick() return ok()}}
"#;

const ONE: &str = r#"namespace A
use std::props::no_active_obligations
relaxations { nc: "Handler does not crash." }
[scope: async] obligation Pending
component worker {
  [per: global, states: ['Idle', 'Ready', 'Active', 'Done'], initial: 'Idle', instances: 1]
  machine Slot {
    counter attempts: Int(0..1) = 0
    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }
    complete: 'Active' -> 'Done' on ack
  }
  port ack() {returns {ok: void discharges_if_active [Pending]}}
  port deliver() { returns { ok: void creates [Pending] } }
  port handle()
}
[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,
 recurring: false, max_events: 1, max_duplicates: 0]
source inbox
[check: on_quiescence] invariant no_pending { no_active_obligations([Pending]) }
[enforces: [no_pending]]
flow process for worker.handle {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps {
    finish: worker.ack() return ok()
  }
}
"#;

const ONE_LEAK: &str = r#"namespace A
use std::props::no_active_obligations
relaxations { nc: "Handler does not crash." }
[scope: async] obligation Pending
component worker {
  [per: global, states: ['Idle', 'Ready', 'Active', 'Done'], initial: 'Idle', instances: 1]
  machine Slot {
    counter attempts: Int(0..1) = 0
    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }
    complete: 'Active' -> 'Done' on ack
  }
  port ack() {returns {ok: void}}
  port deliver() { returns { ok: void creates [Pending] } }
  port handle()
}
[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,
 recurring: false, max_events: 1, max_duplicates: 0]
source inbox
[check: on_quiescence] invariant no_pending { no_active_obligations([Pending]) }
[enforces: [no_pending]]
flow process for worker.handle {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps {
    finish: worker.ack() return ok()
  }
}
"#;

const PARITY_EMPTY_DOMAIN: &str = r"faro 0.3
namespace A
component c {port run(){requires:false returns {ok:Int(0..1)} ensures:result == 2}}
";

const PARITY_EMPTY_TUPLE: &str = r"faro 0.3
namespace A
component c {port run(){returns {ok:Int(0..1)} ensures:result == 2}}
";

const PARITY_LEAST: &str = r"faro 0.3

namespace App::Z3Probe

pub component math {
  [pure]
  pub port parity(x: Int(0..10)) {
    returns {
      ok: { a: Int(0..10), b: Int(0..10) },
    }
    ensures: result.a + result.b == input.x && result.a - result.b == 1
  }
}
";

const PARITY_UNIQUE: &str = r"faro 0.3

namespace App::Z3Probe

pub component math {
  [pure]
  pub port parity(x: Int(3..3)) {
    returns {
      ok: { a: Int(0..10), b: Int(0..10) },
    }
    ensures: result.a + result.b == input.x && result.a - result.b == 1
  }
}
";

const PATHS_LATE_RETURN: &str = r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(){returns {ok:Int(1..10)}} port first(){returns {ok:Bool}} port tick()}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:let b=c.first() if b {return ok(1)} else {goto t} t:c.tick() return ok(0)}}
"#;

const SOURCES_OVERFLOW: &str = r#"namespace A
relaxations { nc: "Handler does not crash." }
[scope: async] obligation Pending
component worker {
  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]
  machine Slot {
    counter attempts: Int(0..1) = 1
    take: 'Ready' -> 'Active' on deliver { attempts += 1 }
  }
  port deliver() { returns { ok: void creates [Pending] } }
  port handle() { returns { ok: void, env_err: ['Busy'] } }
  port observe() { returns { ok: void, env_err: ['Busy'] } }
}
[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,
 recurring: true, max_events: 1, max_duplicates: 0]
source inbox
flow process for worker.handle {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps {
    inspect: worker.observe() catch { 'Busy' => rethrow }
      return ok()
  }
}
"#;

const WAITS_IMPLICIT: &str = r#"namespace A
relaxations { nc:"No crash." r:"Isolation premise." }
[isolation:serializable(relaxed_by:r)] datastore db:relational {
 [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}
 [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}
}
component c {
 port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()
 [stored_in:db.x.status,states:['Open','Done']] machine X {
 counter n:Int(0..4) = 0
 ['Open','Done'] -> self on read_x
 ['Open','Done'] -> 'Done' on write_x
 ['Open','Done'] -> 'Open' on undo_x
 ['Open','Done'] -> self on bump {n += 1}
 }
 [stored_in:db.y.status,states:['Open','Done']] machine Y {
 ['Open','Done'] -> self on read_y
 ['Open','Done'] -> 'Done' on write_y
 }
 [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()
 [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()
 [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()
}
flow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:c.write_x()} catch {'SerializationConflict'=>rethrow} return ok()}}
flow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:c.write_x() b:c.read_x()} return ok()}}
"#;

const WAITS_MUTUAL_OPPOSITE: &str = r#"namespace A
relaxations { nc:"No crash." r:"Isolation premise." }
[isolation:read_committed] datastore db:relational {
 [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}
 [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}
}
component c {
 port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()
 [stored_in:db.x.status,states:['Open','Done']] machine X {
 counter n:Int(0..4) = 0
 ['Open','Done'] -> self on read_x
 ['Open','Done'] -> 'Done' on write_x
 ['Open','Done'] -> 'Open' on undo_x
 ['Open','Done'] -> self on bump {n += 1}
 }
 [stored_in:db.y.status,states:['Open','Done']] machine Y {
 ['Open','Done'] -> self on read_y
 ['Open','Done'] -> 'Done' on write_y
 }
 [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()
 [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()
 [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()
}
flow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:c.write_x() b:c.write_y()}  return ok()}}
flow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:c.write_y() b:c.write_x()} return ok()}}
"#;

const WAITS_SELF: &str = r#"namespace A
relaxations { nc:"The actor finishes without crash." }
[reentrant:false] lock gate
component c {port run() port tick() [atomic:lock(gate)] port inner()}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){a:c.tick() b:c.inner() c1:c.tick()} return ok()}}
"#;

/// Frozen no-path inputs; the managed transport and payment inputs are shared.
pub(super) fn sources(asset: &str) -> Option<(&'static str, cases::Sources)> {
    Some(match asset {
        "pop.leak" => (
            "6768083ed649e94c570ad4500d918e83d4cbae7dccb200bfdb0b123706ce7ec5",
            &[("a.faro", POP_LEAK)],
        ),
        "bounds.no_claims" => (
            "45f88b7abc4451a4ff2326fc469334a10b3e92449821040d5020ce2ddfccf353",
            &[("a.faro", BOUNDS_NO_CLAIMS)],
        ),
        "bounds.states_2" | "bounds.states_3" => (
            "327666b2d47d5abeb049ccf775af0525735710c362053b47d55714d105d18dae",
            &[("a.faro", BOUNDS_STATES_2)],
        ),
        "bounds.vacuity" => (
            "84eca9dd13bb907d28236a08ce90bbf6c51ef060f71de4f0ccdea79de59571a4",
            &[("a.faro", BOUNDS_VACUITY)],
        ),
        "coverage.escalation_direct" => (
            "f534fb8f3f2ba2cf5187a0a17fa4bf703c555b44e8aa33770e7c5e05b56d2fd1",
            &[("a.faro", COVERAGE_ESCALATION_DIRECT)],
        ),
        "directions.one_way" => (
            "8896017a2a9bf6d16e525a7c991bbda0e5a16b0dcd56c6ccda451aea73381fd7",
            &[("a.faro", DIRECTIONS_ONE_WAY)],
        ),
        "held.loose" => (
            "e967f92adc460e274d2ee77cb3b085cdc2b2c50c71c31eb10dad4e0267cf4db0",
            &[("a.faro", cases::HELD_LOOSE)],
        ),
        "held.loose.skip" => (
            "8b4bb2ba2cad4207697442376235625213bbee1133ccfdaaff4af5204a5ee5da",
            &[("a.faro", cases::HELD_LOOSE_SKIP)],
        ),
        "held.skip" => (
            "fb749376c4d6d1ccab53546711f3586d81e90d6314d378d97b35a6bb5bca09aa",
            &[("a.faro", cases::HELD_SKIP)],
        ),
        "loop" => (
            "95cd8abf10d451d1f538f37d60dafcb0baa0ca5c58de0be0adc3650c815b8c47",
            &[("a.faro", LOOP)],
        ),
        "obligations.timer_common" => (
            "a942912e3e749429820ead60eecc46356af31f0761cffc87bd38514ca3acb6fc",
            &[("a.faro", OBLIGATIONS_TIMER_COMMON)],
        ),
        "obligations.timer_disjoint" => (
            "7f64f612be82be75547ff634303b172f3e5856d8fc56c66e4d52c2bb5b20c70d",
            &[("a.faro", OBLIGATIONS_TIMER_DISJOINT)],
        ),
        "one" => (
            "1d55e8b069f782c01ff046a3a6b4ba6fb669fff665bf9e073e6f7dcb3fe7b9b7",
            &[("a.faro", ONE)],
        ),
        "one.leak" => (
            "3d886e72268c4ee2775973d30d243d692a5531aeed6c09ce6a975afb1630216c",
            &[("a.faro", ONE_LEAK)],
        ),
        "parity.empty_domain" => (
            "5b48dc2b780ce5888f84ed889b0d770eca8baca6d472c24ce51b7239274df028",
            &[("a.faro", PARITY_EMPTY_DOMAIN)],
        ),
        "parity.empty_tuple" => (
            "5e542d9d1edc2c3361eded33f2c5822bc678342790bef0a5206b8ff3f0346e74",
            &[("a.faro", PARITY_EMPTY_TUPLE)],
        ),
        "parity.least" => (
            "223a9cc9e6bbb08aee1c70ed0a1a999d56dd97e0c4bc2c2be8cc18125a68a846",
            &[("app/z3probe.faro", PARITY_LEAST)],
        ),
        "parity.unique" => (
            "1ee7c2dc266e833ddc7a9595fdca0b66a3bfff94cfb964d46463ba14b6cfc4e7",
            &[("app/z3probe.faro", PARITY_UNIQUE)],
        ),
        "paths.late_return" => (
            "982d5b153ad219a102fbaa20a4776a84835f326e7da0e80d90c20febb71890c6",
            &[("a.faro", PATHS_LATE_RETURN)],
        ),
        "sources.overflow" => (
            "0676d7c142b34790ea5ae7a31d7266de731a1856dee970bd716b1c5b16e129c9",
            &[("a.faro", SOURCES_OVERFLOW)],
        ),
        "waits.implicit" => (
            "49630723b9a129af651c106c8046b2c395471e4996a692d6986727a50be9a146",
            &[("a.faro", WAITS_IMPLICIT)],
        ),
        "waits.mutual_opposite" => (
            "b5e4b675971b426428991c83b234e3a16cd6ac5c9ff9c57da2406ac90a20a92f",
            &[("a.faro", WAITS_MUTUAL_OPPOSITE)],
        ),
        "waits.self" => (
            "8836e289edd54e52ee82b33e8032bab12a0ca5a06ac85e3071a67ea7dc8629b5",
            &[("a.faro", WAITS_SELF)],
        ),
        _ => return matrix_sources(asset),
    })
}

fn matrix_sources(asset: &str) -> Option<(&'static str, cases::Sources)> {
    Some(match asset {
        "bounds.good" => (
            "ac8840160bf923d43dbc1dd173fbc97df2838ace8d085d27a747c1f833123ff3",
            &[("a.faro", MATRIX_BOUNDS_GOOD_A)],
        ),
        "bounds.high" => (
            "67ae8ae16a2cc5df06ea3447e84801ccf4edd68656af840a4635314a48b78f58",
            &[("a.faro", MATRIX_BOUNDS_HIGH_A)],
        ),
        "bounds.totality_excluded" => (
            "8fe65e0314e062d0293e7a1686984f50b86e036d3c250537444d2f6dd6b8fbc5",
            &[("a.faro", MATRIX_BOUNDS_TOTALITY_EXCLUDED_A)],
        ),
        "bounds.unrepresentable" => (
            "7b0768b4fbdbe7a0761ddd6a259328d7f3f1faaeba68e80f5464d8abd4337802",
            &[("a.faro", MATRIX_BOUNDS_UNREPRESENTABLE_A)],
        ),
        "bounds.delivery_4093" => (
            "cb274c93e16c2a359ce0fcdcc217c43b67b147d8780481fff2c476f07e5ab185",
            &[("a.faro", MATRIX_BOUNDS_DELIVERY_4093_A)],
        ),
        "bounds.delivery_4094" => (
            "917a736da88bdc1c68b8abf04a68e73b7bd9a97ad1035dbdf687c1e190a113ad",
            &[("a.faro", MATRIX_BOUNDS_DELIVERY_4094_A)],
        ),
        "sources.extra_machine" => (
            "781815ef6b00ff8334a2ac932255a12dc0025d401a96dcf0e7971b6110a65284",
            &[("a.faro", MATRIX_SOURCES_EXTRA_MACHINE_A)],
        ),
        "sources.uncovered" => (
            "3cdf155a7800b61c4e11adf39f20d7b69c810f7a71b10781f93263d7e498021c",
            &[("a.faro", MATRIX_SOURCES_UNCOVERED_A)],
        ),
        "sources.pending_ack" => (
            "cbb589d0e9957b042f87f77601c75be4d137ae10eb3117663a630f0493fcd975",
            &[("a.faro", MATRIX_SOURCES_PENDING_ACK_A)],
        ),
        "directions.source_peer" => (
            "41e2ee0df6bc63db8cc02cae4596096840e3137cb201afb0d5fe52b787482e78",
            &[
                ("app/orders.faro", MATRIX_DIRECTIONS_SOURCE_PEER_APP_ORDERS),
                (
                    "app/platform/policies.faro",
                    MATRIX_DIRECTIONS_SOURCE_PEER_APP_PLATFORM_POLICIES,
                ),
            ],
        ),
        "directions.width_3" => (
            "52fbc999d3a8ccfebb55413c7a33b7119466a90ae0655e6c6c7689d5476e2236",
            &[("a.faro", MATRIX_DIRECTIONS_WIDTH_3_A)],
        ),
        "directions.reverse" => (
            "a6ede5dc068fb16b89515644d5af3e5d441721c1298b3584cf9547e4c7909f50",
            &[("a.faro", MATRIX_DIRECTIONS_REVERSE_A)],
        ),
        "directions.per" => (
            "5d8e808650d4b9ab3acf63874c87e85df9b0a9d898ca87441de98dda0bcc711b",
            &[("a.faro", MATRIX_DIRECTIONS_PER_A)],
        ),
        _ => return policy_sources(asset),
    })
}

fn policy_sources(asset: &str) -> Option<(&'static str, cases::Sources)> {
    Some(match asset {
        "timer.both" => (
            "fa9b5602b53d822d4064360717718804f9ea1102d6c43897eac7b500517818fd",
            &[("a.faro", MATRIX_TIMER_BOTH_A)],
        ),
        "timer.veto" => (
            "26a4dc3f86ee6236c21d27aada74b9072fb995cc91680f6b271356c524d07a62",
            &[("a.faro", MATRIX_TIMER_VETO_A)],
        ),
        "transport.dispatched" => (
            "b184ccd2978ea7fdb43512959d7e9919bc8fcb497ff425247b082f55ad79be2f",
            &[
                ("app/orders.faro", MATRIX_TRANSPORT_DISPATCHED_APP_ORDERS),
                (
                    "app/platform/policies.faro",
                    MATRIX_DIRECTIONS_SOURCE_PEER_APP_PLATFORM_POLICIES,
                ),
            ],
        ),
        "waits.acquires_reverse" => (
            "b333d18da90009cfd855a4e77835bd0a3897fe6a128a13b157bd6e0be79ecab8",
            &[("a.faro", MATRIX_WAITS_ACQUIRES_REVERSE_A)],
        ),
        "waits.cycle" => (
            "ae9746b7e32f2932b06727103658d1c346ffc6652757ebc7636c96e09b21b018",
            &[("a.faro", MATRIX_WAITS_CYCLE_A)],
        ),
        "paths.bad" => (
            "cfc5bbea045cbe32b1bfbf95a7e5c4ed906b2ebc6a5fe159d647c7febd34a8bb",
            &[("a.faro", MATRIX_PATHS_BAD_A)],
        ),
        "paths.safe" => (
            "bb24a3b29ac5cabd23b1eeda093432b7418e3f7d232949233a2fbc25551f78ae",
            &[("a.faro", MATRIX_PATHS_SAFE_A)],
        ),
        "bounds.live_slots_exact"
        | "bounds.live_slots_over"
        | "bounds.formula_nodes_exact"
        | "bounds.formula_nodes_over"
        | "bounds.queries_exact"
        | "bounds.queries_over"
        | "bounds.operation_exact"
        | "bounds.operation_over"
        | "bounds.entry_exact"
        | "bounds.entry_over" => (
            "fd3c65d5039d76989e78492e9be01f677c32ed8ab839c0edfa218abdbfbfdc45",
            &[("a.faro", MATRIX_BOUNDS_LIVE_SLOTS_EXACT_A)],
        ),
        _ => return None,
    })
}
const MATRIX_BOUNDS_GOOD_A: &str = "namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done']] machine M {counter n:Int(0..127) = 126 'Open' -> 'Open' on tick {n += 1}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n";
const MATRIX_BOUNDS_HIGH_A: &str = "namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done']] machine M {counter n:Int(0..127) = 127 'Open' -> 'Open' on tick {n += 1}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n";
const MATRIX_BOUNDS_TOTALITY_EXCLUDED_A: &str = "namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [writes:[db.t]] port tick(){returns {ok:void when false,logic_err:['No' when false],env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() catch {'No'=>return ok() 'Busy'=>return ok()} return ok()}}\n";
const MATRIX_BOUNDS_UNREPRESENTABLE_A: &str = "namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done']] machine M {counter n:Int(0..128) = 127 'Open' -> 'Open' on tick {n += 1}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n";
const MATRIX_BOUNDS_DELIVERY_4093_A: &str = "namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: Int(0..4093) creates [Pending] } }\n  port handle(msg: Int(0..4093)) { requires: input.msg == 0 returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: false, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n";
const MATRIX_BOUNDS_DELIVERY_4094_A: &str = "namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: Int(0..4094) creates [Pending] } }\n  port handle(msg: Int(0..4094)) { requires: input.msg == 0 returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: false, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n";
const MATRIX_SOURCES_EXTRA_MACHINE_A: &str = "namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  [states: ['Idle','Active']] machine Other { 'Idle' -> 'Active' on deliver }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n";
const MATRIX_SOURCES_UNCOVERED_A: &str = "namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 2]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n";
const MATRIX_SOURCES_PENDING_ACK_A: &str = "namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active', 'Done'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n    complete: 'Active' -> 'Done' on ack\n  }\n  port ack() {returns {ok: void discharges_if_active [Pending]}}\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n    finish: worker.ack() return ok()\n  }\n}\n";
const MATRIX_DIRECTIONS_SOURCE_PEER_APP_ORDERS: &str = "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2, conflicts:[side],\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n\ncomponent tester {port main() port ping()}\nflow side for tester.main {concurrency {conflicts:[process_order]} steps {s:tester.ping() return ok()}}\n";
const MATRIX_DIRECTIONS_SOURCE_PEER_APP_PLATFORM_POLICIES: &str = "namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n";
const MATRIX_DIRECTIONS_WIDTH_3_A: &str = "namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick()}\nflow f for c.enter {concurrency {max_actors:3,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n";
const MATRIX_DIRECTIONS_REVERSE_A: &str = "namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick()}\nflow f for c.enter {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n";
const MATRIX_DIRECTIONS_PER_A: &str = "namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter(id:Uuid) port other() port tick()}\nflow f for c.enter {concurrency {per:input.id,conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n";
const MATRIX_TIMER_BOTH_A: &str = "namespace A\nrelaxations {r: \"First.\" s: \"Second.\"}\ncomponent c {port run() port other() port tick()\n [states: ['Ready','Expired']] machine M {\n [unless_relaxed_by: [r, s]] expire: 'Ready' -> 'Expired' on timer(close)\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts: [g], relaxed_by: [r, s], crash_model: none(relaxed_by: [r, s])} steps {a: c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts: [f], relaxed_by: [r, s], crash_model: none(relaxed_by: [r, s])} steps {b: c.tick() return ok()}}\n";
const MATRIX_TIMER_VETO_A: &str = "namespace A\nrelaxations {r: \"First.\" s: \"Second.\"}\ncomponent c {port run() port other() port tick()\n [states: ['Ready','Expired']] machine M {\n [unless_relaxed_by: [r, s]] expire: 'Ready' -> 'Expired' on timer(close)\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts: [g], relaxed_by: [r, s], crash_model: none(relaxed_by: [r, s])} steps {a: c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts: [f], without_relaxations: [s], relaxed_by: [r, s], crash_model: none(relaxed_by: [r, s])} steps {b: c.tick() return ok()}}\n";
const MATRIX_TRANSPORT_DISPATCHED_APP_ORDERS: &str = "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n";
const MATRIX_WAITS_ACQUIRES_REVERSE_A: &str = "namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[reentrant:true] lock gate\ncomponent c {port run() [atomic:lock(gate),acquires:[gate]] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n";
const MATRIX_WAITS_CYCLE_A: &str = "namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[rank:1] lock low [rank:2] lock high\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(low){lock(high){x:c.tick()}} lock(high){lock(low){y:c.tick()}} return ok()}}\n";
const MATRIX_PATHS_BAD_A: &str = "faro 0.3\nnamespace A\nrelaxations { nc:\"One actor turn completes without a crash.\" }\ncomponent c {port run(x:Int(0..10)) port tick() port take(y:Int(1..10))}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.x >= 0 {goto s} else {return ok()} s:c.take(input.x) return ok()}}\n";
const MATRIX_PATHS_SAFE_A: &str = "faro 0.3\nnamespace A\nrelaxations { nc:\"One actor turn completes without a crash.\" }\ncomponent c {port run(x:Int(0..10)) port tick() port take(y:Int(1..10))}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.x >= 1 {goto s} else {return ok()} s:c.take(input.x) return ok()}}\n";
const MATRIX_BOUNDS_LIVE_SLOTS_EXACT_A: &str = "namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick()}\nflow f for c.enter {concurrency {conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n";

fn formula_nodes(n: usize) -> Result<usize, Reason> {
    use crate::{candidate::operational::properties, check::e3::model::SigmaPred};
    use faro_syntax::syntax::ast::{Expr, Literal, UnaryOp};
    let mut root = Expr::Literal(Literal::Bool(true));
    for _ in 1..n {
        root = Expr::Unary {
            op: UnaryOp::Not,
            expr: Box::new(root),
        };
    }
    let built = properties::size(&root, std::iter::empty())
        .and_then(|_| properties::expression(&root, |_| Ok(SigmaPred::True)));
    // Release the deep unary chain iteratively even on the first denied node.
    while let Expr::Unary { expr, .. } = root {
        root = *expr;
    }
    let SigmaPred::Program(code) = built.map_err(|gap| Reason::from(&gap))? else {
        panic!("lowered program")
    };
    Ok(code.len())
}

pub(super) fn cursor(dimension: &str, extra: usize) -> (usize, Option<Reason>) {
    use crate::candidate::operational::{
        limits::{EntryLedger, Width},
        values,
    };
    let mut work = EntryLedger::new(2);
    let mut local = 0;
    let result = match dimension {
        "live_slots" => Width {
            world: 4089,
            key: 1,
            cursor: 1,
            origins: 2,
            staged: 1,
            snapshot: 2 + extra,
        }
        .preflight(),
        "formula_nodes" => formula_nodes(16_384 + extra),
        "queries" => {
            let error = (0..65_536 + extra)
                .try_for_each(|_| {
                    crate::check::e2_smt::paths::charge_query(&mut work.remaining)
                        .map_err(values::backend)
                })
                .err();
            return (65_536 - work.remaining, error);
        }
        "operation" => {
            // Acquire, crash, channels, rollback, then the unpaid apply.
            let error = [1, 1, 4093, 1, extra]
                .into_iter()
                .try_for_each(|count| (0..count).try_for_each(|_| work.charge(&mut local)))
                .err();
            assert_eq!(local, work.total());
            return (work.total(), error);
        }
        "entry" => {
            work.descriptor().unwrap();
            work.descriptor().unwrap(); // Rejected preflight also pays.
            for _ in 0..2 {
                work.seed(&mut local).unwrap();
            }
            for _ in 0..999_995 {
                if local == 4096 {
                    local = 0;
                }
                work.typed(&mut local).unwrap();
            }
            work.charge(&mut local).unwrap();
            let error = (0..extra).try_for_each(|_| work.charge(&mut local)).err();
            assert_eq!(
                (
                    work.descriptors,
                    work.seed_assignments,
                    work.typed,
                    work.combinations
                ),
                (2, 2, 999_995, 3)
            );
            return (work.total(), error);
        }
        _ => unreachable!(),
    };
    match result {
        Ok(n) => (n, None),
        Err(r) => (0, Some(r)),
    }
}

fn limits(base: &Snapshot) {
    for (dimension, cap) in [
        ("live_slots", 4096),
        ("formula_nodes", 16_384),
        ("queries", 65_536),
        ("operation", 4096),
        ("entry", 1_000_000),
    ] {
        for (extra, label) in ["exact", "over"].into_iter().enumerate() {
            let id = format!("bounds.{dimension}_{label}");
            let input = analyze(source(base, &id));
            assert!(input.result.unwrap().facts.warnings.is_empty());
            let n = i128::try_from(cap).unwrap();
            let denial = (extra == 1).then_some(Reason::ProofBudget(dimension, n + 1, n));
            let paid = if extra == 1 && matches!(dimension, "live_slots" | "formula_nodes") {
                0
            } else {
                cap
            };
            let first = cursor(dimension, extra);
            assert_eq!(first, (paid, denial), "{id}");
            assert_eq!(cursor(dimension, extra), first);
        }
    }
}

fn static_orders(base: &Snapshot) {
    use crate::candidate::Stage;
    type Row = (&'static str, usize, usize, &'static [(usize, usize)]);
    let reverse: &[Row] = &[(
        "E_ATTR_CONFLICT",
        147,
        151,
        &[
            (137, 145),
            (146, 152),
            (159, 163),
            (131, 135),
            (89, 93),
            (119, 125),
            (126, 136),
        ],
    )];
    let cycle: &[Row] = &[
        (
            "E_LOCK_RANK_INVERSION",
            270,
            291,
            &[
                (99, 103),
                (91, 92),
                (81, 84),
                (73, 74),
                (86, 90),
                (91, 92),
                (68, 72),
                (73, 74),
            ],
        ),
        (
            "E_LOCK_ORDER_CYCLE",
            235,
            257,
            &[(270, 291), (81, 84), (99, 103)],
        ),
    ];
    for (id, stage, rows) in [
        ("waits.acquires_reverse", Stage::Destination, reverse),
        ("waits.cycle", Stage::Static, cycle),
    ] {
        let Err(crate::candidate::CheckFailure::Language(errors)) =
            analyze(source(base, id)).result
        else {
            panic!("required rejection")
        };
        assert_eq!(errors.stage, stage);
        assert_eq!(errors.issues.len(), rows.len());
        for (issue, &(code, start, end, related)) in errors.issues.iter().zip(rows) {
            assert_eq!((issue.stage, issue.code), (stage, code));
            let site = |p: &crate::candidate::diagnostics::Location| {
                assert_eq!(p.path.as_ref(), "a.faro");
                (p.span.start, p.span.end)
            };
            assert_eq!(site(&issue.primary), (start, end));
            assert_eq!(issue.related_sites().map(site).collect::<Vec<_>>(), related);
        }
    }
}

fn writers(base: &Snapshot) {
    for (id, code, span) in [
        ("bounds.good", None, (0, 0)),
        ("bounds.high", Some("E_COUNTER_OVERFLOW"), (167, 200)),
        (
            "bounds.totality_excluded",
            Some("E_PORT_NON_TOTAL"),
            (385, 386),
        ),
    ] {
        let input = analyze(source(base, id));
        let p = assessment(&input, ProofOptions::default());
        let raw = &p.raw;
        let review = raw.review.as_ref().unwrap();
        assert_eq!(review.presence.violations, code.is_some());
        assert!(!review.presence.unknowns && raw.warnings.is_empty());
        assert_eq!(raw.outcomes.len(), 2);
        let (owner, outcome) = raw
            .outcomes
            .iter()
            .find(|(c, _)| matches!(c, Claim::Safety(_)))
            .unwrap();
        assert_eq!(owner.operation().name(), "f");
        assert_eq!(outcome.trigger, Trigger::Reached);
        if let Some(expected) = code {
            let [w] = outcome.witnesses.as_slice() else {
                panic!("one writer failure")
            };
            assert_eq!(w.code, expected);
            assert_eq!(
                (w.primary.location.span.start, w.primary.location.span.end),
                span
            );
            assert_eq!(outcome.status, Status::Violated);
        } else {
            assert_eq!(outcome.status, Status::Proved);
        }
    }
    for (id, reason, span) in [
        (
            "bounds.unrepresentable",
            Reason::ProofBudget("counter", 128, 127),
            (139, 166),
        ),
        (
            "directions.width_3",
            Reason::ProofBudget("max_actors", 3, 2),
            (163, 164),
        ),
    ] {
        let input = analyze(source(base, id));
        let p = assessment(&input, ProofOptions::default());
        assert_eq!(p.raw.status, Status::Unknown);
        let flags = &p.raw.review.as_ref().unwrap().presence;
        assert!(flags.unknowns && !flags.violations);
        assert_eq!(p.raw.warnings.len(), 1);
        let w = p.raw.warnings.first().unwrap();
        assert_eq!(w.code, "W_UNKNOWN_VERDICT");
        assert_eq!(w.reason, reason);
        assert!(matches!(&w.claim,Some(Claim::Safety(entry)) if entry.name()=="f"));
        let (path, a, b) = w.site.as_ref().unwrap();
        assert_eq!(path.as_ref(), "a.faro");
        assert_eq!((*a, *b), span);
        assert!(w.related.is_empty());
    }
}

fn feasible(base: &Snapshot) {
    use crate::candidate::operational::values::Value;
    for (id, min) in [("paths.safe", 1), ("paths.bad", 0)] {
        let input = analyze(source(base, id));
        let p = assessment(&input, ProofOptions::default());
        let r = report(&p.raw);
        let review = p.raw.review.as_ref().unwrap();
        let (claim, indices) = review.checks.first_key_value().unwrap();
        assert_eq!(review.checks.len(), 1);
        assert!(
            matches!(claim,Claim::Call(step) if step.name()=="s" && step.parent().unwrap().name()=="f")
        );
        guard(&p.raw, claim);
        let calls = r
            .calls
            .iter()
            .filter(|(site, ..)| site.step.as_ref() == Some(claim.operation()));
        let mut values = std::collections::BTreeSet::new();
        for (_, inputs, args, valid) in calls {
            let Some(Value::Int(x)) = inputs.get("x") else {
                panic!("x")
            };
            assert_eq!(inputs.get("x"), args.get("y"));
            assert_eq!(*valid, *x >= 1);
            values.insert(*x);
        }
        assert_eq!((values.first(), values.last()), (Some(&min), Some(&10)));
        let o = p.raw.outcomes.get(claim).unwrap();
        assert_eq!(
            o.status,
            if min == 0 {
                Status::Violated
            } else {
                Status::Proved
            }
        );
        assert_eq!(o.trigger, Trigger::Reached);
        assert!(!indices.is_empty());
        assert_eq!(
            indices
                .iter()
                .filter(|&&i| r.checks.get(i).unwrap().2 == "bad_argument")
                .count(),
            usize::from(min == 0)
        );
        if min == 0 {
            let [w] = o.witnesses.as_slice() else {
                panic!("call witness")
            };
            assert_eq!(w.code, "E_REQUIRES_VIOLATED");
            assert_eq!(
                (w.primary.location.span.start, w.primary.location.span.end),
                (305, 312)
            );
        }
    }
    let input = analyze(source(base, "paths.late_return"));
    let p = assessment(&input, ProofOptions::default());
    let review = p.raw.review.as_ref().unwrap();
    let r = report(&p.raw);
    assert_eq!(review.exits.len(), 2);
    for (claim, mark) in &review.exits {
        let Claim::Return(entry, offset) = claim else {
            panic!("return")
        };
        assert_eq!(entry.name(), "f");
        assert_eq!(
            (mark.location.span.start, mark.location.span.end),
            (*offset, *offset + 1)
        );
        assert_eq!(r.owners.returns.get(&(entry.clone(), *offset)), Some(claim));
        let success = *offset == 296;
        let expected = Value::Int(i64::from(success));
        assert!(r.conditions.iter().any(|(s, k, _, v, ok)| *k == "exit"
            && s.mark == *mark
            && v.as_ref() == Some(&expected)
            && *ok == Ok(success)));
        assert_eq!(review.checks.contains_key(claim), !success);
    }
}

fn directions(base: &Snapshot) {
    use crate::candidate::{
        evidence::Inputs,
        inspection::{Capability, Grants},
    };
    for id in ["directions.one_way", "directions.reverse", "directions.per"] {
        let input = analyze(source(base, id));
        let forward = assessment(&input, ProofOptions::default());
        let reverse = input
            .assess_with(
                &Scope::Full,
                &ClaimRequest::All,
                ProofOptions::default(),
                Capability::Effects,
                Inputs {
                    operational_grants: Some(Grants::uniform(Scope::Full)),
                    reverse_entries: true,
                    ..Inputs::default()
                },
            )
            .unwrap();
        let r = report(&forward.raw);
        let other = report(&reverse.raw);
        assert_eq!(forward.raw.status, Status::Proved);
        assert_eq!(forward.raw.outcomes, reverse.raw.outcomes);
        assert_eq!(r.directions.entries, other.directions.entries);
        assert_eq!(r.directions.roots, other.directions.roots);
        assert_eq!(r.ledgers, other.ledgers);
        for (entry, d) in &r.directions.entries {
            let mixed = !matches!(
                (id, entry.name()),
                ("directions.one_way", "g") | ("directions.reverse", "f")
            );
            let count = if mixed { 2 } else { 1 };
            assert_eq!(d.selected.len(), count);
            assert_eq!(d.explored.len(), count);
            assert!(d.explored.contains(entry) && d.omitted.is_empty());
            let w = r.ledgers.get(entry).unwrap();
            let expected = if mixed { (3, 3, 5) } else { (2, 2, 3) };
            assert_eq!(
                (w.descriptors, w.root_allocations, w.seed_assignments),
                expected,
                "{id}"
            );
            assert!(w.seed_stops.is_empty() && w.denied.is_empty());
            assert_eq!(w.duplicate_roots, 0);
        }
    }
}

fn guard(raw: &Assessment<'_>, claim: &Claim) {
    use crate::candidate::{calls::flow_nodes, destination::Context, graph::Index, identity::File};
    let input = raw.input;
    let files = File::all(&input.graph.catalog);
    let ctx = Context::new(
        Index::new(&input.graph.source, &files),
        &input.lowered.expansion,
    );
    let entry = claim.operation().parent().unwrap();
    let decl = ctx.declarations.entries.get(&entry).unwrap();
    let nodes = flow_nodes(decl.file, decl.node);
    let tokens = decl.file.tokens(*nodes.first_key_value().unwrap().1);
    let start = tokens.iter().find(|t| t.text == "if").unwrap().span.start;
    assert_eq!((start, tokens.last().unwrap().span.end), (252, 295));
}

fn timers(base: &Snapshot) {
    use crate::candidate::operational::events::Cause;
    for id in [
        "timer.both",
        "timer.veto",
        "obligations.timer_common",
        "obligations.timer_disjoint",
    ] {
        let input = analyze(source(base, id));
        let p = assessment(&input, ProofOptions::default());
        let r = report(&p.raw);
        assert_eq!(p.raw.status, Status::Proved);
        assert_eq!(r.directions.policies.len(), 4);
        for (family, policy) in &r.directions.policies {
            let (entry, peer) = family;
            let [timer] = policy.timers.as_slice() else {
                panic!("one checked timer")
            };
            let expected: &[&str] = match id {
                "timer.both" => &["r", "s"],
                "timer.veto" if entry.name() == "f" && peer.name() == "f" => &["r", "s"],
                "timer.veto" => &["r"],
                "obligations.timer_common" => &["s"],
                _ if entry != peer => &[],
                _ if entry.name() == "f" => &["r"],
                _ => &["s"],
            };
            assert!(timer.resolved);
            assert_eq!(
                timer
                    .inhibitors
                    .iter()
                    .map(crate::candidate::DeclId::name)
                    .collect::<Vec<_>>(),
                expected
            );
            assert_eq!(
                r.events
                    .edges
                    .iter()
                    .any(|e| &e.family == family && matches!(e.cause, Cause::Timer(..))),
                expected.is_empty()
            );
            if id.starts_with("timer.") {
                assert_eq!(
                    policy.actors.iter().all(|actor| !actor.crash),
                    expected.len() == 2
                );
            }
        }
    }
}

fn schema(base: &Snapshot) {
    use crate::check::e3::explore::{BlockedBy, policies::Action};
    let input = analyze(source(base, "waits.implicit"));
    let p = assessment(&input, ProofOptions::default());
    let r = report(&p.raw);
    let mut matched = false;
    for ((family, node), waits) in &r.events.waits {
        if family.0.name() != "f" || family.1.name() != "g" {
            continue;
        }
        let policy = r.directions.policies.get(family).unwrap();
        let state = r.events.states.get(&(family.clone(), *node)).unwrap();
        for wait in waits {
            let BlockedBy::RowLock(index) = wait.resource else {
                continue;
            };
            let owner = state
                .implicit_row_locks
                .get(index)
                .copied()
                .flatten()
                .map(usize::from);
            assert_eq!(owner, Some(wait.owner));
            if (wait.actor, wait.owner) != (0, 1) {
                continue;
            }
            let step = policy
                .actors
                .get(wait.actor)
                .unwrap()
                .steps
                .get(wait.pc)
                .unwrap();
            let origin = step.origins.get(wait.ordinal).unwrap();
            assert_eq!(step.actions.get(wait.ordinal), Some(&Action::Schema(index)));
            assert_eq!(origin.owner.name(), "x");
            assert_eq!(origin.owner.parent().unwrap().name(), "db");
            assert_eq!((origin.site.1, origin.site.2), (1056, 1065));
            let holder = policy.actors.get(wait.owner).unwrap();
            assert!(
                holder
                    .steps
                    .iter()
                    .flat_map(|s| &s.origins)
                    .any(|o| o.owner == origin.owner && (o.site.1, o.site.2) == (1256, 1265))
            );
            matched = true;
        }
    }
    assert!(matched, "schema-wide wait on db.x");
}

fn delivery_limits(base: &Snapshot) {
    for (id, over) in [
        ("bounds.delivery_4093", false),
        ("bounds.delivery_4094", true),
    ] {
        let input = analyze(source(base, id));
        let p = assessment(&input, ProofOptions::default());
        let r = report(&p.raw);
        let work = r.ledgers.values().next().unwrap();
        assert_eq!(
            (work.descriptors, work.seed_assignments, r.events.roots),
            (2, 0, 2)
        );
        assert_eq!(work.typed, 4093);
        assert_eq!(r.events.deliveries.len(), 4094);
        let accepted = r
            .events
            .deliveries
            .iter()
            .filter(|d| d.accepted)
            .map(|d| d.ordinal)
            .collect::<Vec<_>>();
        assert_eq!(accepted, [0]);
        let suffix = work
            .denied
            .iter()
            .filter(|s| s.kind == "delivery")
            .collect::<Vec<_>>();
        assert_eq!(suffix.len(), usize::from(over));
        if let Some(s) = suffix.first() {
            assert_eq!(s.position, [1, 0, 4094]);
            assert_eq!(s.end, 4095);
            assert_eq!(s.reason, Reason::ProofBudget("operation", 4097, 4096));
            assert!(p.raw.warnings.iter().any(|w| w.reason == s.reason));
        }
        assert_eq!(p.raw.status, Status::Violated);
    }
}

fn dispatch(base: &Snapshot) {
    for (id, status) in [
        ("sources.pending_ack", Status::Proved),
        ("sources.extra_machine", Status::Unknown),
        ("sources.uncovered", Status::Violated),
        ("transport.dispatched", Status::Violated),
        ("directions.source_peer", Status::Violated),
    ] {
        let input = analyze(source(base, id));
        let p = assessment(&input, ProofOptions::default());
        let r = report(&p.raw);
        let presence = &p.raw.review.as_ref().unwrap().presence;
        assert_eq!(p.raw.status, status, "{id}");
        assert_eq!(presence.violations, status == Status::Violated);
        assert!(
            p.raw
                .warnings
                .iter()
                .all(|w| w.code == "W_UNKNOWN_VERDICT" && w.site.is_some())
        );
        if id == "sources.extra_machine" {
            assert!(presence.unknowns && !p.raw.warnings.is_empty());
            assert!(r.events.deliveries.is_empty());
            continue;
        }
        assert!(r.events.deliveries.iter().any(|d| d.accepted), "{id}");
        if id == "sources.uncovered" {
            assert!(
                p.raw
                    .warnings
                    .iter()
                    .any(|w| w.reason == Reason::Unsupported("source_uncovered_slots"))
            );
        }
        if matches!(id, "transport.dispatched" | "directions.source_peer") {
            assert!(presence.unknowns);
            let witnesses = &r.bindings.as_ref().unwrap().witnesses;
            for expected in ["E_OBLIGATION_LEAK", "E_INVARIANT_VIOLATED"] {
                assert!(witnesses.values().any(|(_, w)| w.code == expected));
            }
            if id == "directions.source_peer" {
                assert!(p.raw.outcomes.iter().any(
                    |(claim, o)| matches!(claim,Claim::Safety(e) if e.name()=="side")
                        && o.status == Status::Unknown
                        && o.trigger == Trigger::Reached
                ));
                assert!(r.events.deliveries.iter().all(|d| d.family.0 == d.family.1));
            }
        }
    }
}

use crate::candidate::inspection::operations::{
    Proposal as Attempt, Reason as Why, paths::Operation as Record,
};

fn trial_plans(
    loose: bool,
    skip: &Attempt,
    capture: &Attempt,
    tail: &Attempt,
    permission: &Attempt,
) -> (&'static str, &'static str) {
    let (a, b) = if loose {
        (
            "mutation.held.loose.skip.All",
            "mutation.held.loose.two.All",
        )
    } else {
        ("mutation.held.skip.All", "mutation.held.two.All")
    };
    assert_eq!(skip.plan, Some(a));
    assert_eq!(capture.plan, Some(b));
    assert_eq!(capture.label, "designated +2");
    assert_eq!(capture.ordinal, 0);
    for other in [tail, permission] {
        assert_eq!(other.reason, Why::Unmapped);
        assert!(other.plan.is_none() && other.trial.is_none());
    }
    (a, b)
}

fn trial_work(raw: &Assessment<'_>, skip: &Attempt, capture: &Attempt) {
    assert_eq!(skip.reason, Why::Precondition);
    for p in [skip, capture] {
        let t = p.trial.as_ref().unwrap();
        assert_eq!(t.judge().unwrap(), (p.disposition.clone(), p.reason));
        assert!(t.plan.eligible());
        assert_eq!(t.original, t.control_replay);
        assert_eq!(t.candidate, t.candidate_replay);
        assert_eq!(t.original.outcomes, raw.outcomes);
        assert_eq!(t.original.ledgers, report(raw).ledgers);
        for w in [
            &t.original,
            &t.control_replay,
            &t.candidate,
            &t.candidate_replay,
        ] {
            assert_eq!(w.builds, 2);
            assert!(w.variant.subsidiary());
            assert_eq!(w.variant.requested, raw.requested);
            assert_eq!(w.variant.effective, raw.effective);
            assert_eq!(w.ledgers.len(), 1);
            assert!(
                w.ledgers
                    .values()
                    .all(|l| l.denied.is_empty() && l.recharged == 0)
            );
        }
    }
}

fn check_trials(
    id: &str,
    raw: &Assessment<'_>,
    native: &[Attempt],
    extra: &[Attempt],
    suite: &Vacuity,
) {
    assert!(native.iter().chain(extra).all(Attempt::admitted));
    let loose = id == "held.loose.auto.True";
    let cap = id == "cap.auto.True";
    if !(cap || loose || id == "held.auto.True") {
        assert!(extra.is_empty());
        assert_eq!(*suite, Vacuity::Unavailable);
        assert!(
            native
                .iter()
                .all(|n| n.reason == Why::Unmapped && n.plan.is_none() && n.trial.is_none())
        );
        return;
    }
    let [skip, tail, permission] = native else {
        panic!("actual native proposals")
    };
    let [capture] = extra else {
        panic!("one non-native rule")
    };
    let (a, b) = trial_plans(loose, skip, capture, tail, permission);
    if cap {
        assert_eq!(*suite, Vacuity::Unavailable);
        for p in [skip, capture] {
            assert_eq!(p.reason, Why::ParentBudget("max_states", 2, 1));
            assert!(p.trial.is_none());
            assert_eq!(p.disposition, Vacuity::Unavailable);
        }
        return;
    }
    trial_work(raw, skip, capture);
    let bad = skip.trial.as_ref().unwrap();
    assert!(bad.after.is_none());
    assert_eq!(bad.candidate.ledgers.values().next().unwrap().states, 1);
    let witnesses = bad
        .candidate
        .outcomes
        .values()
        .flat_map(|o| &o.witnesses)
        .collect::<Vec<_>>();
    let [w] = witnesses.as_slice() else {
        panic!("only a failed precondition")
    };
    assert_eq!(w.code, "E_REQUIRES_VIOLATED");
    assert_eq!(
        (w.primary.location.span.start, w.primary.location.span.end),
        (128, 150)
    );
    let valid = capture.trial.as_ref().unwrap();
    let after = valid.after.as_ref().unwrap();
    assert_eq!(valid.before.record.steps.len(), 2);
    assert_eq!(after.record.steps.len(), 2);
    assert_eq!(after.point.state.machine_counters[0][0], [2]);
    assert_eq!(valid.before.point.state.machine_counters[0][0], [1]);
    let calls = classify(true, extra);
    if loose {
        assert_eq!(capture.reason, Why::Completed);
        assert_eq!(calls, Vacuity::Survived);
        assert!(calls.advisory());
        assert_eq!(
            crate::candidate::inspection::operations::warning(&calls),
            Some(("W_VACUOUS_INVARIANT", "all applicable mutants survived"))
        );
        assert_eq!(*suite, Vacuity::Unavailable);
    } else {
        assert_eq!(capture.reason, Why::NamedFailure);
        assert_eq!(calls, Vacuity::Killed(b.into()));
        assert_eq!(suite, &calls);
        assert_eq!(classify(true, &[tail.clone(), capture.clone()]), calls);
        assert!(
            after
                .point
                .facts
                .iter()
                .filter_map(crate::check::e3::explore::operational::replay::hits::Fact::failure)
                .eq(["E_INVARIANT_VIOLATED"])
        );
    }
    // A forged filtered claim cannot borrow even a real failing capture's status.
    let mut forged = skip.clone();
    forged.disposition = Vacuity::Killed(a.into());
    forged.reason = Why::NamedFailure;
    assert!(!forged.admitted());
    assert_eq!(classify(true, &[forged]), Vacuity::Unavailable);
    let mut splice = bad.clone();
    splice.after = valid.after.clone();
    assert!(splice.judge().is_err());
    let mut uncharged = valid.clone();
    uncharged.candidate_replay.ledgers.clear();
    assert!(uncharged.judge().is_err());
}
fn mutation_budget(
    p: &crate::candidate::Assessment<'_>,
    view: &crate::candidate::inspection::Inspection,
) {
    let scoped = |scope: &Scope, b| p.inspect(scope, &Selection::All, b).unwrap();
    let selected = |out: &crate::candidate::inspection::Inspection| {
        out.details
            .operations
            .iter()
            .filter(|o| matches!(o, Record::Mutation { .. }))
            .count()
    };
    let n = selected(view);
    assert!(crate::query::estimate_tokens(&format!("{view:?}")) <= view.cost);
    assert_eq!(selected(&scoped(&Scope::Public, usize::MAX)), 0);
    if n == 0 {
        return;
    }
    assert_eq!(scoped(&Scope::Full, view.cost), *view);
    let short = scoped(&Scope::Full, view.cost - 1);
    assert!(short.truncated && selected(&short) < n);
    assert_eq!(short.verdict, view.verdict);
    assert!(crate::query::estimate_tokens(&format!("{short:?}")) <= short.cost);
    assert!(view.details.replay.is_empty());
}

type OwnerRow = (&'static str, Status, Trigger);
const OWNER_CASES: &[(&str, &[OwnerRow])] = &[
    (
        "actors.fair",
        &[
            ("Safety(f)", Status::Proved, Trigger::Reached),
            ("Escalation(f)", Status::Proved, Trigger::Reached),
        ],
    ),
    (
        "directions.unreachable",
        &[
            ("Safety(f)", Status::Proved, Trigger::Reached),
            ("Safety(g)", Status::Proved, Trigger::Reached),
            ("Escalation(f)", Status::Proved, Trigger::Reached),
            ("Escalation(g)", Status::Proved, Trigger::Reached),
            ("Call(f.a)", Status::Violated, Trigger::Reached),
        ],
    ),
    (
        "effects.rw_rollback_disabled",
        &[
            ("Safety(f)", Status::Violated, Trigger::Reached),
            ("Escalation(f)", Status::Proved, Trigger::Reached),
        ],
    ),
    (
        "isolation.serializable_read_twice",
        &[
            ("Safety(f)", Status::Proved, Trigger::Reached),
            ("Safety(g)", Status::Proved, Trigger::Reached),
            ("Escalation(f)", Status::Proved, Trigger::Reached),
            ("Escalation(g)", Status::Proved, Trigger::Reached),
        ],
    ),
    (
        "sources.after_done",
        &[
            ("Safety(process)", Status::Violated, Trigger::Reached),
            ("Escalation(process)", Status::Proved, Trigger::Reached),
        ],
    ),
    (
        "sources.closed",
        &[
            ("Safety(process)", Status::Violated, Trigger::Reached),
            ("Escalation(process)", Status::Proved, Trigger::Reached),
        ],
    ),
    (
        "transport.dispatched_shared",
        &[
            (
                "Requirement(OrderCreated,Delivery)",
                Status::Unknown,
                Trigger::Undetermined,
            ),
            (
                "Requirement(OrderCreated,Fifo)",
                Status::Unknown,
                Trigger::Undetermined,
            ),
            (
                "Invariant(process_order,OrderCreated.NoSilentDrop)",
                Status::Violated,
                Trigger::Reached,
            ),
            ("Safety(process_order)", Status::Violated, Trigger::Reached),
            (
                "Escalation(process_order)",
                Status::Proved,
                Trigger::Reached,
            ),
        ],
    ),
    (
        "transport.signed",
        &[
            (
                "Requirement(Paid,ReplayWindow)",
                Status::Unknown,
                Trigger::Undetermined,
            ),
            (
                "Invariant(process_order,Paid.NoSilentDrop)",
                Status::Violated,
                Trigger::Reached,
            ),
            ("Safety(process_order)", Status::Violated, Trigger::Reached),
            (
                "Escalation(process_order)",
                Status::Proved,
                Trigger::Reached,
            ),
        ],
    ),
    ("transport.stale_ack", &[]),
    (
        "transport.terminal",
        &[
            (
                "Requirement(OrderCreated,Delivery)",
                Status::Unknown,
                Trigger::Undetermined,
            ),
            (
                "Requirement(OrderCreated,Fifo)",
                Status::Unknown,
                Trigger::Undetermined,
            ),
            ("Safety(process_order)", Status::Unknown, Trigger::Reached),
            (
                "Escalation(process_order)",
                Status::Proved,
                Trigger::Reached,
            ),
        ],
    ),
    ("transport.web_no_signature", &[]),
];

fn owner_label(claim: &Claim) -> String {
    use crate::candidate::claims::Guarantee;
    let id = claim
        .operation()
        .owners
        .iter()
        .map(|o| o.name.as_str())
        .collect::<Vec<_>>()
        .join(".");
    match claim {
        Claim::Call(_) => format!("Call({id})"),
        Claim::Safety(_) => format!("Safety({id})"),
        Claim::Escalation(_) => format!("Escalation({id})"),
        Claim::Invariant(entry, _) => format!("Invariant({},{id})", entry.name()),
        Claim::Requirement(_, g) => {
            let guarantee = match g {
                Guarantee::Delivery => "Delivery",
                Guarantee::Fifo => "Fifo",
                Guarantee::ReplayWindow => "ReplayWindow",
                Guarantee::Idempotence => panic!("unexpected requirement"),
            };
            format!("Requirement({id},{guarantee})")
        }
        Claim::Return(..) | Claim::Realizability(_) => panic!("unexpected owner"),
    }
}

// d's proof_diagnostics collapses equal (code, owner, primary, related) tuples.
// Full preserves each failed call. f never advances, so both self roots
// contribute all their actors. Each mixed family checks f.a at every g prefix
// (initial, after g.a, after g.b), in entry then peer slot order.
const UNREACHABLE_CALLS: [(&str, &str, usize, usize); 9] = [
    ("f", "f", 0, 0),
    ("f", "f", 1, 0),
    ("f", "f", 1, 1),
    ("f", "g", 0, 0),
    ("f", "g", 1, 0),
    ("f", "g", 2, 0),
    ("g", "f", 0, 1),
    ("g", "f", 1, 1),
    ("g", "f", 2, 1),
];

fn unreachable_calls(r: &Report) {
    let witnesses = &r.bindings.as_ref().unwrap().witnesses;
    assert_eq!(witnesses.len(), UNREACHABLE_CALLS.len());
    assert_eq!(r.hit_sites.len(), UNREACHABLE_CALLS.len());
    for (ordinal, ((claim, n), (origin, witness))) in witnesses.iter().enumerate() {
        assert_eq!(owner_label(claim), "Call(f.a)");
        assert_eq!(*n, ordinal);
        let Origin::Site { index, at } = origin else {
            panic!("expected failed call site")
        };
        assert_eq!(*index, ordinal);
        let (site, slot) = &r.hit_sites[*index];
        assert_eq!(*slot, ordinal);
        assert_eq!(site, at.as_ref());
        let (entry, peer) = site.family.as_ref().unwrap();
        assert_eq!(
            (
                entry.name(),
                peer.name(),
                site.node.unwrap(),
                site.actor.unwrap()
            ),
            UNREACHABLE_CALLS[ordinal]
        );
        assert_eq!(witness.code, "E_REQUIRES_VIOLATED");
        assert_eq!(witness.runtime, site.node);
    }
}

fn owner_events(id: &str, r: &Report) {
    use crate::{
        candidate::operational::events::Cause,
        check::e3::{explore::policies::Action, model::operational::Channel},
    };
    let e = &r.events;
    match id {
        "actors.fair" => {
            assert_eq!(e.roots, 1);
            assert!(
                e.edges
                    .iter()
                    .any(|edge| matches!(edge.cause, Cause::Call(Channel::Ok)))
            );
        }
        "directions.unreachable" | "isolation.serializable_read_twice" => {
            assert_eq!(e.roots, 6);
            if id == "directions.unreachable" {
                unreachable_calls(r);
            }
            for (entry, peer) in [("f", "g"), ("g", "f")] {
                let family = r
                    .runs
                    .keys()
                    .find(|family| family.0.name() == entry && family.1.name() == peer)
                    .unwrap();
                if id == "directions.unreachable" {
                    assert!(!e.executed.contains(family));
                }
            }
        }
        "effects.rw_rollback_disabled" => {
            let table = r.directions.policies.values().next().unwrap();
            let plan = &table.effects[&(0, 0)];
            assert_eq!(plan.target, Some(0));
            assert_eq!(
                (plan.reads.len(), plan.writes.len(), plan.stores.len()),
                (1, 1, 1)
            );
            assert_eq!(
                table.actors[0].steps[0]
                    .actions
                    .iter()
                    .filter(|a| matches!(a, Action::Schema(_)))
                    .count(),
                1
            );
            let down = e
                .edges
                .iter()
                .filter_map(|edge| match &edge.cause {
                    Cause::Call(Channel::Environment(tag)) => {
                        assert_eq!(tag, "'Down'");
                        edge.applied
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(down, [false]);
        }
        "sources.after_done" => assert!(e.deliveries.iter().any(|d| d.channel == 2
            && d.accepted
            && r.runs[&d.family].audit.nodes[&d.node].quiescent)),
        "sources.closed" => {
            let w = r.ledgers.values().next().unwrap();
            assert_eq!(
                (w.states, w.total(), e.edges.len(), e.deliveries.len()),
                (5, 21, 4, 2)
            );
            assert_eq!(e.inescapable.len(), 1);
            assert_eq!(e.inescapable.first().unwrap().1, 4);
        }
        "transport.dispatched_shared" | "transport.signed" | "transport.terminal" => {
            assert!(e.deliveries.iter().any(|d| d.accepted));
        }
        _ => panic!("unregistered owner"),
    }
}

fn owner_proof(id: &str, rows: &[OwnerRow], raw: &Assessment<'_>) {
    assert!(raw.not_checked.is_empty());
    assert_eq!(raw.inventory.requested.len(), rows.len());
    assert_eq!(raw.outcomes.len(), rows.len());
    for ((claim, o), &(label, status, trigger)) in raw.outcomes.iter().zip(rows) {
        assert_eq!(owner_label(claim), label, "{id}");
        assert_eq!((o.status, o.trigger), (status, trigger), "{id} {label}");
        if status == Status::Violated {
            let code = match claim {
                Claim::Call(_) => "E_REQUIRES_VIOLATED",
                Claim::Invariant(..) => "E_INVARIANT_VIOLATED",
                Claim::Safety(_) if id == "effects.rw_rollback_disabled" => "E_PORT_NON_TOTAL",
                Claim::Safety(_) => "E_OBLIGATION_LEAK",
                _ => panic!("unexpected violation"),
            };
            assert!(o.witnesses.iter().any(|w| w.code == code), "{id} {label}");
        }
        if matches!(claim, Claim::Requirement(..)) {
            assert!(
                o.reasons
                    .contains(&Reason::Unsupported("declared_requirement"))
            );
            assert!(raw.warnings.iter().any(|w| w.claim.as_ref() == Some(claim)
                && w.reason == Reason::Unsupported("declared_requirement")));
        }
    }
    assert!(
        raw.warnings
            .iter()
            .all(|w| w.code == "W_UNKNOWN_VERDICT" && w.site.is_some())
    );
    if matches!(
        id,
        "actors.fair" | "directions.unreachable" | "isolation.serializable_read_twice"
    ) {
        assert!(raw.warnings.is_empty());
    }
    if id == "actors.fair" {
        let actor = raw.input.facts.actors.values().next().unwrap();
        let decision = actor
            .decisions
            .iter()
            .find(|d| d.field == "liveness")
            .unwrap();
        assert_eq!(decision.request.as_ref().unwrap().choice, "fair");
        assert_eq!(decision.used, "fair");
        assert_eq!(
            actor
                .active
                .iter()
                .map(crate::candidate::DeclId::name)
                .collect::<Vec<_>>(),
            ["nc"]
        );
    }
    owner_events(id, report(raw));
}

fn owner_diagnostics(id: &str, view: &crate::candidate::Inspection) {
    use super::views::site_label;
    if id == "directions.unreachable" {
        let hits = view
            .details
            .claims
            .iter()
            .flat_map(|c| &c.witnesses)
            .collect::<Vec<_>>();
        assert_eq!(hits.len(), UNREACHABLE_CALLS.len());
        for hit in hits {
            assert_eq!(hit.code, "E_REQUIRES_VIOLATED");
            assert_eq!(
                site_label(hit.primary.as_ref().unwrap()),
                "a.faro@140..145[2,73-2,78]"
            );
            assert_eq!(
                hit.related.iter().map(site_label).collect::<Vec<_>>(),
                ["a.faro@250..257[3,102-3,109]"]
            );
        }
    }
    let diagnostics = &view.details.diagnostics;
    let (code, sites): (_, &[&str]) = match id {
        "isolation.serializable_read_twice" => (
            "W_INACTIVE_GATE",
            &[
                "a.faro@77..103[2,11-2,37]",
                "a.faro@1263..1265[24,126-24,128]",
                "a.faro@1142..1143[24,5-24,6]",
                "a.faro@41..42[1,29-1,30]",
                "a.faro@1205..1208[24,68-24,71]",
            ],
        ),
        "transport.stale_ack" => (
            "E_ARGUMENT_UNKNOWN",
            &[
                "app/orders.faro@949..952[44,33-44,36]",
                "app/orders.faro@932..948[44,16-44,32]",
                "app/orders.faro@490..502[19,9-19,21]",
            ],
        ),
        "transport.web_no_signature" => ("E_ATTR_REQUIRED", &["a.faro@348..352[20,9-20,13]"]),
        _ => {
            assert!(diagnostics.iter().all(|d| d.code == "W_UNKNOWN_VERDICT"));
            let requirements: &[&str] = match id {
                "transport.dispatched_shared" => &[
                    "app/platform/policies.faro@286..299[8,12-8,25]",
                    "app/platform/policies.faro@164..178[4,38-4,52]",
                ],
                "transport.signed" => &["a.faro@235..242[12,58-12,65]"],
                "transport.terminal" => &[
                    "app/orders.faro@419..432[18,60-18,73]",
                    "app/orders.faro@370..384[18,11-18,25]",
                ],
                _ => &[],
            };
            for &site in requirements {
                assert!(
                    diagnostics
                        .iter()
                        .any(|d| d.primary.as_ref().is_some_and(|s| site_label(s) == site)),
                    "{id} {site}"
                );
            }
            return;
        }
    };
    let [issue] = diagnostics.as_slice() else {
        panic!("one diagnostic for {id}")
    };
    assert_eq!(issue.code, code);
    assert_eq!(
        issue
            .primary
            .iter()
            .chain(&issue.related)
            .map(site_label)
            .collect::<Vec<_>>(),
        sites
    );
}

fn antecedents(base: &Snapshot) {
    use crate::candidate::inspection::{
        COMPILES, EXPLORES, Validation, operations::changes::Depth,
    };
    let work = || (COMPILES.get(), EXPLORES.get());
    for &(id, rows) in OWNER_CASES {
        let start = work();
        let mut observed = false;
        let record = super::run_observed(
            source(base, id),
            &super::Grants::uniform(Scope::Full),
            &super::Preimage::capture(base, id).unwrap(),
            &request(id, ClaimRequest::All),
            |_, proof| {
                assert!(!observed);
                observed = true;
                owner_proof(id, rows, &proof.unwrap().raw);
            },
        )
        .unwrap();
        let view = &record.inspection;
        owner_diagnostics(id, view);
        assert_eq!(observed, !rows.is_empty());
        if rows.is_empty() {
            assert_eq!(work(), start);
            assert_eq!(
                view.status,
                Validation::Invalid(Some(crate::candidate::Stage::Destination))
            );
            assert_eq!(record.outcome.operation, Depth::Invalid);
            assert!(view.verdict.is_none());
            assert!(
                view.details.claims.is_empty()
                    && view.details.operations.is_empty()
                    && view.details.replay.is_empty()
            );
            continue;
        }
        assert_eq!(view.status, Validation::Checked);
        let violated = rows.iter().any(|row| row.1 == Status::Violated);
        let unknown = rows.iter().any(|row| row.1 == Status::Unknown);
        assert_eq!(view.presence.violations, violated);
        if unknown {
            assert!(view.presence.unknowns);
        }
        let expected = if violated {
            Verdict::Violated
        } else if unknown {
            Verdict::Unknown
        } else {
            Verdict::Proved
        };
        assert_eq!(view.verdict, Some(expected), "{id}");
    }
}
