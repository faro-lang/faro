use super::{Analysis, Capability, ClaimRequest, Probe, ProofOptions, Scope, single_call};
use crate::candidate::{
    DeclId,
    claims::Claim,
    diagnostics::Location,
    evidence::{Assessment, Outcome, Reason},
    operational::report::Report,
};
use crate::candidate::{
    activation::field_mark,
    calls::domains::{self, Domain},
    destination::Context,
    graph::Index,
    identity::File,
};
use crate::catalog::manifest::sha256_hex;
use crate::{
    candidate::{
        evidence::{self, Inputs},
        operational::values::{Tuple, Value},
    },
    json::{JsonValue, parse_json},
    query::json_str as q,
};
use std::{collections::BTreeMap, fmt::Write as _, io::Write};
type Fields = BTreeMap<&'static str, String>;
fn array(items: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", items.into_iter().collect::<Vec<_>>().join(","))
}
fn object(fields: &Fields) -> String {
    format!(
        "{{{}}}",
        fields
            .iter()
            .map(|(k, v)| format!(r#""{k}":{v}"#))
            .collect::<Vec<_>>()
            .join(",")
    )
}
fn span(l: &Location) -> String {
    format!("[{},{}]", l.span.start, l.span.end)
}
fn diagnostic(owner: &str, code: &str, primary: &str, related: &str) -> String {
    format!(r#"[{owner},"{code}",{primary},{related}]"#)
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Activity {
    spawns: usize,
    attempts: usize,
    compiles: usize,
    searches: usize,
}
impl Activity {
    pub(super) fn now() -> Self {
        use crate::candidate::inspection::{COMPILES, EXPLORES, SPAWN_ATTEMPTS, SPAWNS};
        Self {
            spawns: SPAWNS.get(),
            attempts: SPAWN_ATTEMPTS.get(),
            compiles: COMPILES.get(),
            searches: EXPLORES.get(),
        }
    }
    pub(super) fn assert_executed(self) {
        let diff = self.elapsed();
        assert!(
            diff.attempts > 0
                && diff.attempts >= diff.spawns
                && diff.compiles > 0
                && diff.searches > 0,
            "{diff:?}"
        );
    }
    fn elapsed(self) -> Self {
        let now = Self::now();
        Self {
            spawns: now.spawns - self.spawns,
            attempts: now.attempts - self.attempts,
            compiles: now.compiles - self.compiles,
            searches: now.searches - self.searches,
        }
    }
}
fn stopped(reason: &str, activity: Activity) -> String {
    assert_eq!(
        activity,
        Activity::default(),
        "{reason} crossed the proof boundary"
    );
    format!(
        r#"{{"roots":0,"states":0,"combinations":0,"frontier":0,"queries":0,"stop":"{reason}"}}"#
    )
}

pub(in crate::candidate) fn emit(id: &str, source: &str, request: &str, actual: &str, raw: &str) {
    let group = id.split_once('.').unwrap().0;
    let observation = format!(
        r#"{{"id":"{id}","group":"{group}","source":{source},"request":{request},"actual":{actual}}}"#
    );
    parse_json(&observation).unwrap();
    assert!(!raw.is_empty());
    let Ok(dir) = std::env::var("M10_OPERATIONS") else {
        return;
    };
    let run = std::env::var("M10_RUN").unwrap();
    let mut out = std::fs::File::create_new(std::path::Path::new(&dir).join(id)).unwrap();
    let thread = std::thread::current();
    let test = thread.name().unwrap();
    let mut joined = Vec::new();
    for field in [run.as_str(), test, id, &observation, raw] {
        joined.extend_from_slice(&u64::try_from(field.len()).unwrap().to_le_bytes());
        joined.extend_from_slice(field.as_bytes());
    }
    for s in [
        "test",
        test,
        "join",
        &sha256_hex(&joined),
        "case",
        id,
        "run",
        &run,
        "observation",
        &observation,
        "raw",
        raw,
    ] {
        out.write_all(&u64::try_from(s.len()).unwrap().to_le_bytes())
            .unwrap();
        out.write_all(s.as_bytes()).unwrap();
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "Keep related checked observations together for review"
)]
pub(super) fn observe(
    id: &str,
    text: &str,
    request: &str,
    a: &Analysis,
    revision: &str,
    start: Activity,
) {
    let src = q(text);
    if let Err(d) = &a.result {
        let d = d.language_ref();
        let activity = start.elapsed();
        let diagnostics = array(d.issues.iter().map(|i| {
            diagnostic(
                "null",
                i.code,
                &span(&i.primary),
                &array(i.related.iter().map(span)),
            )
        }));
        assert!(!d.issues.is_empty());
        let mut fields = Fields::from([
            ("validation", q("INVALID")),
            ("diagnostics", diagnostics),
            ("work", stopped("validation", activity)),
            ("verdict", "null".into()),
        ]);
        if id.starts_with("parity.") {
            fields.insert("solver_launched", (activity.spawns > 0).to_string());
        }
        if !id.starts_with("bounds.") {
            fields.insert("owners", "[]".into());
        }
        emit(
            id,
            &src,
            request,
            &object(&fields),
            &format!("{revision} {d:?} {activity:?}"),
        );
        return;
    }
    let r = parse_json(request).unwrap();
    if id.starts_with("bounds.crossed_") {
        crossed(id, &src, request, a, revision);
        return;
    }
    let opt = |k| r.get(k).and_then(JsonValue::as_str);
    let scope = if opt("scope") == Some("Public") {
        Scope::Public
    } else {
        Scope::Full
    };
    let focus = opt("focus").unwrap();
    let req = match focus {
        "All" => ClaimRequest::All,
        "private(f,s)" => ClaimRequest::Claims(vec![Probe::new("A", "f")]),
        _ => {
            let (kind, target) = focus.strip_suffix(')').unwrap().split_once('(').unwrap();
            let probes = vec![Probe::new("A", target)];
            match kind {
                "Targets" => ClaimRequest::Targets(probes),
                "Claims" => ClaimRequest::Claims(probes),
                _ => unreachable!(),
            }
        }
    };
    let options = ProofOptions {
        max_states: r
            .get("max_states")
            .and_then(JsonValue::as_usize)
            .unwrap_or_else(|| ProofOptions::default().max_states),
        ..ProofOptions::default()
    };
    let capability = if opt("capability") == Some("Reference") {
        Capability::Reference
    } else {
        Capability::Operational
    };
    let mut raw = format!("{revision} {scope:?} {req:?} {options:?}");
    let mut order = vec![];
    let mut execute = |cap| {
        assert_ne!(cap, Capability::Actors, "d capability in c runner");
        if matches!(cap, Capability::Operational) || r.get("order").is_some() {
            order.push(match cap {
                Capability::Reference => "Reference",
                Capability::Operational => "Operational",
                Capability::Actors => unreachable!("d capability in c runner"),
                Capability::Effects => unreachable!("e capability in c runner"),
            });
        }
        let before = Activity::now();
        let result = if matches!(cap, Capability::Operational) {
            let seed = r.get("seed").map(|s| {
                if id == "checkout.admitted_retry" {
                    return vec![super::checkout::admitted_seed(a.result.as_ref().unwrap())];
                }
                s.as_array()
                    .unwrap()
                    .iter()
                    .map(|v| Tuple::from([("b".into(), Value::Bool(v.as_bool().unwrap()))]))
                    .collect()
            });
            let duplicate_initial = r
                .get("duplicate_initial")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let interrupt = opt("feasibility").map(|f| usize::from(f == "unanswered"));
            a.assess_with(
                &scope,
                &req,
                options,
                cap,
                Inputs {
                    seed,
                    duplicate_initial,
                    interrupt,
                    responder: (interrupt == Some(1))
                        .then(|| super::protocol::double("unanswered")),
                    ..Inputs::default()
                },
            )
        } else {
            a.assess_for(&scope, &req, options, cap)
        };
        write!(raw, " delta={:?} ", before.elapsed()).unwrap();
        if let Ok(p) = &result {
            write!(raw, "{:?} {:?}", p.raw.outcomes, p.raw.runs).unwrap();
        }
        result
    };
    let mut reference = None;
    let result = if let Some(order) = r.get("order") {
        if order.as_array().unwrap()[0].as_str() == Some("Reference") {
            reference = Some(execute(Capability::Reference).unwrap());
            execute(capability)
        } else {
            let proof = execute(capability);
            reference = Some(execute(Capability::Reference).unwrap());
            proof
        }
    } else {
        execute(capability)
    };
    let proof = match result {
        Err(e) => {
            let activity = start.elapsed();
            write!(raw, " {e:?} {activity:?}").unwrap();
            emit(
                id,
                &src,
                request,
                &format!(
                    r#"{{"error":"{}","verdict":null,"work":{},"solver_launched":{},"compiled":{}}}"#,
                    e.code,
                    stopped("request_error", activity),
                    activity.spawns > 0,
                    activity.compiles > 0
                ),
                &raw,
            );
            return;
        }
        Ok(p) => p,
    };
    if matches!(
        id,
        "properties.counter_only"
            | "properties.cross_machine"
            | "properties.ordered"
            | "properties.reversed"
            | "properties.any_O"
            | "properties.any_P"
    ) {
        reference = Some(execute(Capability::Reference).unwrap());
    }
    assert_eq!(proof.ceiling, Scope::Full);
    let same = reference.as_ref().map(|other| other.inputs == proof.inputs);
    if let Some(other) = &reference {
        write!(
            raw,
            " {:?} {:?} {:?}",
            other.inputs, proof.inputs, other.raw.warnings
        )
        .unwrap();
    }
    let p = if focus == "private(f,s)" {
        evidence::execute(
            proof.raw.input,
            Some(&std::collections::BTreeSet::from([single_call(
                &proof, "s",
            )])),
            options,
            None,
        )
    } else {
        proof.raw
    };
    let report = p.operational.as_ref().unwrap();
    assert_eq!(report.selected.len(), p.outcomes.len(), "{id}");
    write!(
        raw,
        "{:?} {:?} {report:?} combined charges={:?}",
        p.outcomes,
        p.warnings,
        report
            .ledgers
            .iter()
            .map(|(id, work)| (id, work.total()))
            .collect::<BTreeMap<_, _>>()
    )
    .unwrap();
    if id == "checkout.admitted_retry" {
        let (owner, policy) = super::checkout::key_store(p.input);
        writeln!(
            raw,
            "Id owner declaration: {owner:?} {policy:?}; no datastore operation"
        )
        .unwrap();
    }
    let mut actual = project(id, text, &order, &p, report);
    if let Some(other) = reference {
        if id.starts_with("boundary.mixed_") {
            actual.insert("identities_equal", same.unwrap().to_string());
            let policies = array(p.input.facts.actors.iter().map(|(d, a)| {
                let mode = |key| {
                    a.decisions
                        .iter()
                        .find(|v| v.field == key)
                        .map(|v| v.used.as_str())
                        .unwrap()
                };
                let active = array(a.active.iter().map(|v| q(v.name())));
                let excluded = array(
                    a.local
                        .iter()
                        .filter(|v| !a.active.contains(v))
                        .map(|v| q(v.name())),
                );
                format!(
                    r#"["{}",{active},{excluded},"{}","{}"]"#,
                    name(d),
                    mode("crash_model"),
                    mode("isolation")
                )
            }));
            actual.insert("policies", policies);
            actual.insert(
                "validation_warnings",
                array(p.input.facts.warnings.iter().map(|w| {
                    format!(
                        r#"["{}",{},{}]"#,
                        w.code,
                        span(&w.primary),
                        array(w.related.iter().map(span))
                    )
                })),
            );
        } else {
            let reason = other.raw.warnings.iter().find_map(|w| match w.reason {
                Reason::Unsupported(s) | Reason::MissingEvidence(s) => Some(s),
                _ => None,
            });
            actual.insert("reference", reason.map_or_else(|| "null".into(), q));
        }
    }
    emit(id, &src, request, &object(&actual), &raw);
}
fn name(d: &DeclId) -> String {
    assert!(matches!(
        d.namespace.join("::").as_str(),
        "A" | "App::Ledger" | "App::Z3Probe"
    ));
    d.owners
        .iter()
        .map(|o| o.name.as_str())
        .collect::<Vec<_>>()
        .join(".")
}
fn claim(c: &Claim) -> String {
    match c {
        Claim::Call(d) => format!("Call({})", name(d)),
        Claim::Safety(d) => format!("Safety({})", name(d)),
        Claim::Invariant(d, i) => format!("Invariant({},{})", name(d), name(i)),
        Claim::Realizability(d) => format!("Realizability({})", name(d)),
        Claim::Escalation(d) => format!("Escalation({})", name(d)),
        Claim::Return(d, i) => format!("Return({},{i})", name(d)),
        Claim::Requirement(d, g) => format!("Requirement({},{g:?})", name(d)),
    }
}
fn row(c: &Claim, o: &Outcome, r: &Report) -> String {
    format!(
        r#"["{}","{}","{}",{}]"#,
        claim(c),
        format!("{:?}", o.status).to_uppercase(),
        format!("{:?}", o.trigger).to_lowercase(),
        r.vacuous.contains(c)
    )
}
fn options(o: ProofOptions) -> String {
    let trace = if o.max_trace_steps == usize::MAX {
        q("usize::MAX")
    } else {
        o.max_trace_steps.to_string()
    };
    format!(
        r#"{{"max_states":{},"max_trace_steps":{trace},"check_vacuity":{},"exhaustive_reachability":{},"max_post_violation_states":{},"validate_bindings":{}}}"#,
        o.max_states,
        o.check_vacuity,
        o.exhaustive_reachability,
        o.max_post_violation_states,
        o.validate_bindings
    )
}
fn identity(p: &Assessment<'_>, r: &Report, text: &str, order: &[&str]) -> String {
    let mut fields = Fields::from([
        ("source_digest", q(&sha256_hex(text.as_bytes()))),
        ("scope", q("Full")),
        ("requested", options(p.requested)),
        ("effective", options(p.effective)),
        ("limits", format!("{:?}", r.directions.caps)),
        ("mutations", p.effective.check_vacuity.to_string()),
        ("solver", format!(r#"["{}","status-only"]"#, r.backend().0)),
        ("capabilities", format!("{order:?}")),
    ]);
    let rev = &p.input.graph.catalog.0;
    let (path, input) = rev.files.first_key_value().unwrap();
    assert_eq!(input.text, text);
    let selectors = rev
        .manifest
        .as_ref()
        .unwrap()
        .text
        .lines()
        .filter_map(|line| line.split_once(" = "))
        .filter(|(k, _)| matches!(*k, "faro" | "std"))
        .map(|(_, v)| v.to_owned());
    fields.insert("pair", array(selectors));
    fields.insert("source_path", q(path));
    if let Some((flow, a)) = p
        .input
        .facts
        .actors
        .iter()
        .filter(|(_, a)| a.active.iter().any(|d| d.name() == "nc"))
        .min_by_key(|(_, a)| a.decisions.iter().map(|d| d.site.location.span.start).min())
    {
        let policy = p.input.effective.get(flow);
        let crash = a
            .decisions
            .iter()
            .find(|d| d.field == "crash_model")
            .unwrap();
        fields.insert(
            "actors",
            format!(
                r#"[["{}","{}","{}",{}]]"#,
                a.active.first().unwrap().name(),
                crash.used,
                policy.word("liveness").unwrap(),
                {
                    let files = File::all(&p.input.graph.catalog);
                    let ctx = Context::new(
                        Index::new(&p.input.graph.source, &files),
                        &p.input.lowered.expansion,
                    );
                    span(
                        &field_mark(&ctx, &p.input.effective, flow, "crash_model")
                            .unwrap()
                            .location,
                    )
                }
            ),
        );
    }
    object(&fields)
}
fn work(p: &Assessment<'_>, r: &Report) -> String {
    let roots: usize = r.runs.values().map(|run| run.audit.roots.len()).sum();
    let states: usize = r.ledgers.values().map(|l| l.states).sum();
    let (mut combinations, mut typed, mut seed_assignments, mut total) = (0, 0, 0, 0);
    for ledger in r.ledgers.values() {
        combinations += ledger.combinations;
        typed += ledger.typed;
        seed_assignments += ledger.seed_assignments;
        total += ledger.total();
    }
    assert_eq!(total, combinations + typed + seed_assignments);
    let frontier = r
        .ledgers
        .values()
        .map(|l| l.frontier)
        .max()
        .unwrap_or_default();
    let queries: usize = r
        .ledgers
        .values()
        .map(|l| crate::candidate::operational::limits::QUERIES - l.remaining)
        .sum();
    let stop = if r
        .omissions
        .iter()
        .any(|(_, _, e)| matches!(e, Reason::ProofBudget("max_states", ..)))
    {
        "max_states"
    } else if r
        .omissions
        .iter()
        .any(|(_, _, e)| matches!(e, Reason::ProofBudget("formula_nodes", ..)))
    {
        "formula_nodes"
    } else if r
        .ledgers
        .keys()
        .any(|d| p.input.facts.actors.contains_key(d))
        && roots == 0
    {
        "admission"
    } else if r.backend().0 == "none"
        && r.omissions
            .iter()
            .any(|(_, _, e)| matches!(e, Reason::MissingEvidence("solver")))
    {
        "absent"
    } else if r.omissions.iter().any(|(_, site, reason)| {
        matches!(reason, Reason::Unsupported("extern_seed"))
            || site.node.is_some_and(|node| {
                !r.edges.iter().any(|(edge, ..)| {
                    edge.family == site.family
                        && edge.node == Some(node)
                        && edge.actor == site.actor
                        && edge.channel == site.channel
                })
            })
    }) {
        "omission"
    } else {
        "complete"
    };
    format!(
        r#"{{"roots":{roots},"states":{states},"combinations":{combinations},"typed":{typed},"seed_assignments":{seed_assignments},"total":{total},"frontier":{frontier},"queries":{queries},"stop":"{stop}"}}"#
    )
}
fn diagnostics(p: &Assessment<'_>, r: &Report, selected: bool) -> String {
    let mut rows = vec![];
    for (c, site, reason) in &r.omissions {
        if p.outcomes.contains_key(c) == selected && selected {
            let at = &site.mark.location;
            let source = p
                .warnings
                .iter()
                .find(|w| {
                    w.claim.as_ref() == Some(c)
                        && &w.reason == reason
                        && w.related.iter().map(|(p, a, b)| (p, *a, *b)).eq(site
                            .related
                            .iter()
                            .map(|m| {
                                (&m.location.path, m.location.span.start, m.location.span.end)
                            }))
                        && w.site.as_ref().is_some_and(|(path, start, end)| {
                            path == &at.path && *start == at.span.start && *end == at.span.end
                        })
                })
                .unwrap();
            rows.push((
                !matches!(reason, Reason::ProofBudget("max_actors", ..)),
                Some(c),
                diagnostic(
                    &q(&claim(c)),
                    source.code,
                    &span(at),
                    &array(source.related.iter().map(|(_, a, b)| format!("[{a},{b}]"))),
                ),
            ));
        }
    }
    for (c, o) in &r.results {
        if p.outcomes.contains_key(c) != selected {
            continue;
        }
        for w in &o.witnesses {
            rows.push((
                true,
                Some(c),
                diagnostic(
                    &q(&claim(c)),
                    w.code,
                    &span(&w.primary.location),
                    &array(w.related.iter().map(|m| span(&m.location))),
                ),
            ));
        }
    }
    if selected {
        for w in p
            .warnings
            .iter()
            .filter(|w| w.claim.is_none() || matches!(w.reason, Reason::Vacuity(_)))
        {
            let primary = w
                .site
                .as_ref()
                .map_or_else(|| "null".into(), |(_, a, b)| format!("[{a},{b}]"));
            let owner = w
                .claim
                .as_ref()
                .map_or_else(|| "null".into(), |c| q(&claim(c)));
            rows.push((
                true,
                w.claim.as_ref(),
                diagnostic(&owner, w.code, &primary, "[]"),
            ));
        }
    }
    rows.sort_by_key(|(group, c, _)| (*group, *c));
    array(rows.into_iter().map(|(_, _, s)| s))
}

fn project(id: &str, text: &str, order: &[&str], p: &Assessment<'_>, r: &Report) -> Fields {
    let mut fields = Fields::from([
        ("identity", identity(p, r, text, order)),
        (
            "owners",
            array(p.outcomes.iter().map(|(c, o)| row(c, o, r))),
        ),
        (
            "not_checked",
            array(p.not_checked.iter().map(|c| q(&claim(c)))),
        ),
        (
            "prerequisites",
            array(
                r.results
                    .iter()
                    .filter(|(c, _)| {
                        !p.outcomes.contains_key(*c)
                            && matches!(c, Claim::Call(_) | Claim::Return(..))
                    })
                    .map(|(c, o)| row(c, o, r)),
            ),
        ),
        ("diagnostics", diagnostics(p, r, true)),
        ("work", work(p, r)),
        ("verdict", q(&format!("{:?}", p.status).to_uppercase())),
    ]);
    if id.starts_with("boundary.call_")
        || id.starts_with("boundary.return_")
        || id.starts_with("paths.state_")
    {
        fields.insert("prerequisite_diagnostics", diagnostics(p, r, false));
    }
    if p.outcomes.is_empty() || id == "boundary.guarantee" {
        if p.outcomes.is_empty() {
            fields.insert(
                "unenforced",
                array(p.inventory.unenforced.iter().map(|d| q(&name(d)))),
            );
        }
        fields.insert(
            "conformance",
            array(p.inventory.conformance.iter().map(|d| q(&name(d)))),
        );
    }
    directions(id, p, r, &mut fields);
    fields.insert("seeds", seeds(p, r));
    fields.insert("trace", trace(r));
    fields.insert("omissions", omissions(p, r));
    let mut checks = vec![];
    if id.starts_with("properties.") {
        properties(id, p, r, &mut fields, &mut checks);
    } else {
        contracts(id, p, r, &mut fields, &mut checks);
    }
    fields.insert("checks", array(checks));
    fields
}
use crate::check::e3::{
    explore::{ActorPc, ExitKind},
    model::operational::Channel,
};
fn val(v: &Value) -> String {
    match v {
        Value::Opaque(Domain::Distinct(..), _) | Value::Text(_) => super::checkout::value(v),
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::None => "null".into(),
        Value::Record(t) => array(t.values().map(val)),
        _ => q(&format!("{v:?}")),
    }
}
fn seeds(p: &Assessment<'_>, r: &Report) -> String {
    let files = File::all(&p.input.graph.catalog);
    let mut ctx = Context::new(
        Index::new(&p.input.graph.source, &files),
        &p.input.lowered.expansion,
    );
    ctx.declarations
        .primary
        .clone_from(&p.input.lowered.primary);
    let mut rows = vec![];
    for (family, run) in &r.runs {
        let model = run.admission.as_ref().unwrap();
        for root in &run.audit.roots {
            let node = &run.audit.nodes[root];
            let mut names = vec![];
            let mut arguments = vec![];
            let mut obligations = vec![];
            for (actor, (slot, _, attempt, _)) in node.actors.iter().enumerate() {
                let flow = p.reverse[&model.flows[usize::from(*slot)].fqn];
                names.push(name(flow));
                assert_eq!(*attempt, 1);
                let target = &p.input.facts.actors[flow].target;
                let (params, _) = domains::signature(&ctx, target).unwrap();
                let worlds = &r.states[&(family.clone(), *root)][actor];
                assert!(
                    worlds
                        .iter()
                        .all(|w| w.history.values().all(|v| matches!(v, Value::Skipped)))
                );
                arguments.push(array(params.iter().map(|(k, domain)| {
                    if r.directions.seed.is_some() {
                        return val(&worlds[0].inputs[k]);
                    }
                    match domain {
                        Domain::Int(lo, hi) => format!(r#"["{k}",{lo},{hi}]"#),
                        Domain::Bool => format!(r#"["{k}",false,true]"#),
                        Domain::Opaque(None) => format!(r#"["{k}","Uuid"]"#),
                        _ => panic!("{domain:?}"),
                    }
                })));
                obligations.push(active(p, &node.snapshot, actor));
            }
            let order = (0..names.len()).collect::<Vec<_>>();
            assert!(node.snapshot.held_locks.is_empty());
            rows.push(format!(r#"{{"family":{names:?},"arguments":{},"actor_order":{order:?},"instance":0,"attempt":{},"active_obligations":{},"outcomes":[],"held_locks":[],"transaction":null}}"#,array(arguments),node.actors[0].2,array(obligations)));
        }
    }
    array(rows)
}
fn active(p: &Assessment<'_>, s: &crate::check::e3::TraceSnapshot, actor: usize) -> String {
    array(
        s.actor_obligations
            .get(&actor)
            .into_iter()
            .flatten()
            .map(|o| q(&name(p.reverse[o]))),
    )
}
fn trace(r: &Report) -> String {
    let mut nodes = BTreeMap::new();
    for (family, run) in &r.runs {
        for root in &run.audit.roots {
            nodes.insert((family, *root), nodes.len());
        }
    }
    let mut rows = vec![];
    for (site, attempt, dest) in &r.edges {
        let family = site.family.as_ref().unwrap();
        let run = &r.runs[family];
        let model = run.admission.as_ref().unwrap();
        let actor = site.actor.unwrap();
        let step = site.step.as_ref().unwrap().name();
        let node = nodes[&(family, site.node.unwrap())];
        let next = nodes.len();
        nodes.entry((family, *dest)).or_insert(next);
        let (slot, pc, _, _) = &run.audit.nodes[dest].actors[actor];
        let target = match pc {
            ActorPc::Step(s) => model.flows[usize::from(*slot)].steps[usize::from(*s)]
                .name
                .clone(),
            ActorPc::Done(ExitKind::Ok) => "ok".into(),
            ActorPc::Done(ExitKind::LogicErr(t)) if r.directions.seed.is_some() => {
                t.trim_matches('\'').to_owned()
            }
            ActorPc::Done(ExitKind::LogicErr(t)) => format!("logic_err({t})"),
            ActorPc::Done(ExitKind::EnvErr(t)) => format!("env_err({t})"),
            ActorPc::Done(ExitKind::Crashed) => "crashed".into(),
        };
        let channel = match site.channel.as_ref().unwrap() {
            Channel::Ok => {
                let from = &run.audit.nodes[&site.node.unwrap()].actors[actor];
                let ActorPc::Step(pc) = from.1 else {
                    unreachable!()
                };
                let bind = &model.flows[usize::from(from.0)].steps[usize::from(pc)].bind;
                let output = bind.as_ref().and_then(|b| {
                    r.states.get(&(family.clone(), *dest))?[actor]
                        .first()?
                        .locals
                        .get(b)
                });
                let mut candidates = r
                    .conditions
                    .iter()
                    .filter(|(s, k, _, v, ok)| {
                        s.node == site.node
                            && s.actor == site.actor
                            && s.family == site.family
                            && *k == "ensures"
                            && v.is_some()
                            && *ok == Ok(true)
                    })
                    .filter_map(|(_, _, _, v, _)| v.as_ref());
                let unique = candidates.next().filter(|_| candidates.next().is_none());
                match site.result.as_ref().or(output).or(unique) {
                    Some(Value::Bool(v)) => format!("ok({v})"),
                    Some(Value::Int(v)) => format!("ok({v})"),
                    Some(Value::None) => "ok(None)".into(),
                    _ => "ok".into(),
                }
            }
            Channel::Environment(t) => t.trim_matches('\'').to_string(),
            Channel::Logic(t) if target == "ok" => t.trim_matches('\'').to_owned(),
            Channel::Logic(t) => format!("logic_err({t})"),
        };
        rows.push(format!(
            r#"[{node},{actor},"{step}",{attempt},"{channel}","{target}"]"#
        ));
    }
    array(rows)
}
fn omission(
    report: &Report,
    c: &Claim,
    s: &crate::candidate::operational::report::Site,
    reason: &Reason,
) -> (&'static str, String, String) {
    use crate::check::e3::model::CompiledSimpleTarget;
    let (why, mut detail) = match reason {
        Reason::ProofBudget(k, n, max) => ("proof_budget", format!(r#"["{k}",{n},{max}]"#)),
        Reason::MissingEvidence(d) => ("missing_evidence", q(d)),
        Reason::Unsupported(d) => ("unsupported_semantics", q(d)),
        other => panic!("{other:?}"),
    };
    if let Some(cause) = s.cause {
        detail = q(cause);
    }
    let pair = || {
        let (entry, peer) = s.family.as_ref().unwrap();
        array([q(entry.name()), q(peer.name())])
    };
    let suffix = match reason {
        Reason::ProofBudget("max_states", ..) => {
            let mut fields = vec![];
            if s.actor.is_none()
                || report
                    .runs
                    .get(s.family.as_ref().unwrap())
                    .is_some_and(|run| run.admission.as_ref().unwrap().max_actors > 1)
            {
                fields.push(pair());
                if let Some(actor) = s.actor {
                    fields.push(actor.to_string());
                }
            }
            if let Some(channel) = &s.channel {
                fields.push(q(match channel {
                    Channel::Ok => "ok",
                    Channel::Environment(t) | Channel::Logic(t) => t.trim_matches('\''),
                }));
            }
            array(fields)
        }
        Reason::Unsupported("declared_requirement") => {
            let Claim::Requirement(_, g) = c else {
                unreachable!()
            };
            array([q(&snake(&format!("{g:?}")))])
        }
        Reason::Unsupported("mixed_crash_policy") => {
            let subject = s.subject.as_ref().unwrap();
            detail = array([detail, q(subject.name())]);
            array([q(s.family.as_ref().unwrap().0.name()), q(subject.name())])
        }
        Reason::Unsupported("extern_seed") => array([pair()]),
        Reason::MissingEvidence("binding") => {
            assert_eq!(
                report.footprints[s.footprint.unwrap()].destinations.len(),
                2
            );
            array([q("then"), q("else")])
        }
        Reason::MissingEvidence("state") => array([q("standalone")]),
        Reason::MissingEvidence("solver") if matches!(c, Claim::Realizability(_)) => {
            array([q("realizability")])
        }
        Reason::MissingEvidence("interval_overlap" | "unanswered_query") => {
            let step = s.step.as_ref().unwrap().name();
            array([q(&format!("{step}.pass")), q(&format!("{step}.fail"))])
        }
        Reason::Unsupported("value_theory") if matches!(s.channel, Some(Channel::Logic(_))) => {
            let Some(Channel::Logic(tag)) = &s.channel else {
                unreachable!()
            };
            let family = s.family.as_ref().unwrap();
            let run = &report.runs[family];
            let (f, ActorPc::Step(_), ..) =
                run.audit.nodes[&s.node.unwrap()].actors[s.actor.unwrap()]
            else {
                unreachable!()
            };
            let flow = &run.admission.as_ref().unwrap().flows[usize::from(f)];
            let mut fields = vec![q(tag.trim_matches('\''))];
            let impact = &report.footprints[s.footprint.unwrap()];
            for destination in &impact.destinations {
                let CompiledSimpleTarget::Step(next) = destination else {
                    continue;
                };
                fields.push(q(&flow.steps[*next].name));
            }

            array(fields)
        }
        Reason::Unsupported("value_theory") => {
            array([q(if matches!(c, Claim::Realizability(_)) {
                "realizability"
            } else {
                "return"
            })])
        }
        _ => array(s.subject.as_ref().or(s.step.as_ref()).map(|d| q(&name(d)))),
    };
    (why, detail, suffix)
}
fn omissions(p: &Assessment<'_>, r: &Report) -> String {
    let mut rows = vec![];
    if p.outcomes.is_empty()
        && p.warnings
            .iter()
            .any(|w| matches!(w.reason, Reason::NoClaims))
    {
        rows.push(r#"[null,"no_claims",null,"empty",[]]"#.into());
    }
    for (c, site, reason) in &r.omissions {
        let (why, detail, suffix) = omission(r, c, site, reason);
        rows.push(format!(
            r#"["{}","{why}",{},{detail},{suffix}]"#,
            claim(c),
            span(&site.mark.location)
        ));
    }
    array(rows)
}
#[expect(
    clippy::too_many_lines,
    reason = "Keep related checked observations together for review"
)]
fn directions(id: &str, p: &Assessment<'_>, r: &Report, fields: &mut Fields) {
    let mut dirs = vec![];
    for entry in r.ledgers.keys() {
        let Some(a) = p.input.facts.actors.get(entry) else {
            continue;
        };
        let policy = p.input.effective.get(entry);
        let max = policy.number("max_actors").unwrap();
        let selection = &r.directions.entries[entry];
        let ledger = &r.ledgers[entry];
        let mut inspected = vec![];
        let mut admitted = vec![];
        let mut initial = vec![];
        let mut isolation = "null".to_owned();
        let mut commit = "null".to_owned();
        let names = |peer: &DeclId| {
            if peer == entry {
                vec![name(entry); usize::try_from(max).unwrap().min(2)]
            } else {
                vec![name(entry), name(peer)]
            }
        };
        for peer in &selection.selected {
            let family = (entry.clone(), peer.clone());
            if let Some(run) = r.runs.get(&family) {
                let model = run.admission.as_ref().unwrap();
                for root in &run.audit.roots {
                    let visit = &run.audit.nodes[root];
                    let actors = visit
                        .actors
                        .iter()
                        .map(|(slot, ..)| name(p.reverse[&model.flows[usize::from(*slot)].fqn]))
                        .collect::<Vec<_>>();
                    admitted.push(actors.clone());
                    if visit.visited {
                        inspected.push(actors);
                    }
                }
                if peer == entry {
                    for m in &model.machines {
                        let counters = array(
                            m.counters
                                .iter()
                                .map(|c| format!(r#"["{}",{}]"#, c.name, c.init)),
                        );
                        initial.push(format!(
                            r#"["{}","{}",{counters}]"#,
                            name(p.reverse[&m.fqn]),
                            m.states[usize::from(m.initial)].trim_matches('\'')
                        ));
                    }
                    if id == "checkout.admitted_retry" {
                        // This store defines Id types. No transition touches it.
                        assert!(model.datastores.is_empty());
                        let (_, policy) = super::checkout::key_store(p.input);
                        isolation = q(policy.word("isolation").unwrap());
                        commit = q(policy.word("commit_outcome").unwrap());
                    } else if let Some(db) = model.datastores.first() {
                        isolation = q(&snake(&format!("{:?}", db.isolation)));
                        commit = q(&snake(&format!("{:?}", db.commit_outcome)));
                    }
                }
            }
        }
        if !r.runs.contains_key(&(entry.clone(), entry.clone())) {
            // A failed admission still retains the declared initial values
            // and the resolved actor policy, without allocating a root.
            use faro_syntax::syntax::ast::{MachineMember, MachineTail};
            let files = File::all(&p.input.graph.catalog);
            let ctx = Context::new(
                Index::new(&p.input.graph.source, &files),
                &p.input.lowered.expansion,
            );
            let ports = p
                .input
                .facts
                .callees
                .iter()
                .filter(|(step, _)| step.parent().as_ref() == Some(entry))
                .map(|(_, port)| port)
                .collect::<std::collections::BTreeSet<_>>();
            for (&machine, d) in &ctx.declarations.machines {
                if !ctx.within(&d.file.node(d.node)).any(|t| ports.contains(t)) {
                    continue;
                }
                let MachineTail::Inline { members, .. } = &d.body.tail else {
                    continue;
                };
                let init = p
                    .input
                    .effective
                    .get(machine)
                    .tags("initial")
                    .first()
                    .unwrap();
                let counters = array(members.iter().filter_map(|m| {
                    if let MachineMember::Counter(c) = m {
                        Some(format!(
                            r#"["{}",{}]"#,
                            c.name,
                            crate::candidate::parameters::integer(&c.init).unwrap()
                        ))
                    } else {
                        None
                    }
                }));
                initial.push(format!(
                    r#"["{}","{}",{counters}]"#,
                    name(machine),
                    init.trim_matches('\'')
                ));
            }
            for decision in &a.decisions {
                match decision.field {
                    "isolation" => isolation = q(&decision.used),
                    "commit_outcome" => commit = q(&decision.used),
                    _ => {}
                }
            }
        }
        let mut direction = Fields::new();
        let available = selection
            .available
            .get(entry)
            .into_iter()
            .chain(selection.available.iter().filter(|id| *id != entry))
            .map(name)
            .collect::<Vec<_>>();
        let selected = selection.selected.iter().map(name).collect::<Vec<_>>();
        let eligible = selection
            .selected
            .iter()
            .filter(|peer| selection.eligible.contains(*peer))
            .map(name)
            .collect::<Vec<_>>();
        let explored = selection
            .selected
            .iter()
            .filter(|peer| selection.explored.contains(*peer))
            .map(names)
            .collect::<Vec<_>>();
        let omitted = selection
            .selected
            .iter()
            .filter(|peer| selection.omitted.contains(*peer))
            .map(names)
            .collect::<Vec<_>>();
        direction.insert("available", format!("{available:?}"));
        direction.insert("selected", format!("{selected:?}"));
        direction.insert("eligible", format!("{eligible:?}"));
        if id.starts_with("bounds.roots_") {
            let mut details = direction.clone();
            details.insert("plans", selection.planned.len().to_string());
            details.insert("admitted", format!("{admitted:?}"));
            details.insert("inspected", format!("{inspected:?}"));
            details.insert("root_allocations", ledger.root_allocations.to_string());
            let remaining = ledger
                .remaining_descriptors
                .iter()
                .flat_map(|(_, index, len)| {
                    selection.selected.iter().skip(*index).take(*len).map(names)
                })
                .collect::<Vec<_>>();
            details.insert("duplicate_roots", ledger.duplicate_roots.to_string());
            details.insert("remaining_descriptors", format!("{remaining:?}"));
            fields.insert("families", object(&details));
        }
        direction.insert("explored", format!("{explored:?}"));
        direction.insert("omitted", format!("{omitted:?}"));
        if id == "coverage.peer" {
            fields.insert("families", object(&direction));
        }
        direction.insert("entry", q(entry.name()));
        direction.insert(
            "excluded",
            array(selection.excluded.iter().map(|d| q(&name(d)))),
        );
        direction.insert("max_actors", max.to_string());
        direction.insert("active", array(a.active.iter().map(|d| q(d.name()))));
        direction.insert(
            "excluded_relaxations",
            array(
                a.local
                    .iter()
                    .filter(|d| !a.active.contains(d))
                    .map(|d| q(d.name())),
            ),
        );
        direction.insert("liveness", q(policy.word("liveness").unwrap()));
        let crash = a
            .decisions
            .iter()
            .find(|d| d.field == "crash_model")
            .map_or_else(|| policy.word("crash_model").unwrap(), |d| &d.used);
        direction.insert("crash", q(crash));
        direction.insert("initial", array(initial));
        direction.insert("isolation", isolation);
        direction.insert("commit_outcome", commit);
        dirs.push(object(&direction));
    }
    fields.insert("directions", array(dirs));
}
fn snake(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        if c.is_ascii_uppercase() && !out.is_empty() {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}
use crate::check::e3::model::{CompiledInvTrigger, SigmaPred};
fn tree(pred: &SigmaPred) -> (usize, usize) {
    match pred {
        SigmaPred::Or(a, b) | SigmaPred::And(a, b) | SigmaPred::Implies(a, b) => {
            let (left_size, left_height) = tree(a);
            let (right_size, right_height) = tree(b);
            (
                1 + left_size + right_size,
                1 + left_height.max(right_height),
            )
        }
        SigmaPred::Not(a) => {
            let (left_size, left_height) = tree(a);
            (1 + left_size, 1 + left_height)
        }
        _ => (1, 1),
    }
}
fn values(id: &str, p: &Assessment<'_>, visit: &crate::check::e3::explore::audit::Visit) -> String {
    let s = &visit.snapshot;
    let machines = &s.machines;
    let state = || q(machines[0].state.trim_matches('\''));
    let counter = |i: usize| visit.counters[i][0][0].to_string();
    if id.contains("inactive") {
        let obligations = s.actor_obligations.get(&0);
        return array(["O", "P"].map(|o| {
            obligations
                .is_some_and(|all| all.iter().any(|f| p.reverse[f].name() == o))
                .to_string()
        }));
    }
    if id.contains("any_") {
        return array([state(), active(p, s, 0), active(p, s, 1)]);
    }
    if id.contains("ordered") {
        return array([counter(0), counter(1)]);
    }
    if id.contains("reversed") {
        return array([counter(1), counter(0)]);
    }
    if id.contains("states") {
        return array([state()]);
    }
    if id.contains("bounded") || id.contains("last_") {
        return array([counter(0)]);
    }
    match id {
        "properties.cross_machine" => array([state(), counter(1)]),
        "properties.counter_only" => array([counter(1)]),
        _ => array([state(), counter(0)]),
    }
}
#[expect(
    clippy::too_many_lines,
    reason = "Keep related checked observations together for review"
)]
fn properties(
    id: &str,
    p: &Assessment<'_>,
    r: &Report,
    fields: &mut Fields,
    checks: &mut Vec<String>,
) {
    use crate::candidate::properties::Test;
    for (family, run) in &r.runs {
        let model = run.admission.as_ref().unwrap();
        let audit = &run.audit;
        if id.ends_with("_call") {
            for (s, _, _, valid) in &r.calls {
                let step = s.step.as_ref().unwrap();
                if let Claim::Call(d) = &r.owners.calls[step] {
                    let node = s.node.unwrap();
                    let state = audit.nodes[&node].snapshot.machines[0]
                        .state
                        .trim_matches('\'');
                    checks.push(format!(
                        r#"["Call({})","pre",{node},"{state}",{valid}]"#,
                        name(d)
                    ));
                }
            }
        }
        for inv in &model.invariants {
            let owner = Claim::Invariant(family.0.clone(), p.reverse[&inv.fqn].clone());
            let at = match inv.trigger {
                CompiledInvTrigger::Always => "always",
                CompiledInvTrigger::FlowExit => "on_flow_exit",
                CompiledInvTrigger::Quiescence => "on_quiescence",
            };
            let mut first = None;
            for (&(ref key, source), &passed) in audit.occurrences.iter().zip(&audit.predicates) {
                if key != &inv.fqn {
                    continue;
                }
                let node = if at == "on_flow_exit" {
                    r.edges
                        .iter()
                        .find(|(s, _, _)| {
                            s.family.as_ref() == Some(family) && s.node == Some(source)
                        })
                        .unwrap()
                        .2
                } else {
                    source
                };
                let snapshot = &audit.nodes[&node].snapshot;
                let observed = passed.to_string();
                if !passed {
                    first.get_or_insert(node);
                }
                checks.push(format!(
                    r#"["{}","{at}",{node},{},{observed}]"#,
                    claim(&owner),
                    values(id, p, &audit.nodes[&node])
                ));
                if at == "on_flow_exit"
                    && audit
                        .hits
                        .iter()
                        .any(|h| h.node == node && h.obligation.is_some())
                {
                    checks.push(format!(
                        r#"["Safety({})","leak",{node},{}]"#,
                        family.0.name(),
                        active(p, snapshot, 0)
                    ));
                }
            }
            if at == "always" {
                fields.insert("mutants", p.vacuity.len().to_string());
                fields.insert(
                    "first_failure",
                    first.map_or_else(|| "null".into(), |i| i.to_string()),
                );
            }
            if id.contains("last_") {
                let (n, h) = tree(&inv.pred);
                fields.insert("allocated", n.to_string());
                fields.insert("nodes", n.to_string());
                fields.insert("height", h.to_string());
                fields.insert("matched", first.is_none().to_string());
            }
            if matches!(
                id,
                "properties.open"
                    | "properties.done"
                    | "properties.list"
                    | "properties.list_miss"
                    | "properties.wildcard"
                    | "properties.cross_machine"
                    | "properties.counter_only"
                    | "properties.ordered"
                    | "properties.reversed"
            ) {
                let Test::Table { columns, .. } = &p
                    .input
                    .lowered
                    .predicates
                    .iter()
                    .find(|v| &v.owner == p.reverse[&inv.fqn])
                    .unwrap()
                    .test
                else {
                    unreachable!()
                };
                fields.insert(
                    "columns",
                    array(columns.iter().map(|d| {
                        let is_counter = d.kind() == crate::candidate::identity::Kind::Counter;
                        let m = if is_counter {
                            d.parent().unwrap()
                        } else {
                            d.clone()
                        };
                        let slot = model
                            .machines
                            .iter()
                            .position(|v| p.reverse[&v.fqn] == &m)
                            .unwrap();
                        if is_counter {
                            let i = model.machines[slot]
                                .counters
                                .iter()
                                .position(|v| v.name == d.name())
                                .unwrap();
                            format!(r#"["{}","{}",{slot},{i}]"#, name(&m), d.name())
                        } else {
                            format!(r#"["{}","state",{slot}]"#, name(&m))
                        }
                    })),
                );
            }
        }
        for (f, node, key, [a, b, any, local]) in &r.rechecks {
            if family != f {
                continue;
            }
            let s = &audit.nodes[node].snapshot;
            if !s.actor_obligations.contains_key(&1) {
                continue;
            }
            let has = |actor| {
                s.actor_obligations
                    .get(&actor)
                    .is_some_and(|v| v.contains(key))
            };
            assert_eq!((*a, *b), (has(0), has(1)));
            fields.insert(
                "predicate_recheck",
                format!(
                    r#"[{node},0,"{}",{},{},{any},{local}]"#,
                    name(p.reverse[key]),
                    active(p, s, 0),
                    active(p, s, 1)
                ),
            );
            break;
        }
    }
    if id.contains("last_") || id.ends_with("first_excess") {
        let (c, o) = p.outcomes.first_key_value().unwrap();
        fields.insert("trigger", q(&format!("{:?}", o.trigger).to_lowercase()));
        fields.insert("vacuity", r.vacuous.contains(c).to_string());
        if let Some(Reason::ProofBudget("formula_nodes", n, _)) = o.reasons.iter().next() {
            fields.insert("nodes", n.to_string());
            let preds = r
                .runs
                .values()
                .flat_map(|run| &run.admission.as_ref().unwrap().invariants)
                .map(|inv| tree(&inv.pred))
                .collect::<Vec<_>>();
            fields.insert(
                "allocated",
                preds.iter().map(|(n, _)| n).sum::<usize>().to_string(),
            );
            fields.insert(
                "height",
                preds
                    .iter()
                    .map(|(_, h)| *h)
                    .max()
                    .unwrap_or_default()
                    .to_string(),
            );
            fields.insert("matched", "null".into());
        }
    }
}
use crate::candidate::operational::values::{Eval, World, enumerate};
fn truth(result: &Result<bool, Reason>) -> String {
    result
        .as_ref()
        .map_or_else(|_| "null".into(), ToString::to_string)
}
#[expect(
    clippy::too_many_lines,
    reason = "Keep related checked observations together for review"
)]
fn contracts(
    id: &str,
    p: &Assessment<'_>,
    r: &Report,
    fields: &mut Fields,
    checks: &mut Vec<String>,
) {
    let files = File::all(&p.input.graph.catalog);
    let mut ctx = Context::new(
        Index::new(&p.input.graph.source, &files),
        &p.input.lowered.expansion,
    );
    ctx.declarations
        .primary
        .clone_from(&p.input.lowered.primary);
    if matches!(
        id,
        "paths.overlap" | "paths.unanswered" | "parity.least" | "parity.unique"
    ) {
        fields.insert(
            "queries",
            array(
                r.solver
                    .scripts()
                    .zip(r.solver.statuses())
                    .map(|(script, reply)| array([q(&script), q(reply)])),
            ),
        );
    }
    if id.starts_with("parity.") {
        let hit = r
            .checks
            .iter()
            .find(|(owner, ..)| matches!(owner, Claim::Realizability(_)));
        let mut assignment = None;
        if let Some((c, _, _, inputs, out)) = hit {
            let mut values = inputs.values().map(val).collect::<Vec<_>>();
            if let Some(Value::Record(row)) = out {
                values.extend(row.values().map(val));
            }
            assignment = Some(array(values));
            if inputs.contains_key("x") {
                let d = &ctx.declarations.ports[c.operation()];
                let body = d.body.body.as_ref().unwrap();
                let eval = Eval {
                    input: inputs,
                    world: &World::default(),
                    machines: &Tuple::new(),
                    result: out.as_ref(),
                };
                let pre = eval.holds(body.requires.as_ref()).unwrap();
                let (_, domain) = domains::signature(&ctx, c.operation()).unwrap();
                let legal = enumerate(&domain).unwrap().into_iter().find(|v| {
                    Eval {
                        result: Some(v),
                        ..eval
                    }
                    .holds(body.ensures.as_ref())
                    .unwrap()
                });
                assert_eq!(legal.as_ref(), out.as_ref());
                checks.push(format!(
                    r#"["{}",{},{pre},{},"all_channels"]"#,
                    claim(c),
                    val(&inputs["x"]),
                    out.as_ref().map_or_else(|| "null".into(), val)
                ));
            }
        }
        fields.insert("assignment", assignment.unwrap_or_else(|| "null".into()));
        if matches!(id, "parity.least" | "parity.unique") {
            fields.insert("rechecked", hit.is_some().to_string());
        }
    }
    for (c, o) in &p.outcomes {
        match c {
            Claim::Invariant(entry, d) => {
                for ((f, _), run) in &r.runs {
                    if f != entry {
                        continue;
                    }
                    let nodes = run
                        .audit
                        .occurrences
                        .iter()
                        .filter(|(k, _)| p.reverse[k] == d)
                        .map(|(_, n)| *n)
                        .collect::<Vec<_>>();
                    if nodes.is_empty() {
                        continue;
                    }
                    let observed = if id == "coverage.peer" {
                        format!(r#""on_quiescence",{}"#, nodes[0])
                    } else if id.starts_with("coverage.") {
                        format!(
                            r#""always",{nodes:?},"{}""#,
                            run.admission.as_ref().unwrap().machines[0].states
                                [usize::from(run.audit.nodes[&nodes[0]].machines[0][0])]
                            .trim_matches('\'')
                        )
                    } else {
                        format!(r#""always",{nodes:?}"#)
                    };
                    checks.push(format!(
                        r#"["{}",{observed},{}]"#,
                        claim(c),
                        run.audit
                            .occurrences
                            .iter()
                            .zip(&run.audit.predicates)
                            .filter(|((k, _), _)| p.reverse[k] == d)
                            .all(|(_, v)| *v)
                    ));
                }
            }
            Claim::Escalation(_) if id.starts_with("coverage.escalation_") => {
                fields.insert(
                    "runtime",
                    o.witnesses
                        .iter()
                        .find_map(|w| w.runtime)
                        .map_or_else(|| "null".into(), |n| n.to_string()),
                );
            }
            _ => {}
        }
    }
    if id.starts_with("bounds.observers_") {
        fields.insert(
            "machine_slots",
            array(
                r.runs
                    .values()
                    .flat_map(|run| run.admission.as_ref().unwrap().machines.iter())
                    .map(|m| q(&name(p.reverse[&m.fqn]))),
            ),
        );
    }
    if id == "checkout.admitted_retry" {
        assert_eq!(r.calls.len(), 2);
        assert_eq!(r.calls[0].2, r.calls[1].2);
        for (site, _, args, valid) in &r.calls {
            let step = site.step.as_ref().unwrap();
            let c = &r.owners.calls[step];
            let (params, _) = domains::signature(&ctx, &p.input.facts.callees[step]).unwrap();
            let actual = array(params.iter().map(|(k, _)| val(&args[k])));
            let run = &r.runs[site.family.as_ref().unwrap()];
            let (_, ActorPc::Step(_), attempt, _) =
                run.audit.nodes[&site.node.unwrap()].actors[site.actor.unwrap()]
            else {
                panic!()
            };
            assert!(*valid);
            checks.push(format!(r#"["{}",{attempt},{actual},{valid}]"#, claim(c)));
        }
    }
    if id.starts_with("boundary.") || id.starts_with("coverage.") || id == "bounds.hit_before_cap" {
        for (s, _, args, valid) in &r.calls {
            let step = s.step.as_ref().unwrap();
            let c = &r.owners.calls[step];
            if !matches!(c, Claim::Call(_)) {
                continue;
            }
            let target = &p.input.facts.callees[step];
            let (params, _) = domains::signature(&ctx, target).unwrap();
            let (param, Domain::Int(lo, hi)) = &params[0] else {
                continue;
            };
            let v = val(&args[param]);
            if id.starts_with("boundary.call_") && id != "boundary.call_invariant" {
                let actor = s.actor.unwrap();
                let run = &r.runs[s.family.as_ref().unwrap()];
                let node = s.node.unwrap();
                let (_, ActorPc::Step(pc), attempt, _) = run.audit.nodes[&node].actors[actor]
                else {
                    unreachable!()
                };
                let continuations = r
                    .edges
                    .iter()
                    .filter(|(site, _, _)| {
                        site.family == s.family && site.node == s.node && site.actor == s.actor
                    })
                    .count();
                fields.insert("continuations", continuations.to_string());
                fields.insert(
                    "owner",
                    format!(
                        r#"["{}","{}","{}",{pc}]"#,
                        step.parent().unwrap().name(),
                        step.name(),
                        name(target)
                    ),
                );
                let outcome = if continuations == 0 { "stop" } else { "pass" };
                checks.push(format!(r#"[{node},{actor},"{}",{attempt},"{param}",{v},[{lo},{hi}],{valid},"{outcome}"]"#,step.name()));
            } else {
                let domain = if id.starts_with("boundary.") {
                    format!(",[{lo},{hi}]")
                } else {
                    String::new()
                };
                checks.push(format!(r#"["{}",{v}{domain},{valid}]"#, claim(c)));
            }
        }
    }
    for (c, _, what, _, v) in &r.checks {
        if id.starts_with("boundary.") && *what == "bad_return" && matches!(c, Claim::Return(..)) {
            let target = &p.input.facts.actors[c.operation()].target;
            let (_, Domain::Int(lo, hi)) = domains::signature(&ctx, target).unwrap() else {
                unreachable!()
            };
            let value = v.as_ref().unwrap();
            checks.push(format!(
                r#"["{}",{},[{lo},{hi}],{}]"#,
                claim(c),
                val(value),
                value.accepts(&Domain::Int(lo, hi))
            ));
        }
    }
    if id.starts_with("boundary.bool_") {
        for c in p.outcomes.keys().filter(|c| matches!(c, Claim::Safety(_))) {
            for (_, _, _, value, result) in r.conditions.iter().filter(|(site, kind, ..)| {
                *kind == "exit"
                    && site
                        .family
                        .as_ref()
                        .is_some_and(|(entry, _)| entry == c.operation())
            }) {
                checks.push(format!(
                    r#"["{}","return",{},{}]"#,
                    claim(c),
                    val(value.as_ref().unwrap()),
                    truth(result)
                ));
            }
        }
    }
    if id.starts_with("boundary.logic_") || id.starts_with("boundary.rethrow_") {
        for (s, _, _, _, ok) in r.conditions.iter().filter(|(_, kind, ..)| *kind == "exit") {
            let flow = &s.family.as_ref().unwrap().0;
            let port = ctx.declarations.ports[&p.input.facts.actors[flow].target].body;
            let arm = &port
                .body
                .as_ref()
                .unwrap()
                .returns
                .as_ref()
                .unwrap()
                .logic_err
                .as_ref()
                .unwrap()[0];
            let text = &p
                .input
                .graph
                .catalog
                .0
                .files
                .first_key_value()
                .unwrap()
                .1
                .text;
            let guard = &text[arm.span.start..arm.span.end];
            let offset = arm.span.start + guard.find("when ").unwrap() + 5;
            checks.push(format!(
                r#"["Safety({})","logic_err({})",[{offset},{}],{}]"#,
                flow.name(),
                arm.tag,
                arm.span.end,
                truth(ok)
            ));
        }
    }
    if matches!(
        id,
        "coverage.branch" | "coverage.disjoint" | "coverage.unknown_alias"
    ) {
        footprint(p, r, fields);
    }
    standalone(id, p, r, &ctx, checks);
    if id.starts_with("paths.") {
        path_checks(id, p, r, &ctx, fields, checks);
    }
    if id.starts_with("bounds.") {
        bounds_checks(id, p, r, fields, checks);
    }
}
fn standalone(
    id: &str,
    p: &Assessment<'_>,
    r: &Report,
    ctx: &Context<'_>,
    checks: &mut Vec<String>,
) {
    use faro_syntax::syntax::ast::{Expr, Literal};
    if !id.starts_with("boundary.bool_")
        && !id.starts_with("parity.")
        && id != "coverage.precedence"
    {
        return;
    }
    for c in p.outcomes.keys() {
        let Claim::Realizability(d) = c else { continue };
        let port = ctx.declarations.ports[d].body;
        let body = port.body.as_ref().unwrap();
        let (params, domain) = domains::signature(ctx, d).unwrap();
        if !params.is_empty() {
            continue;
        }
        let events = |key| {
            r.conditions
                .iter()
                .filter(move |(s, k, ..)| s.subject.as_ref() == Some(d) && *k == key)
        };
        let (values, pass): (Vec<_>, Vec<_>) = events("standalone_ensures")
            .map(|(_, _, _, v, b)| (v.as_ref().unwrap().clone(), b.clone()))
            .unzip();
        if id.starts_with("boundary.") {
            for (v, b) in values.iter().zip(&pass) {
                checks.push(format!(r#"["{}","ok",{},{}]"#, claim(c), val(v), truth(b)));
            }
        } else if id == "coverage.precedence" {
            checks.push(format!(
                r#"["{}",{},{}]"#,
                name(d),
                array(values.iter().map(val)),
                array(pass.iter().map(truth))
            ));
        } else if r.checks.iter().any(|(owner, ..)| owner == c) {
            let Some(Expr::Binary { right, .. }) = &body.ensures else {
                unreachable!()
            };
            let Expr::Literal(Literal::Int(expected)) = right.as_ref() else {
                unreachable!()
            };
            let mut enabled = false;
            let mut legal = "null".to_owned();
            for (site, _, _, _, guard) in events("standalone_channel") {
                if *guard != Ok(true) {
                    continue;
                }
                match site.channel.as_ref().unwrap() {
                    Channel::Ok => enabled = true,
                    Channel::Logic(tag) | Channel::Environment(tag) => {
                        legal = q(tag.trim_matches('\''));
                    }
                }
            }
            checks.push(format!(
                r#"["{}",[],{},{expected},{enabled},{},{legal}]"#,
                claim(c),
                // This column is the declared success domain, including
                // values excluded by a false guard.
                array(enumerate(&domain).unwrap().iter().map(val)),
                pass.contains(&Ok(true))
            ));
        }
    }
}
fn bounds_checks(
    id: &str,
    p: &Assessment<'_>,
    r: &Report,
    fields: &mut Fields,
    checks: &mut Vec<String>,
) {
    use crate::check::e3::model::CompiledTransitionKind;
    for run in r.runs.values() {
        let model = run.admission.as_ref().unwrap();
        let nodes = &run.audit.nodes;
        if id.starts_with("bounds.delta_") {
            let m = &model.machines[0];
            let CompiledTransitionKind::Normal { deltas, .. } = &m.transitions[0].kind else {
                unreachable!()
            };
            for &(i, delta) in deltas {
                checks.push(format!(
                    r#"["{}.{}",{},{delta},{}]"#,
                    name(p.reverse[&m.fqn]),
                    m.counters[i].name,
                    nodes[&0].counters[0][0][i],
                    nodes[&1].counters[0][0][i]
                ));
            }
        }
        if id == "bounds.max_attempts_255" {
            let last = r.edges.iter().map(|(_, a, _)| *a).max().unwrap();
            let retries = r
                .edges
                .iter()
                .filter(|(site, _, n)| {
                    matches!(site.channel, Some(Channel::Environment(_)))
                        && matches!(nodes[n].actors[0].1, ActorPc::Step(_))
                })
                .count();
            let exhausted = r
                .edges
                .iter()
                .filter(|(site, _, n)| {
                    matches!(site.channel, Some(Channel::Environment(_)))
                        && matches!(nodes[n].actors[0].1, ActorPc::Done(_))
                })
                .count();
            checks.push(format!("[{last},{retries},{exhausted}]"));
        }
        if id == "bounds.retry_loop" {
            let keys = array(nodes.values().map(|node| match node.actors[0].1 {
                ActorPc::Step(i) => format!(
                    r#"["{}",{}]"#,
                    model.flows[0].steps[usize::from(i)].name,
                    node.actors[0].2
                ),
                ActorPc::Done(ExitKind::Ok) => r#"["ok",0]"#.into(),
                ActorPc::Done(_) => unreachable!(),
            }));
            fields.insert("keys", keys);
            let duplicates = run
                .audit
                .merges
                .iter()
                .map(|(_, _, dest)| *dest)
                .collect::<Vec<_>>();
            fields.insert("duplicates", format!("{duplicates:?}"));
            fields.insert("termination", "null".into());
        }
    }
}
fn range(mut items: Vec<i64>) -> String {
    items.sort_unstable();
    items.dedup();
    match items.as_slice() {
        [] => "null".into(),
        [n] => n.to_string(),
        [lo, .., hi] => {
            assert!(items.windows(2).all(|a| a[0] + 1 == a[1]));
            format!("[{lo},{hi}]")
        }
    }
}
fn interval_branches(
    c: &Claim,
    report: &Report,
    ctx: &Context<'_>,
    unresolved: bool,
) -> Vec<String> {
    let mut prefix = vec![];
    for (s, _, dest) in &report.edges {
        if s.node != Some(0) {
            continue;
        }
        let f = s.family.as_ref().unwrap();
        let actor = s.actor.unwrap();
        let run = &report.runs[f];
        let label = match run.audit.nodes[dest].actors[actor].1 {
            ActorPc::Step(pc) => {
                &run.admission.as_ref().unwrap().flows[0].steps[usize::from(pc)].name
            }
            ActorPc::Done(_) => "ok",
        };
        if unresolved {
            let span = s.mark.location.span;
            let flow = c.operation().parent().unwrap();
            let tokens = &ctx.declarations.entries[&flow].file.doc.source.tokens;
            let predicate = tokens
                .iter()
                .filter(|t| t.span.start >= span.start && t.span.end <= span.end)
                .map(|t| t.text.as_str())
                .collect::<String>()
                .replace("input.", "")
                .replace(char::is_whitespace, "");
            let rendered = if s.guard.as_ref() == Some(&s.mark) {
                predicate.replace("==", "=")
            } else {
                predicate.replace("==", "!=")
            };
            prefix.push(format!(
                r#"[{},{actor},{},"{label}"]"#,
                s.node.unwrap(),
                q(&rendered)
            ));
            continue;
        }
        let worlds = &report.states[&(f.clone(), *dest)][actor];
        let xs = if worlds.is_empty() {
            report
                .conditions
                .iter()
                .filter(|(site, kind, _, _, ok)| {
                    site.family == s.family
                        && site.node == s.node
                        && site.actor == s.actor
                        && *kind == "exit"
                        && *ok == Ok(true)
                })
                .map(|(_, _, t, _, _)| &t["x"])
                .collect::<Vec<_>>()
        } else {
            worlds.iter().map(|w| &w.inputs["x"]).collect()
        };
        let xs = range(
            xs.iter()
                .map(|v| match v {
                    Value::Int(i) => *i,
                    _ => unreachable!(),
                })
                .collect(),
        );
        prefix.push(format!(r#"[0,{actor},{xs},"{label}"]"#));
    }
    prefix
}
fn interval(
    id: &str,
    proof: &Assessment<'_>,
    report: &Report,
    ctx: &Context<'_>,
    fields: &mut Fields,
    checks: &mut Vec<String>,
) {
    let c = proof
        .outcomes
        .keys()
        .find(|c| matches!(c, Claim::Call(_)))
        .unwrap();
    let target = &proof.input.facts.callees[c.operation()];
    let (params, _) = domains::signature(ctx, target).unwrap();
    let Domain::Int(lo, hi) = params[0].1 else {
        unreachable!()
    };
    let relational = matches!(id, "paths.overlap" | "paths.unanswered");
    let unresolved = report
        .unresolved
        .iter()
        .find(|(site, _, _)| site.step.as_ref() == Some(c.operation()));
    let mut prefix = vec![];
    let mut reached = vec![];
    let mut failed = vec![];
    let mut passed = vec![];
    let mut source = None;
    for (s, input, _, valid) in &report.calls {
        if s.step.as_ref() != Some(c.operation()) {
            continue;
        }
        let Value::Int(x) = input["x"] else {
            unreachable!()
        };
        source = s.node;
        reached.push(x);
        if *valid {
            passed.push(x);
        } else {
            failed.push(x);
        }
    }
    let bad = range(failed);
    prefix.extend(interval_branches(c, report, ctx, unresolved.is_some()));
    let bounds = if let Some((site, name, (a, b))) = unresolved {
        prefix.push(format!(
            r#"[{},{},{},"undetermined"]"#,
            site.node.unwrap(),
            site.actor.unwrap(),
            q(name)
        ));
        format!("[{a},{b}]")
    } else {
        range(reached)
    };
    if let Some(node) = source {
        if bad != "null" {
            prefix.push(format!(r#"[{node},0,{bad},"fail"]"#));
        }
        if !passed.is_empty() {
            prefix.push(format!(r#"[{node},0,{},"pass"]"#, range(passed)));
        }
    }
    fields.insert("prefix_values", array(prefix));
    let guard = if relational {
        fields.insert("witness", bad.clone());
        String::new()
    } else {
        let flow = c.operation().parent().unwrap();
        let decl = &ctx.declarations.entries[&flow];
        let node = crate::candidate::calls::flow_nodes(decl.file, decl.node)
            .first_key_value()
            .unwrap()
            .1
            .to_owned();
        let tokens = decl.file.tokens(node);
        let start = tokens.iter().find(|t| t.text == "if").unwrap().span.start;
        let end = tokens.last().unwrap().span.end;
        format!("[{start},{end}],")
    };
    checks.push(format!(
        r#"["{}",{guard}{},[{lo},{hi}],{bad}]"#,
        claim(c),
        bounds
    ));
}
#[expect(
    clippy::too_many_lines,
    reason = "Keep related checked observations together for review"
)]
fn path_checks(
    id: &str,
    p: &Assessment<'_>,
    r: &Report,
    ctx: &Context<'_>,
    fields: &mut Fields,
    checks: &mut Vec<String>,
) {
    if matches!(
        id,
        "paths.overlap"
            | "paths.unanswered"
            | "paths.bad"
            | "paths.safe"
            | "paths.else"
            | "paths.ordered"
            | "paths.unreachable"
    ) {
        interval(id, p, r, ctx, fields, checks);
        return;
    }
    if id.starts_with("paths.write_") {
        for key in ["ok", "logic", "env"] {
            let enabled = r.conditions.iter().any(|(s, k, _, _, result)| {
                *k == "channel"
                    && *result == Ok(true)
                    && matches!(
                        (&s.channel, key),
                        (Some(Channel::Ok), "ok")
                            | (Some(Channel::Logic(_)), "logic")
                            | (Some(Channel::Environment(_)), "env")
                    )
            });
            checks.push(format!(r#"["{key}",{enabled}]"#));
        }
    }
    if id.starts_with("paths.state_") {
        for (site, _, _, valid) in &r.calls {
            if site.step.as_ref().unwrap().name() != "s" {
                continue;
            }
            let run = &r.runs[site.family.as_ref().unwrap()];
            let node = &run.audit.nodes[&site.node.unwrap()];
            let state = run.admission.as_ref().unwrap().machines[0].states
                [usize::from(node.machines[0][0])]
            .trim_matches('\'');
            let present = |ok| {
                r.edges.iter().any(|(s, _, _)| {
                    s.family == site.family
                        && s.node == site.node
                        && s.actor == site.actor
                        && (s.channel == Some(Channel::Ok)) == ok
                })
            };
            checks.push(format!(
                r#"[{},0,"s","{state}",{valid},{},{}]"#,
                site.actor.unwrap(),
                present(true),
                present(false)
            ));
        }
    }
    if id.starts_with("paths.history_") || id == "paths.present_none" {
        for (s, _, _, _, ok) in r.conditions.iter().filter(|(_, kind, ..)| *kind == "guard") {
            let actor = s.actor.unwrap();
            let family = s.family.as_ref().unwrap();
            let (key, value) = if id == "paths.present_none" {
                let (_, _, dest) = r.edges.iter().find(|(e, ..)| e.node == s.node).unwrap();
                let world = &r.states[&(family.clone(), *dest)][actor][0];
                ("x", &world.locals["x"])
            } else {
                let world = &r.states[&(family.clone(), s.node.unwrap())][actor][0];
                ("p", &world.history["p"])
            };
            let value = match value {
                Value::None => "None",
                Value::Tag(v) => v.trim_matches('\''),
                Value::Skipped => "skipped",
                _ => unreachable!(),
            };
            checks.push(format!(r#"[{actor},"{key}","{value}",{}]"#, truth(ok)));
        }
    }
    if id.starts_with("paths.stale_") {
        let mut seen = 0;
        for (s, _, dest) in &r.edges {
            let actor = s.actor.unwrap();
            let family = s.family.as_ref().unwrap();
            let world = &r.states[&(family.clone(), *dest)][actor][0];
            if s.step.as_ref().unwrap().name() == "p" && s.channel == Some(Channel::Ok) {
                seen += 1;
                checks.push(format!(
                    r#"[{actor},"p",{seen},{}]"#,
                    val(&world.locals["x"])
                ));
            }
            if r.omissions
                .iter()
                .any(|(_, site, _)| site.node == Some(*dest))
            {
                let path = if matches!(s.channel, Some(Channel::Logic(_))) {
                    "failed"
                } else {
                    "skipped"
                };
                seen += 1;
                let available = world.locals.contains_key("x");
                fields.insert(
                    "inferred_none",
                    (world.locals.get("x") == Some(&Value::None)).to_string(),
                );
                checks.push(format!(
                    r#"[{actor},"p",{seen},"{path}","{}"]"#,
                    if available {
                        "available"
                    } else {
                        "unavailable"
                    }
                ));
            }
        }
    }
    if matches!(
        id,
        "paths.retry_exhaustion" | "paths.transaction" | "paths.late_return"
    ) {
        for (site, _, _, v, _) in r.conditions.iter().filter(|(_, k, ..)| *k == "exit") {
            let flow = &site.family.as_ref().unwrap().0;
            let c = &r.owners.returns[&(flow.clone(), site.mark.location.span.start)];
            let value = val(v.as_ref().unwrap());
            let (edge, attempt, dest) = r
                .edges
                .iter()
                .find(|(s, ..)| {
                    s.family == site.family
                        && s.actor == site.actor
                        && s.node == site.node
                        && s.channel == site.channel
                })
                .unwrap();
            let label = match &edge.channel {
                Some(Channel::Environment(t)) => t.trim_matches('\''),
                Some(Channel::Ok) => "ok",
                _ => unreachable!(),
            };
            let detail = match id {
                "paths.late_return" => format!("{},{value}", site.node == Some(0)),
                "paths.transaction" if label == "ok" => format!(r#""commit",{value}"#),
                "paths.transaction" => {
                    let world = &r.states[&(edge.family.clone().unwrap(), *dest)][0];
                    let v = if world.iter().all(|w| !w.locals.contains_key("v")) {
                        "unavailable"
                    } else {
                        "available"
                    };
                    format!(r#""rollback",{value},"v {v}""#)
                }
                _ => format!(r#"{attempt},"{label}",{value}"#),
            };
            checks.push(format!(r#"["{}",{detail}]"#, claim(c)));
        }
        if id == "paths.retry_exhaustion" {
            checks.sort();
        }
    }
}
fn footprint(p: &Assessment<'_>, r: &Report, fields: &mut Fields) {
    let [impact] = r.footprints.as_slice() else {
        panic!("expected one omitted transition")
    };
    let site = &impact.site;
    let run = &r.runs[site.family.as_ref().unwrap()];
    let model = run.admission.as_ref().unwrap();
    let Channel::Logic(tag) = site.channel.as_ref().unwrap() else {
        unreachable!()
    };
    let step = site.step.as_ref().unwrap();
    let mut data = Fields::from([
        ("pc", q(step.name())),
        ("actor", site.actor.unwrap().to_string()),
        ("channel", q(tag.trim_matches('\''))),
        ("reads", array(impact.reads.iter().map(|d| q(&name(d))))),
        (
            "writes",
            array(
                impact
                    .writes
                    .iter()
                    .map(|i| q(&name(p.reverse[&model.schemas[*i].fqn]))),
            ),
        ),
    ]);
    let alias = match impact.observers.as_slice() {
        [] => "none",
        [(i, schema, intersects)] => {
            data.insert(
                "observer",
                array([
                    q(&name(p.reverse[&model.schemas[*schema].fqn])),
                    q(&format!(
                        "{}.state",
                        name(p.reverse[&model.machines[*i].fqn])
                    )),
                ]),
            );
            if *intersects { "unknown" } else { "disjoint" }
        }
        _ => panic!("expected a single schema observer"),
    };
    data.insert("alias", q(alias));
    fields.insert("footprint", object(&data));
    fields.insert(
        "quiescent",
        run.audit.nodes.values().any(|v| v.quiescent).to_string(),
    );
    fields.insert(
        "deadlock",
        r.results
            .values()
            .flat_map(|o| &o.witnesses)
            .any(|w| w.code.contains("DEADLOCK"))
            .to_string(),
    );
}
#[expect(
    clippy::too_many_lines,
    reason = "Keep related checked observations together for review"
)]
fn crossed(id: &str, src: &str, request: &str, analysis: &Analysis, revision: &str) {
    let input = analysis.result.as_ref().unwrap();
    let mut raw = revision.to_string();
    let mut histories = BTreeMap::new();
    let mut violations = vec![];
    let mut passed = vec![];
    let mut canonical = BTreeMap::new();
    let mut prefix = vec![];
    let mut sorted = false;
    let request_json = parse_json(request).unwrap();
    let rows = |k| request_json.get(k).unwrap().as_array().unwrap();
    let mut seeds = rows("insert").iter().map(|plan| {
        let first = plan.as_array().unwrap()[0].as_str() == Some("s");
        let flags = rows("b")[usize::from(!first)].as_array().unwrap();
        rows("x")
            .iter()
            .zip(flags)
            .map(|(x, b)| {
                Tuple::from([
                    ("x".into(), Value::Int(x.as_i64().unwrap())),
                    ("b".into(), Value::Bool(b.as_bool().unwrap())),
                ])
            })
            .collect::<Vec<_>>()
    });
    let controls = Inputs {
        seed: seeds.next(),
        additional_seeds: seeds.collect(),
        ..Inputs::default()
    };
    let before = Activity::now();
    let assessment = analysis
        .assess_with(
            &Scope::Full,
            &ClaimRequest::All,
            ProofOptions::default(),
            Capability::Operational,
            controls,
        )
        .unwrap();
    assert_eq!(before.elapsed().searches, 1);
    let proof = &assessment.raw;
    let report = proof.operational.as_ref().unwrap();
    write!(
        raw,
        " {:?} {:?} {report:?} {:?}",
        proof.outcomes,
        proof.warnings,
        before.elapsed()
    )
    .unwrap();
    assert_eq!(report.runs.len(), 1);
    let (family, run) = report.runs.first_key_value().unwrap();
    let model = run.admission.as_ref().unwrap();
    assert_eq!(run.audit.roots.len(), 2);
    assert_eq!(report.ledgers[&family.0].duplicate_roots, 1);
    assert!(report.hit_sites.iter().all(|(s, _)| s.actor == Some(0)));
    assert!(
        report
            .calls
            .iter()
            .all(|(s, _, _, ok)| *ok || s.actor == Some(0))
    );
    let keys = run
        .audit
        .nodes
        .iter()
        .filter(|(_, visit)| {
            let check = |actor: &(u8, ActorPc, u8, u8)| match actor.1 {
                ActorPc::Step(pc) => {
                    model.flows[usize::from(actor.0)].steps[usize::from(pc)].name == "s"
                }
                ActorPc::Done(_) => false,
            };
            visit.visited
                && visit.depth == 2
                && visit.actors.iter().any(|a| matches!(a.1, ActorPc::Done(_)))
                && visit.actors.iter().any(check)
        })
        .map(|(n, _)| *n)
        .collect::<Vec<_>>();
    assert_eq!(keys.len(), 2);
    // Opposite schedules must find the same key in the actual visited table.
    // Count the requested repeat and verify the other pairing merges too.
    let merges = |node| {
        run.audit
            .merges
            .iter()
            .filter(|(_, _, dest)| *dest == node)
            .count()
    };
    let duplicates = merges(keys[0]);
    assert_eq!(merges(keys[1]), 1);
    for (index, root) in run.audit.roots.iter().enumerate() {
        let seed = report.states[&(family.clone(), *root)]
            .iter()
            .map(|space| {
                assert_eq!(space.len(), 1);
                &space[0].inputs
            })
            .collect::<Vec<_>>();
        let first = seed[0]["b"] == Value::Bool(true);
        assert_eq!(seed[0]["x"], Value::Int(0));
        assert_eq!(seed[1]["x"], Value::Int(1));
        assert_eq!(seed[1]["b"], Value::Bool(!first));
        assert_eq!(
            first,
            rows("insert")[index].as_array().unwrap()[0].as_str() == Some("s")
        );
        let mut node = *root;
        let mut path = vec![];
        for (actor, arguments) in seed.iter().enumerate() {
            let (site, attempt, to) = report
                .edges
                .iter()
                .find(|(site, ..)| site.node == Some(node) && site.actor == Some(actor))
                .unwrap();
            assert_eq!(site.channel, Some(Channel::Ok));
            let step = site.step.as_ref().unwrap().name();
            let target = match run.audit.nodes[to].actors[actor].1 {
                ActorPc::Step(pc) => model.flows[0].steps[usize::from(pc)].name.as_str(),
                ActorPc::Done(ExitKind::Ok) => "ok",
                ActorPc::Done(_) => unreachable!(),
            };
            let position = run.audit.nodes[&node].depth;
            assert_eq!(run.audit.nodes[to].parent.as_ref().unwrap().0, node);
            path.push(format!(
                r#"[{position},{actor},"{step}",{attempt},"ok","{target}"]"#
            ));
            if first && prefix.len() < 2 {
                prefix.push(format!(r#"[{actor},"{step}",{}]"#, val(&arguments["b"])));
            }
            node = *to;
        }
        let reached = &run.audit.nodes[&node];
        let pc = reached
            .actors
            .iter()
            .map(|(slot, pc, ..)| match pc {
                ActorPc::Step(i) => model.flows[usize::from(*slot)].steps[usize::from(*i)]
                    .name
                    .as_str(),
                ActorPc::Done(_) => "done",
            })
            .collect::<Vec<_>>();
        sorted |= pc[usize::from(!first)] != "s";
        assert_eq!(keys[index], node);
        assert_eq!(reached.root, *root);
        assert_eq!(
            pc,
            if first {
                vec!["s", "done"]
            } else {
                vec!["done", "s"]
            }
        );
        canonical.insert(!first, format!("{pc:?}"));
        let (site, args, formal, valid) = report
            .calls
            .iter()
            .find(|(site, ..)| site.node == Some(node))
            .unwrap();
        let actor = site.actor.unwrap();
        assert_eq!(actor, usize::from(!first));
        assert_eq!(*valid, actor == 1);
        let step = site.step.as_ref().unwrap();
        let c = &report.owners.calls[step];
        let value = val(&args["x"]);
        let files = File::all(&input.graph.catalog);
        let ctx = Context::new(
            Index::new(&input.graph.source, &files),
            &input.lowered.expansion,
        );
        let (params, _) = domains::signature(&ctx, &input.facts.callees[step]).unwrap();
        let Domain::Int(lo, hi) = params[0].1 else {
            unreachable!()
        };
        let check = format!(
            r#"[{actor},"{}",{},{},[{lo},{hi}],{valid}]"#,
            step.name(),
            reached.actors[actor].2,
            array(formal.values().map(val))
        );
        let continuation = array(
            report
                .edges
                .iter()
                .filter(|(site, ..)| site.node == Some(node))
                .map(|(site, attempt, dest)| {
                    assert_eq!(site.channel, Some(Channel::Ok));
                    assert!(matches!(
                        run.audit.nodes[dest].actors[actor].1,
                        ActorPc::Done(ExitKind::Ok)
                    ));
                    format!(
                        r#"[{},{actor},"{}",{attempt},"ok","ok"]"#,
                        path.len(),
                        site.step.as_ref().unwrap().name()
                    )
                }),
        );
        let seed = array(seed.iter().map(|t| array([val(&t["x"]), val(&t["b"])])));
        histories.insert(!first,format!(r#"{{"seed":{seed},"trace":{},"pc":{pc:?},"checked":{check},"continuation":{continuation}}}"#,array(path)));
        if *valid {
            passed.push(format!(
                r#"["{}",{actor},{value},"{}"]"#,
                claim(c),
                step.name()
            ));
        } else {
            let (_, index) = report
                .hit_sites
                .iter()
                .find(|(s, _)| {
                    s.node == Some(node) && s.actor == Some(actor) && s.step == site.step
                })
                .unwrap();
            let w = &proof.outcomes[c].witnesses[*index];
            assert_eq!(w.runtime, Some(node));
            assert_eq!(w.code, "E_REQUIRES_VIOLATED");
            violations.push(format!(
                r#"["{}","{}",{actor},{value},"{}",{}]"#,
                claim(c),
                w.code,
                step.name(),
                span(&w.primary.location)
            ));
        }
    }
    assert_eq!((violations.len(), passed.len()), (1, 1));
    let actor_policy = &input.facts.actors[&family.0];
    let policy = input.effective.get(&family.0);
    let crash = actor_policy
        .decisions
        .iter()
        .find(|d| d.field == "crash_model")
        .unwrap();
    let settings = format!(
        r#"[{},{},"{}","{}"]"#,
        policy.number("max_actors").unwrap(),
        array(actor_policy.active.iter().map(|v| q(v.name()))),
        crash.used,
        policy.word("liveness").unwrap()
    );
    let direction = vec![name(&family.0), name(&family.1)];
    assert_eq!((keys.len(), duplicates), (2, 1));
    let result = Fields::from([
        ("canonical", array(canonical.into_values())),
        ("duplicates", duplicates.to_string()),
        ("keys", keys.len().to_string()),
        ("violations", array(violations)),
        ("passed", array(passed)),
        ("histories", array(histories.into_values())),
        ("prefix", array(prefix)),
        ("actor_sort", sorted.to_string()),
        ("settings", settings),
        ("direction", format!("{direction:?}")),
    ]);
    emit(id, src, request, &object(&result), &raw);
}
