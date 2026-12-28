//! Typed projections and lossless raw evidence share the same assessment.
use crate::{
    candidate::{
        self, Analysis, CheckedModel, ClaimRequest, DeclId, Probe, ProofOptions, Scope, Stage,
        claims::{Claim, Guarantee},
        diagnostics::{Issue, Location},
        evidence::{self, Assessment, Reason, Status, Trigger},
        inspection::{Capability, EXPLORES},
        m10c_tests::records::emit,
        operational::{
            Edition,
            values::{Seed, Value},
        },
    },
    catalog::{manifest::sha256_hex, snapshot::Snapshot},
    json::{JsonValue, parse_json},
    query::json_str as q,
};
use faro_syntax::diag::Span;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    sync::Arc,
};

mod identity;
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
                Edition::Effects => unreachable!("e edition in d runner"),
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
    writeln!(raw,"inventory={:?} skipped={:?} status={:?} outcomes={:?} warnings={:?} vacuity={:?} runs={:?} operational={:?}",p.inventory,p.not_checked,p.status,p.outcomes,p.warnings,p.vacuity,p.runs,p.operational).unwrap();
}
fn seed(value: &JsonValue) -> Seed {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|slot| {
            slot.as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| {
                    let value = v
                        .as_bool()
                        .map_or_else(|| Value::Int(v.as_i64().unwrap()), Value::Bool);
                    (k.clone(), value)
                })
                .collect()
        })
        .collect()
}
pub(super) fn string<'a>(r: &'a JsonValue, k: &str) -> Option<&'a str> {
    r.get(k).and_then(JsonValue::as_str)
}
pub(super) fn lexical_analyze(snapshot: Snapshot) -> Analysis {
    let request = parse_json(r#"{"validation_mode":"lexical"}"#).unwrap();
    let mut raw = String::new();
    let mut attempted = false;
    let a = analyze(snapshot, &request, &mut raw, &mut attempted);
    assert!(!attempted && raw.is_empty());
    a
}

fn analyze(snapshot: Snapshot, r: &JsonValue, raw: &mut String, attempted: &mut bool) -> Analysis {
    if string(r, "validation_mode") == Some("lexical") {
        assert!(r.get("lift").is_none());
        let result = candidate::settled(&snapshot)
            .and_then(|input| candidate::core::complete_for(input, true));
        return Analysis::from_check(result);
    }
    let a = candidate::analyze(snapshot);
    if let Some(keys) = r.get("lift").and_then(JsonValue::as_array)
        && !matches!(string(r, "comparison"), Some("baseline" | "rerun"))
        && let Ok(m) = &a.result
    {
        *attempted = true;
        let lifted = m
            .effective
            .locals
            .values()
            .flatten()
            .filter(|id| keys.iter().any(|k| k.as_str() == Some(id.name())))
            .cloned()
            .collect::<BTreeSet<_>>();
        assert_eq!(lifted.len(), keys.len());
        writeln!(raw, "lift={lifted:?}").unwrap();
        return a.with_lift(lifted);
    }
    a
}

fn assess<'a>(
    a: &'a Analysis,
    r: &JsonValue,
    cap: Capability,
    raw: &mut String,
) -> Result<(Assessment<'a>, &'static str), candidate::RequestError> {
    let scope = match string(r, "scope") {
        Some("Public") => Scope::Public,
        None | Some("Full") => Scope::Full,
        _ => unreachable!(),
    };
    let model = a.result.as_ref().unwrap();
    let request = match string(r, "focus").unwrap() {
        "All" => ClaimRequest::All,
        focus => {
            let namespace = model
                .facts
                .actors
                .keys()
                .find(|f| f.name() == focus)
                .map_or_else(|| "A".to_owned(), |f| f.namespace.join("::"));
            ClaimRequest::Claims(vec![Probe::new(&namespace, focus)])
        }
    };
    let mut options = ProofOptions::default();
    if let Some(max) = r.get("max_states") {
        options.max_states = max.as_usize().unwrap();
    }
    if let Some(check) = r.get("check_vacuity") {
        options.check_vacuity = check.as_bool().unwrap();
    }
    let controls = evidence::Inputs {
        timer_participants: (string(r, "kind") == Some("joint"))
            .then(|| super::events::invalid_links(model, r)),
        seed: r.get("seed").map(seed),
        initial_states: r
            .get("states")
            .into_iter()
            .flat_map(|v| v.as_array().unwrap())
            .map(|v| v.as_str().unwrap().to_owned())
            .collect(),
        reverse_entries: string(r, "discovery") == Some("reverse"),
        additional_seeds: r
            .get("additional_seeds")
            .map(|v| v.as_array().unwrap().iter().map(seed).collect())
            .unwrap_or_default(),
        ..evidence::Inputs::default()
    };
    writeln!(
        raw,
        "scope={scope:?} request={request:?} options={options:?} capability={cap:?}"
    )
    .unwrap();
    let authorized = a.assess_with(&scope, &request, options, cap, controls)?;
    writeln!(raw, "inputs={:?}", authorized.inputs).unwrap();
    if let Some(keys) = r.get("private").and_then(JsonValue::as_array) {
        assert_eq!(cap, Capability::Actors);
        assert!(
            authorized.raw.lifted.is_empty(),
            "private selection requires the baseline"
        );
        let selected = authorized
            .raw
            .outcomes
            .keys()
            .filter(|c| keys.iter().any(|k| k.as_str() == Some(claim(c).as_str())))
            .cloned()
            .collect::<BTreeSet<_>>();
        assert_eq!(selected.len(), keys.len());
        writeln!(
            raw,
            "authorization={:?} private={selected:?}",
            authorized.raw.operational
        )
        .unwrap();
        let narrowed = evidence::controlled(
            model,
            Some(&selected),
            options,
            evidence::Inputs {
                edition: Edition::Actors,
                ..evidence::Inputs::default()
            },
        );
        let backend = narrowed.operational.as_ref().unwrap().backend().0;
        return Ok((narrowed, backend));
    }
    Ok((authorized.raw, authorized.solver))
}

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
                Capability::Effects => unreachable!("e capability in d runner"),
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

