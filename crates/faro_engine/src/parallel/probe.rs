//! Release-only paired measurements and ordinary collector regressions.
mod work;
use super::observer::{self, Record, Sample};
use crate::{
    catalog::Catalog,
    check::{
        e2_smt::SmtResult,
        e3::{self, ProofOptions, VerdictStatus, model::FlowModel},
    },
    query::{
        WorkbenchSession,
        what_if::{
            CheckRepairsMode, WhatIfRequest, WhatIfResult, discover_bench_targets,
            lift_catalog_assumptions,
        },
    },
};
use std::{
    path::Path,
    sync::{Arc, atomic::Ordering::Relaxed},
    time::Instant,
};

fn three(catalog: &Catalog) -> WhatIfRequest {
    WhatIfRequest {
        variants: discover_bench_targets(catalog).parallel_variants,
        ..WhatIfRequest::default()
    }
}

fn detector_fixture() -> Catalog {
    Catalog::from_sources(
        "probe",
        &[(
            "app/probe.faro",
            r"faro 0.2
namespace App::Probe

component svc {
  pub port check(x: Int(0..10)) {
    returns { ok: Int(0..10) }
    ensures: result == input.x
  }
}

pub flow run for svc.check {
    steps {
        s1: let _ = svc.check(input.x)
    }
}
",
        )],
    )
}

fn validate_primaries(
    records: &[Arc<Record>],
    req: &WhatIfRequest,
    result: &WhatIfResult,
    baseline: bool,
    acme: bool,
) -> Result<(), &'static str> {
    if records.len() != req.variants.len() + usize::from(baseline)
        || records.iter().filter(|r| r.key.role == "baseline").count() != usize::from(baseline)
    {
        return Err("proof count");
    }
    if result.variants.len() != req.variants.len()
        || result.stale_base.is_some()
        || result.budget_error
        || result.catalog_load_error.is_some()
    {
        return Err("response");
    }
    for (i, (name, ops)) in req.variants.iter().enumerate() {
        let r = records
            .iter()
            .find(|r| r.key.name == *name && r.key.role == "primary")
            .ok_or("missing primary")?;
        let v = &result.variants[i];
        if r.key.index != i
            || r.key.ops != *ops
            || v.effective_ops != *ops
            || v.name != *name
            || r.digest != v.digest_after
            || !v.patch_errors.is_empty()
        {
            return Err("identity");
        }
        let total = r
            .flows()
            .iter()
            .map(|s| s.result.get().unwrap().0)
            .sum::<usize>();
        if total == 0
            || total != v.states_explored
            || acme && (r.flows().len() != 7 || total != 11_795)
        {
            return Err("states");
        }
    }
    Ok(())
}

