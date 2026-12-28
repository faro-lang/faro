//! Typed projections and lossless raw evidence share the same assessment.
pub(super) use crate::query::json_str as q;
use crate::{
    candidate::{
        self, Analysis, CheckedModel, ClaimRequest, DeclId, Probe, ProofOptions, Scope, Stage,
        claims::{Claim, Guarantee},
        diagnostics::{Issue, Location},
        evidence::{Assessment, Reason, Status, Trigger},
        inspection::Capability,
        m10c_tests::records::emit,
        operational::Edition,
    },
    catalog::{manifest::sha256_hex, snapshot::Snapshot},
    json::{JsonValue, parse_json},
};
use faro_syntax::diag::Span;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    sync::Arc,
};

pub(super) type Fields = BTreeMap<&'static str, String>;
pub(super) fn array(values: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", values.into_iter().collect::<Vec<_>>().join(","))
}
pub(super) fn object(fields: &Fields) -> String {
    format!(
        "{{{}}}",
        fields
            .iter()
            .map(|(k, v)| format!("{}:{v}", q(k)))
            .collect::<Vec<_>>()
            .join(",")
    )
}
pub(super) fn name(id: &DeclId) -> String {
    id.owners
        .iter()
        .map(|o| o.name.as_str())
        .collect::<Vec<_>>()
        .join(".")
}
pub(super) fn claim(c: &Claim) -> String {
    let id = name(c.operation());
    match c {
        Claim::Call(_) => format!("Call({id})"),
        Claim::Safety(_) => format!("Safety({id})"),
        Claim::Escalation(_) => format!("Escalation({id})"),
        Claim::Requirement(_, g) => {
            let guarantee = match g {
                Guarantee::Delivery => "Delivery",
                Guarantee::Fifo => "Fifo",
                Guarantee::Idempotence => "Idempotence",
                Guarantee::ReplayWindow => "ReplayWindow",
            };
            format!("Requirement({id},{guarantee})")
        }
        Claim::Realizability(_) => format!("Realizability({id})"),
        Claim::Invariant(entry, _) => format!("Invariant({},{id})", name(entry)),
        Claim::Return(_, i) => format!("Return({id},{i})"),
    }
}
pub(super) fn status(value: Status) -> String {
    q(match value {
        Status::Proved => "PROVED",
        Status::Unknown => "UNKNOWN",
        Status::Violated => "VIOLATED",
    })
}
fn trigger(value: Trigger) -> String {
    q(match value {
        Trigger::Reached => "reached",
        Trigger::Skipped => "skipped",
        Trigger::Undetermined => "undetermined",
        Trigger::Unreachable => "unreachable",
    })
}
fn position(path: &str, span: Span, range: faro_syntax::diag::Utf16Range) -> String {
    format!(
        "[{},{},{},{},{},{},{}]",
        q(path),
        span.start,
        range.start.line,
        range.start.character,
        span.end,
        range.end.line,
        range.end.character
    )
}
pub(super) fn site(l: &Location) -> String {
    position(&l.path, l.span, l.utf16)
}
type Site = (Arc<str>, usize, usize);
pub(super) fn origin(model: &CheckedModel, (path, start, end): &Site) -> String {
    let span = Span::new(*start, *end);
    position(
        path,
        span,
        model.graph.catalog.0.files[path.as_ref()].utf16(span),
    )
}
fn stage(analysis: &Analysis) -> String {
    let Err(d) = &analysis.result else {
        return "null".into();
    };
    let d = d.language_ref();
    q(match d.stage {
        Stage::Manifest => "Manifest",
        Stage::Header => "Header",
        Stage::Syntax => "Syntax",
        Stage::Binding => "Binding",
        Stage::Preflight => "Preflight",
        Stage::Expansion => "Expansion",
        Stage::Destination => "Destination",
        Stage::Static => "Static",
    })
}
fn diagnostics(issues: &[Issue]) -> String {
    array(issues.iter().map(|issue| {
        array([
            q(issue.code),
            site(&issue.primary),
            array(issue.related.iter().map(site)),
        ])
    }))
}
pub(super) fn reason(reason: &Reason) -> (&'static str, String) {
    match reason {
        Reason::Unsupported(s) => ("unsupported_semantics", q(s)),
        Reason::NoClaims => ("no_claims", "null".into()),
        Reason::MissingEvidence(s) => ("missing_evidence", q(s)),
        Reason::ProofBudget(dim, n, limit) => {
            let count = if matches!(*dim, "instances" | "max_actors") {
                q(&n.to_string())
            } else {
                n.to_string()
            };
            ("proof_budget", array([q(dim), count, limit.to_string()]))
        }
        Reason::Vacuity(_) => unreachable!("advisories have no omission reason"),
    }
}
fn proof_diagnostics(p: &Assessment<'_>, fields: &mut Fields) {
    let mut records = vec![];
    let mut gaps = vec![];
    for w in &p.warnings {
        let owner = w
            .claim
            .as_ref()
            .map_or_else(|| "null".to_owned(), |c| q(&claim(c)));
        let at = w
            .site
            .as_ref()
            .map_or_else(|| "null".into(), |s| origin(p.input, s));
        let related = array(w.related.iter().map(|s| origin(p.input, s)));
        if matches!(w.reason, Reason::Vacuity(_)) {
            records.push(array([q(w.code), owner, at, related]));
        } else {
            let (class, detail) = reason(&w.reason);
            let row = [owner, q(class), detail, at, related];
            records.push(array(std::iter::once(q(w.code)).chain(row.clone())));
            gaps.push((&w.claim, &w.site, row));
        }
    }
    gaps.sort_by_key(|(c, s, _)| (*c, *s));
    let mut seen = BTreeSet::new();
    fields.insert(
        "reason_set",
        array(gaps.iter().filter_map(|(_, _, row)| {
            let key = array(row[..3].iter().cloned());
            seen.insert(key.clone()).then_some(key)
        })),
    );
    fields.insert(
        "omissions",
        array(gaps.into_iter().map(|(_, _, row)| array(row))),
    );
    let mut hits = BTreeSet::new();
    for (c, o) in &p.outcomes {
        for w in &o.witnesses {
            let item = array([
                q(w.code),
                q(&claim(c)),
                site(&w.primary.location),
                array(w.related.iter().map(|m| site(&m.location))),
            ]);
            if hits.insert(item.clone()) {
                records.push(item);
            }
        }
    }
    fields.insert("proof_diagnostics", array(records));
}
fn options(o: ProofOptions) -> String {
    let trace = if o.max_trace_steps == usize::MAX {
        q("usize::MAX")
    } else {
        o.max_trace_steps.to_string()
    };
    format!(
        "[{},{trace},{},{},{},{}]",
        o.max_states,
        o.check_vacuity,
        o.exhaustive_reachability,
        o.max_post_violation_states,
        o.validate_bindings
    )
}
fn proof(p: &Assessment<'_>, backend: &str, fields: &mut Fields, raw: &mut String) {
    fields.insert("requested", options(p.requested));
    fields.insert("effective", options(p.effective));
    fields.insert("selected", array(p.outcomes.keys().map(|c| q(&claim(c)))));
    fields.insert(
        "skipped",
        array(
            p.not_checked
                .iter()
                .map(|c| array([q(&claim(c)), trigger(Trigger::Skipped)])),
        ),
    );
    fields.insert(
        "owners",
        array(
            p.outcomes
                .iter()
                .map(|(c, o)| array([q(&claim(c)), status(o.status), trigger(o.trigger)])),
        ),
    );
    fields.insert("verdict", status(p.status));
    fields.insert("backend", array([q(backend), q("status-only")]));
    let mut transcript = vec![];
    let (edition, limits) = p.operational.as_ref().map_or_else(
        || ("checked-m9i-1", "[]".into()),
        |r| {
            let edition = match r.directions.edition {
                Edition::Effects => "operational-e",
                Edition::Actors => "operational-d",
                Edition::Operational => "operational-c",
            };
            assert_eq!(r.solver.scripts().count(), r.solver.statuses().count());
            for (script, answer) in r.solver.scripts().zip(r.solver.statuses()) {
                transcript.push(array([q(&script), q(answer)]));
            }
            (
                edition,
                array(r.directions.caps.iter().map(usize::to_string)),
            )
        },
    );
    fields.insert("queries", transcript.len().to_string());
    fields.insert("transcript", array(transcript));
    fields.insert("edition", q(edition));
    fields.insert("limits", limits);
    proof_diagnostics(p, fields);
    if let Some(report) = &p.operational {
        super::accounting::project(report, fields);
    }
    // Keep an independently joined, typed witness transcript in the raw frame.
    // Avoid Debug, which can retain quadratic expansions of path-local state.
    writeln!(raw, "{}", object(fields)).unwrap();
}
use std::sync::OnceLock;
fn backend_mode() -> (Option<std::path::PathBuf>, &'static str) {
    let solver = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|p| p.join("z3"))
        .find(|p| p.is_file());
    let mode = if solver.is_some() { "live" } else { "absent" };
    (solver, mode)
}
fn initial(source: &str, cap: Capability, mode: &str) -> Fields {
    let digest = sha256_hex(source.as_bytes());
    let identity = object(&Fields::from([
        ("source_digest", q(&digest)),
        ("mode", q(mode)),
        (
            "capability",
            q(match cap {
                Capability::Effects => "Effects",
                Capability::Actors => "Actors",
                Capability::Operational => "Operational",
                Capability::Reference => "Reference",
            }),
        ),
    ]));
    Fields::from([
        ("identity", identity),
        ("queries", "0".into()),
        ("owners", "[]".into()),
        ("verdict", "null".into()),
    ])
}