pub(super) fn observe(id: &str, source: &str, request: &str, snapshot: Snapshot) {
    let r = parse_json(request).unwrap();
    let revision = snapshot.revision.clone();
    let manifest = &revision.manifest.as_ref().unwrap().text;
    let cap = match string(&r, "capability").unwrap() {
        "Actors" => Capability::Actors,
        "Operational" => Capability::Operational,
        "Reference" => Capability::Reference,
        _ => unreachable!(),
    };
    let (solver, mode) = backend_mode();
    let mut raw = format!("solver={solver:?} request={request}\n");
    let start = EXPLORES.get();
    let mut attempted = false;
    let repeat = snapshot.with_changes(&[]).unwrap();
    let a = if string(&r, "discovery") == Some("refreshed") {
        super::replay::refresh(&snapshot, &mut raw)
    } else {
        analyze(snapshot, &r, &mut raw, &mut attempted)
    };
    let mut fields = initial(source, cap, mode);
    writeln!(
        raw,
        "validation={:?}",
        a.status().expect("unexpected refusal")
    )
    .unwrap();
    match &a.result {
        Err(d) => {
            let d = d.language_ref();
            if r.get("lift").is_some() {
                fields.insert("searches", (EXPLORES.get() - start).to_string());
                if !attempted {
                    fields.insert("lift_attempted", attempted.to_string());
                }
            }
            fields.insert("validation", q("INVALID"));
            fields.insert("diagnostics", diagnostics(&d.issues));
            writeln!(raw, "{d:?}").unwrap();
        }
        Ok(m) => {
            fields.insert("validation", q("VALID"));
            fields.insert("diagnostics", diagnostics(&m.facts.warnings));
            writeln!(raw, "warnings={:?}", m.facts.warnings).unwrap();
            let kind = string(&r, "kind").unwrap();
            let mut assessed = None;
            if kind == "reject" {
                assert_eq!(cap, Capability::Actors);
                assert_eq!(string(&r, "focus"), Some("All"));
                super::bounds::reject(&r, &a, &mut fields, &mut raw);
            }
            if matches!(kind, "proof" | "request" | "key" | "joint")
                && string(&r, "difference") != Some("source")
            {
                match assess(&a, &r, cap, &mut raw) {
                    Ok((p, backend)) => {
                        assert_ne!(kind, "request", "unexpected acceptance: {id}");
                        if kind == "proof" {
                            if r.get("discovery").is_some() {
                                fields.insert("reused", (EXPLORES.get() == start).to_string());
                            }
                            proof(&p, backend, &mut fields, &mut raw);
                            if r.get("lift").is_some() {
                                identity::lift(&repeat, &r, cap, &p, &mut raw);
                            }
                            if id == "isolation.full" {
                                identity::ledger(&a, &mut raw);
                            }
                            verify(id, repeat, &r, cap, (&p, backend), &mut fields, &mut raw);
                        } else {
                            writeln!(raw, "control={:?}", p.operational).unwrap();
                        }
                        assessed = Some(p);
                    }
                    Err(e) => {
                        assert_eq!(kind, "request", "unexpected {e:?}: {id}");
                        fields.insert("error", q(e.code));
                        fields.insert("searches", (EXPLORES.get() - start).to_string());
                        writeln!(raw, "{e:?}").unwrap();
                    }
                }
            }
            super::project(id, &r, m, assessed.as_ref(), &mut fields, &mut raw);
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

fn verify(
    id: &str,
    repeat: Snapshot,
    r: &JsonValue,
    cap: Capability,
    (p, backend): (&Assessment<'_>, &str),
    fields: &mut Fields,
    raw: &mut String,
) {
    let fresh = analyze(repeat, r, &mut String::new(), &mut false);
    let at_replay = EXPLORES.get();
    let (second, version) = assess(&fresh, r, cap, &mut String::new()).unwrap();
    if let Some(discovery) = string(r, "discovery") {
        assert!(EXPLORES.get() > at_replay);
        let report = p.operational.as_ref().unwrap();
        let first = &report.events.edges.first().unwrap().family.0;
        let mut ordered = report.directions.entries.keys();
        assert!(ordered.len() > 1);
        let reverse = discovery == "reverse";
        assert_eq!(
            Some(first),
            if reverse {
                ordered.next_back()
            } else {
                ordered.next()
            }
        );
        if reverse {
            let JsonValue::Object(mut cold) = r.clone() else {
                unreachable!()
            };
            cold.remove("discovery");
            let (normal, _) =
                assess(&fresh, &JsonValue::Object(cold), cap, &mut String::new()).unwrap();
            let other = normal.operational.as_ref().unwrap();
            assert_ne!(first, &other.events.edges.first().unwrap().family.0);
            assert_eq!(report.directions, other.directions);
            assert_eq!(report.states, other.states);
            assert_eq!(report.ledgers, other.ledgers);
            for family in report.runs.keys() {
                assert!(
                    report
                        .events
                        .edges
                        .iter()
                        .filter(|e| &e.family == family)
                        .eq(other.events.edges.iter().filter(|e| &e.family == family))
                );
            }
        }
    }
    assert_eq!(version, backend);
    let mut baseline = Fields::new();
    proof(&second, version, &mut baseline, &mut String::new());
    let repeatable = baseline
        .iter()
        .all(|(key, value)| fields.get(key) == Some(value));
    super::replay::project(id, p, &second, repeatable, fields, raw);
}