#[test]
fn reject_intermediate_faults() {
    let cat = detector_fixture();
    assert!(crate::check_catalog(&cat).is_ok());
    let req = three(&cat);
    let mut session = WorkbenchSession::new(cat);
    let run = |s: &Arc<Sample>, session: &mut WorkbenchSession| {
        let _scope = s.enter("baseline");
        session.what_if(&req)
    };
    let expected = Sample::new(false);
    let mut expected = expected;
    Arc::get_mut(&mut expected).unwrap().save = true;
    let first = run(&expected, &mut session);
    let rows = expected.records();
    validate_primaries(&rows, &req, &first, true, false).unwrap();
    let live = rows[0].launched.unwrap();
    for row in &rows {
        row.validate(live).unwrap();
        assert_eq!(row.raw.lock().unwrap().len(), 1);
    }
    let mut middle = Sample::new(false);
    Arc::get_mut(&mut middle).unwrap().replay = expected.replay.clone();
    let replayed = run(&middle, &mut session);
    assert_eq!(format!("{first:?}"), format!("{replayed:?}"));
    assert_eq!(
        validate_primaries(&middle.records(), &req, &replayed, false, false),
        Err("proof count")
    );
    let mut missing = Sample::new(false);
    Arc::get_mut(&mut missing).unwrap().substitute = true;
    let _ = run(&missing, &mut session);
    let rows = missing.records();
    let sub = rows.iter().find(|r| r.key.name == "v2").unwrap();
    assert_eq!(sub.finished.get().unwrap().as_ref().unwrap().solver, "none");
    assert!(matches!(&sub.raw.lock().unwrap()[0].1,SmtResult::Unknown(s) if s=="no_solver"));
    assert_eq!(
        sub.validate(true),
        Err(if live { "backend" } else { "launch" })
    );
    let last = Sample::new(false);
    let result = run(&last, &mut session);
    let mut rows = last.records();
    validate_primaries(&rows, &req, &result, false, false).unwrap();
    assert_eq!(first.rendered, result.rendered);
    for row in &rows {
        row.validate(live).unwrap();
    }
    drop(last);
    let row = Arc::get_mut(&mut rows[0]).unwrap();
    let slot = &mut row.flows.get_mut().unwrap()[0];
    assert!(slot.result.set(slot.result.get().unwrap().clone()).is_err());
    let saved = slot.result.take().unwrap();
    assert_eq!(row.validate(live), Err("incomplete"));
    row.flows()[0].result.set(saved).unwrap();
    let query = row.raw.get_mut().unwrap().pop().unwrap();
    assert_eq!(row.validate(live), Err("query count"));
    row.raw
        .get_mut()
        .unwrap()
        .push((query.0, SmtResult::Unknown("solver_crashed".to_owned())));
    row.launched = Some(true);
    row.finished.get_mut().unwrap().as_mut().unwrap().solver = "z3".to_owned();
    assert_eq!(row.validate(true), Err("raw"));
}

#[test]
fn reject_failed_zero_query_launch() {
    let s = Sample::new(false);
    let scope = s.enter("direct");
    let report = crate::prove_catalog(
        &Catalog::from_sources(
            "empty",
            &[("app/zero.faro", "faro 0.2\nnamespace App::Zero\n")],
        ),
        ProofOptions::default(),
    );
    assert!(report.smt.queries.is_empty());
    drop(scope);
    let mut rows = s.records();
    drop(s);
    let row = Arc::get_mut(&mut rows[0]).unwrap();
    assert!(row.finished.get().unwrap().is_some());
    row.launched = Some(false);
    assert_eq!(row.validate(true), Err("launch"));
}

struct Run {
    id: String,
    cohort: String,
    case: String,
    catalog: String,
    enabled: bool,
}

const ACME: &str = "acme-platform";

impl Run {
    fn read(id: String) -> Self {
        let read = |name| std::env::var(format!("M9P_{name}")).unwrap();
        let cohort = read("COHORT");
        let block = read("BLOCK");
        let build = read("BUILD");
        let policy = read("POLICY");
        let catalog = read("CATALOG");
        let case = read("CASE");
        let mode = read("OBSERVER");
        assert!(
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        );
        assert!(matches!(block.as_str(), "1" | "2" | "3"));
        assert!(matches!(
            catalog.as_str(),
            ACME | "faro-self" | "webhook-showcase" | "iam-showcase"
        ));
        let enabled = mode == "enabled";
        assert!(enabled || cohort == "overhead" && mode == "bypassed" && id != "activity");
        assert!(cohort == "primary" || catalog == ACME);
        let public = matches!(case.as_str(), "direct" | "three");
        assert!(match cohort.as_str() {
            "primary" | "overhead" => public && policy == "native",
            "outer" =>
                case == "three" && build == "B" && matches!(policy.as_str(), "outer" | "native"),
            "explore" =>
                (public || case == "balanced")
                    && build == "B"
                    && matches!(policy.as_str(), "serial" | "native" | "wide"),
            "stress" =>
                block == "1"
                    && policy == "native"
                    && matches!(case.as_str(), "four" | "repairs" | "exhaustive" | "e3"),
            _ => false,
        });
        super::configure(&build, &policy);
        let available = std::thread::available_parallelism().unwrap();
        println!(
            "\nM9P\theader\t{id}\t{cohort}\t{block}\t{build}\t{policy}\t{catalog}\t{case}\t{mode}\t{available}"
        );
        Self {
            id,
            cohort,
            case,
            catalog,
            enabled,
        }
    }