pub(super) fn registry() -> &'static JsonValue {
    static TABLES: OnceLock<JsonValue> = OnceLock::new();
    TABLES.get_or_init(|| {
        parse_json(include_str!(
            "../../../../../tools/m10/expected/operations/e.json"
        ))
        .unwrap()
    })
}

pub(super) fn observe(id: &str, source: &str, request: &str, snapshot: Snapshot) {
    let v = registry().get("variants").unwrap().get(id).unwrap();
    let get = |key| v.get(key).unwrap().as_str().unwrap();
    assert_eq!(get("source_digest"), sha256_hex(source.as_bytes()), "{id}");
    assert_eq!(get("revision"), snapshot.revision.digest, "{id}");
    let r = parse_json(request).unwrap();
    assert_eq!(v.get("request"), Some(&r), "{id}");
    if get("validation") == "legacy" {
        super::legacy::observe(id, source, request, &snapshot, backend_mode().1);
        return;
    }
    let revision = snapshot.revision.clone();
    let manifest = &revision.manifest.as_ref().unwrap().text;
    let (solver, mode) = backend_mode();
    let mut raw = format!("solver={solver:?} request={request}\n");
    let a = if id == "effects.warm" {
        refreshed(&snapshot)
    } else {
        candidate::analyze(snapshot)
    };
    let mut fields = initial(source, capability(&r), mode);
    fields.insert("revision", q(&revision.digest));
    let expected_codes = v
        .get("codes")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect::<Vec<_>>();
    match &a.result {
        Err(d) => {
            let d = d.language_ref();
            fields.insert("validation", q("INVALID"));
            fields.insert("diagnostics", diagnostics(&d.issues));
            writeln!(raw, "{}", object(&fields)).unwrap();
            assert_eq!(
                expected_codes,
                d.issues.iter().map(|i| i.code).collect::<Vec<_>>(),
                "{id} {d:?}"
            );
            assert_eq!(get("validation"), "invalid", "{id}");
        }
        Ok(m) => {
            assert_eq!(get("validation"), "valid", "{id}");
            fields.insert("validation", q("VALID"));
            fields.insert("diagnostics", diagnostics(&m.facts.warnings));
            let control = v.get("control").unwrap();
            compare(id, &r, &a, control, &mut fields, &mut raw);
        }
    }
    let actual = object(&fields);
    let joined = object(&Fields::from([
        ("id", q(id)),
        ("mode", q(mode)),
        ("manifest", q(manifest)),
        ("revision", q(&revision.digest)),
        ("actual_digest", q(&sha256_hex(actual.as_bytes()))),
        ("stage", stage(&a)),
        ("evidence", q(&raw)),
    ]));
    emit(id, source, request, &actual, &joined);
}