    fn emit(&self, label: &str, ns: u128, public: &str, s: &Sample) -> String {
        let rows = s.records();
        work::emit(label, ns, &rows);
        let events = if self.enabled {
            assert!(!rows.is_empty());
            for row in &rows {
                row.validate(true).unwrap();
                if self.case != "exhaustive" && self.case != "repairs" {
                    assert!(!row.flows().is_empty());
                }
            }
            format!("{rows:?}")
        } else {
            assert!(rows.is_empty());
            "-".to_owned()
        };
        println!("M9P\tsample\t{label}\t{ns}\t{public}\t{events}");
        if s.detailed {
            let a = &s.activity;
            println!(
                "M9P\tactivity\t{}\t{}\t{}\t{}",
                a.starts.load(Relaxed),
                a.peak_helpers.load(Relaxed),
                a.peak_bfs.load(Relaxed),
                a.fallbacks.load(Relaxed)
            );
        }
        events
    }

    fn latency(&self, catalog: &Catalog) {
        let req = three(catalog);
        assert_eq!(req.variants.len(), 3);
        let mut session = WorkbenchSession::new(catalog.clone());
        let balanced = if self.case == "balanced" {
            checkout_copies(catalog)
        } else {
            Vec::new()
        };
        if self.case == "three" {
            let s = Sample::new(false);
            let _ctx = self.enabled.then(|| s.enter("prime"));
            let start = Instant::now();
            let _ = session.baseline_check();
            let report = session.baseline_proof(100_000);
            let ns = start.elapsed().as_nanos();
            assert_eq!(s.records().len(), usize::from(self.enabled));
            self.emit("prime", ns, &format!("{report:?}"), &s);
        }
        let mut times = Vec::with_capacity(30);
        let activity = self.id == "activity";
        let mut warm = None;
        for i in 0..if activity { 2 } else { 33 } {
            let label = match i {
                0 => "first".to_owned(),
                1 if activity => "overlap".to_owned(),
                1 | 2 => format!("warmup{}", i - 1),
                _ => (i - 3).to_string(),
            };
            let s = Sample::new(label == "overlap");
            let (ns, public) = match self.case.as_str() {
                "direct" => {
                    let _ctx = self.enabled.then(|| s.enter("direct"));
                    let start = Instant::now();
                    let report = crate::prove_catalog(catalog, ProofOptions::default());
                    let ns = start.elapsed().as_nanos();
                    assert_eq!(s.records().len(), usize::from(self.enabled));
                    assert!(!report.e3.flow_verdicts.is_empty());
                    (ns, format!("{report:?}"))
                }
                "three" => {
                    let _ctx = self.enabled.then(|| s.enter("baseline"));
                    let start = Instant::now();
                    let result = session.what_if(&req);
                    let states = result
                        .variants
                        .iter()
                        .map(|v| v.states_explored)
                        .collect::<Vec<_>>();
                    let ns = start.elapsed().as_nanos();
                    assert_eq!(states.len(), 3);
                    assert!(states.iter().all(|n| *n > 0));
                    if self.enabled {
                        validate_primaries(
                            &s.records(),
                            &req,
                            &result,
                            i == 0,
                            self.catalog == ACME,
                        )
                        .unwrap();
                    }
                    (ns, format!("{req:?} {result:?} {states:?}"))
                }
                "balanced" => balanced_sample(&s, &balanced),
                _ => unreachable!(),
            };
            let events = self.emit(&label, ns, &public, &s);
            if i >= 3 {
                times.push(ns);
            }
            if i > 0 {
                let current = (public, events);
                if let Some(expected) = &warm {
                    assert!(*expected == current, "work drift at {label}");
                } else {
                    warm = Some(current);
                }
            }
        }
        times.sort_unstable();
        let (p50, p95) = if activity {
            (0, 0)
        } else {
            assert_eq!(times.len(), 30);
            (times[14], times[28])
        };
        println!("M9P\tsummary\t{p50}\t{p95}");
    }
}

fn checkout_copies(catalog: &Catalog) -> Vec<FlowModel> {
    let checked = crate::check_catalog(catalog);
    let checkout = e3::model::compile_catalog_models(&checked.expanded.catalog, &checked.resolved)
        .into_iter()
        .find(|m| m.flow_fqn == "App::Commerce::Checkout::checkout_flow")
        .unwrap();
    vec![checkout; 8]
}

fn balanced_sample(s: &Arc<Sample>, models: &[FlowModel]) -> (u128, String) {
    let _scope = s.enter("e3");
    let opts = ProofOptions::default();
    let _proof = observer::proof(&models[0].flow_fqn, opts);
    let _ = observer::inventory(models);
    let start = Instant::now();
    let results = super::balanced(models, opts);
    let ns = start.elapsed().as_nanos();
    assert_eq!(results.len(), 8);
    assert!(
        results
            .iter()
            .all(|v| v.states_explored == 4645 && v.status == VerdictStatus::Proved)
    );
    (ns, format!("{results:?}"))
}

#[test]
fn measure() {
    let Ok(id) = std::env::var("M9P_RUN") else {
        let s = Sample::new(false);
        let _scope = s.enter("direct");
        let cat = detector_fixture();
        let report = crate::prove_catalog(&cat, ProofOptions::default());
        let rows = s.records();
        assert_eq!(rows.len(), 1);
        rows[0].validate(false).unwrap();
        assert_eq!(rows[0].flows().len(), report.e3.flow_verdicts.len());
        assert_eq!(rows[0].flows().len(), 1);
        return;
    };
    let run = if cfg!(debug_assertions) {
        panic!("release only")
    } else {
        Run::read(id)
    };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(&run.catalog);
    let dir = dir.canonicalize().unwrap();
    let start = Instant::now();
    let cat = Catalog::load(&dir).unwrap();
    if run.cohort == "stress" {
        stress(&run, &cat);
    } else {
        let checked = crate::check_catalog(&cat);
        let ns = start.elapsed().as_nanos();
        assert!(checked.is_ok());
        println!(
            "M9P\tsample\tcold\t{ns}\t{:?} {:?}\t-",
            checked.semantic_digest, checked.diagnostics
        );
        run.latency(&cat);
    }
}

fn stress(run: &Run, cat: &Catalog) {
    let sample = Sample::new(true);
    let public = match run.case.as_str() {
        "exhaustive" | "e3" => exhaustive(&sample, cat, run.case == "e3"),
        "four" => {
            let mut req = three(cat);
            req.variants.insert(
                "v4".to_owned(),
                vec![req.variants["v1"][0].replace("Parallel probe 0", "Parallel probe 3")],
            );
            let _ctx = sample.enter("baseline");
            let result = WorkbenchSession::new(cat.clone()).what_if(&req);
            assert_eq!(req.variants.len(), 4);
            validate_primaries(&sample.records(), &req, &result, true, true).unwrap();
            format!("{req:?} {result:?}")
        }
        "repairs" => repairs(&sample, cat),
        _ => unreachable!(),
    };
    run.emit("stress", 0, &public, &sample);
    println!("M9P\tsummary\t0\t0");
}