fn capability(r: &JsonValue) -> Capability {
    match r.get("capability").unwrap().as_str().unwrap() {
        "Effects" => Capability::Effects,
        "Actors" => Capability::Actors,
        "Operational" => Capability::Operational,
        "Reference" => Capability::Reference,
        _ => unreachable!(),
    }
}

use candidate::operational::events::Probe as Corruption;
fn compare(
    id: &str,
    r: &JsonValue,
    a: &candidate::Analysis,
    control: &JsonValue,
    fields: &mut Fields,
    raw: &mut String,
) {
    let get = |key| r.get(key).and_then(JsonValue::as_str);

    let focus = get("focus").unwrap();
    let request = if focus == "All" {
        ClaimRequest::All
    } else {
        let (ns, name) = focus.rsplit_once("::").unwrap();
        ClaimRequest::Claims(vec![Probe::new(ns, name)])
    };
    let scope = if get("scope") == Some("Public") {
        Scope::Public
    } else {
        Scope::Full
    };
    let cap = capability(r);
    let options = if get("options") == Some("default") {
        ProofOptions::default()
    } else {
        ProofOptions {
            max_trace_steps: usize::MAX,
            exhaustive_reachability: true,
            max_states: r.get("max_states").map_or_else(
                || ProofOptions::default().max_states,
                |n| n.as_usize().unwrap(),
            ),
            ..ProofOptions::default()
        }
    };
    let start = candidate::inspection::EXPLORES.get();
    let controls = candidate::evidence::Inputs {
        reverse_entries: get("discovery") == Some("reverse"),
        probe: (get("discovery") == Some("reverse_vectors")).then_some(Corruption::ReverseVectors),
        ..Default::default()
    };
    let result = a.assess_with(&scope, &request, options, cap, controls);
    super::corruptions::check(id, a, options);
    if id == "effects.edition_effects" {
        editions(a, options);
    }
    if let Some(code) = control.get("request_error") {
        let error = result.err().unwrap();
        assert_eq!(error.code, code.as_str().unwrap(), "{id}");
        fields.insert("error", q(error.code));
        fields.insert("searches", "0".into());
        writeln!(raw, "{}", object(fields)).unwrap();
        assert_eq!(candidate::inspection::EXPLORES.get(), start);
        return;
    }
    let result = result.unwrap();
    let assessment = &result.raw;
    if cap == Capability::Effects {
        super::fields::project(
            id,
            assessment.input,
            assessment.operational.as_ref().unwrap(),
            fields,
        );
    }
    proof(assessment, result.solver, fields, raw);
    if cap == Capability::Effects {
        let report = assessment.operational.as_ref().unwrap();
        assert!(report.directions.edition.effects());
        requirements(id, assessment);
        super::bounds::check(id, report);
        super::effects::check(id, control, report);
        if id == "consent.pay" {
            super::consent::probes(assessment.input, report);
            super::consent::suffix(assessment.input, report, 1);
        } else if id == "consent.inline_two_resources" {
            super::consent::suffix(assessment.input, report, 2);
        }
        super::transport::responses(id, report);
        super::retries::handlers::check(id, report);
        super::consent::check(id, report);
        super::obligations::check(id, report);
        super::sources::check(id, report, assessment.input);
    }
}