fn repairs(sample: &Arc<Sample>, cat: &Catalog) -> String {
    let req = WhatIfRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        variants: [
            (
                "A_unhandled".to_owned(),
                vec!["set pkce.verifyS256.env_err += 'KmsUnavailable'".to_owned()],
            ),
            (
                "B_safe_col".to_owned(),
                vec![
                    "add column Tokens::auth_db.refresh_families.mfa_verified: Bool = false"
                        .to_owned(),
                ],
            ),
        ]
        .into(),
        check_repairs: CheckRepairsMode::All,
        max_tokens: 100_000,
        ..WhatIfRequest::default()
    };
    let _ctx = sample.enter("baseline");
    let result = WorkbenchSession::new(cat.clone()).what_if(&req);
    assert!(!result.budget_error && result.stale_base.is_none() && result.truncated_count == 0);
    let rows = sample.records();
    let jobs = rows
        .iter()
        .filter(|r| r.key.role == "repair")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 4);
    let [job] = jobs.as_slice() else {
        panic!("expected exactly one checked repair: {result:?}")
    };
    assert_eq!(job.key.index, 0);
    assert_eq!(job.key.repair, Some((0, vec![(0, 0)])));
    assert_eq!(job.flows().len(), 7);
    let total = job
        .flows()
        .iter()
        .map(|slot| slot.result.get().unwrap().0)
        .sum::<usize>();
    assert_eq!(total, 11_796);
    let parent = &result.variants[0];
    assert_eq!(parent.name, "A_unhandled");
    assert_eq!(parent.findings[0].code, "E_UNHANDLED_PORT_OUTCOME");
    let promoted = &result.variants[1];
    assert_eq!(promoted.name, "A_unhandled+R1");
    assert!(promoted.verdict.starts_with("BOUNDED_OK"));
    assert_eq!(promoted.states_explored, total);
    assert_eq!(promoted.effective_ops, job.key.ops);
    assert_eq!(
        parent.findings[0].repairs[0].checked.as_ref(),
        Some(&promoted.verdict)
    );
    format!("{req:?} {result:?}")
}

fn exhaustive(sample: &Arc<Sample>, cat: &Catalog, e3_only: bool) -> String {
    let lifts = discover_bench_targets(cat).default_opt_out_assumptions;
    assert_eq!(
        lifts,
        [
            "App::Commerce::Checkout::commit_outcome_known",
            "App::Commerce::Checkout::no_process_crash",
            "App::Pipeline::Ingestion::gateway_no_crash",
            "App::Pipeline::Workers::warehouse_rollback_known",
            "App::Pipeline::Workers::worker_no_crash",
            "App::Security::Audit::audit_rollback_known",
            "App::Security::Authentication::OAuth::oauth_actor_no_crash",
            "App::Security::Tokens::auth_rollback_known",
        ]
    );
    let (lifted, _) = lift_catalog_assumptions(cat, None, &lifts).unwrap();
    let opts = ProofOptions {
        exhaustive_reachability: true,
        ..ProofOptions::default()
    };
    let (report, public) = if e3_only {
        let expanded = crate::expand_catalog(&lifted);
        let resolved = crate::check::e0_resolve::resolve_catalog(&expanded.catalog);
        let _ctx = sample.enter("e3");
        let _proof = observer::proof(&lifted.semantic_digest(), opts);
        let report = e3::prove_catalog(&expanded.catalog, &resolved, opts);
        let public = format!("{lifts:?} {report:?}");
        (report, public)
    } else {
        let _ctx = sample.enter("direct");
        let full = crate::prove_catalog(&lifted, opts);
        let public = format!("{lifts:?} {full:?}");
        if full.e3.flow_verdicts.is_empty() {
            assert!(!full.is_ok());
            assert_eq!(sample.records().len(), 1);
            assert!(sample.records()[0].finished.get().unwrap().is_none());
            return format!("STATIC_REJECTION {public}");
        }
        (full.e3, public)
    };
    let rows = sample.records();
    assert_eq!(rows.len(), 1);
    let slots = rows[0].flows();
    assert_eq!(slots.len(), 7);
    assert_eq!(report.flow_verdicts.len(), 7);
    for (slot, (name, n, violated)) in slots.iter().zip([
        ("checkout_flow", 23838, true),
        ("refund_flow", 13649, true),
        ("ingest_frame_flow", 26, false),
        ("apply_backpressure_flow", 9, false),
        ("process_telemetry_flow", 100_000, true),
        ("exchange_code_flow", 11, false),
        ("refresh_session_flow", 137, true),
    ]) {
        let v = &report.flow_verdicts[&slot.name];
        assert_eq!(slot.name.rsplit("::").next(), Some(name));
        let status = if violated {
            VerdictStatus::Violated
        } else {
            VerdictStatus::Proved
        };
        assert_eq!(v.status, status);
        assert_eq!(v.states_explored, n);
        assert_eq!(slot.result.get(), Some(&(n, status)));
        assert_eq!(
            v.counterexamples.iter().any(|c| !c.steps.is_empty()),
            violated
        );
    }
    public
}