fn refreshed(snapshot: &Snapshot) -> Analysis {
    use crate::catalog::snapshot::{Change, Source};
    let (path, file) = snapshot.revision.files.first_key_value().unwrap();
    let prefix = "// Δ 🚦\n";
    let old = candidate::analyze(
        snapshot
            .with_changes(&[Change::Put(Source {
                path: format!(".faro/{path}"),
                text: format!("{prefix}{}", file.text),
            })])
            .unwrap(),
    );
    assert!(old.result.is_ok());
    let warm = old.refresh(Ok(snapshot.clone())).unwrap();
    let fresh = candidate::analyze(snapshot.clone());
    let compare = |a: &Analysis| {
        let p = a
            .assess_for(
                &Scope::Full,
                &ClaimRequest::All,
                ProofOptions::default(),
                Capability::Effects,
            )
            .unwrap();
        let mut fields = Fields::new();
        proof(&p.raw, p.solver, &mut fields, &mut String::new());
        fields
    };
    assert_eq!(compare(&warm), compare(&fresh));
    warm
}

fn editions(a: &Analysis, opts: ProofOptions) {
    let order = [
        Capability::Reference,
        Capability::Operational,
        Capability::Actors,
        Capability::Effects,
    ];
    let observe = |cap| {
        let p = a
            .assess_for(&Scope::Full, &ClaimRequest::All, opts, cap)
            .unwrap();
        let (version, _) = p.inputs.versions();
        let mut fields = Fields::new();
        proof(&p.raw, p.solver, &mut fields, &mut String::new());
        let expected = match cap {
            Capability::Reference => "checked-m9i-1",
            Capability::Operational => "operational-c",
            Capability::Actors => "operational-d",
            Capability::Effects => "operational-e",
        };
        assert!(version.ends_with(expected));
        fields
    };
    let forward = order.map(observe);
    for (cap, prior) in order.into_iter().zip(forward).rev() {
        assert_eq!(prior, observe(cap));
    }
}

fn requirements(id: &str, a: &Assessment<'_>) {
    let dispatch = matches!(id, "transport.dispatched" | "transport.dispatched_shared");
    let mut guarantees = BTreeSet::new();
    let mut hits = BTreeSet::new();
    for (claim, outcome) in &a.outcomes {
        if let Claim::Requirement(_, guarantee) = claim {
            guarantees.insert(*guarantee);
            assert_eq!(outcome.status, Status::Unknown, "{id} {claim:?}");
            assert!(
                outcome
                    .reasons
                    .iter()
                    .any(|r| matches!(r, Reason::Unsupported(_))),
                "{id} {claim:?}"
            );
        }
        if dispatch && matches!(claim, Claim::Invariant(..) | Claim::Safety(_)) {
            assert_eq!(outcome.status, Status::Violated, "{id} {claim:?}");
            assert_eq!(outcome.trigger, Trigger::Reached);
            hits.extend(outcome.witnesses.iter().map(|w| w.code));
        }
    }
    if dispatch {
        assert!(guarantees.contains(&Guarantee::Delivery) && guarantees.contains(&Guarantee::Fifo));
        assert!(hits.contains("E_OBLIGATION_LEAK") && hits.contains("E_INVARIANT_VIOLATED"));
    }
}
