//! Staged public benchmark. Time load, validation and a fresh all-claims
//! assessment together. Inspect and compare outside that interval. Peak RSS
//! is collected per workload in a separate process on the reference host.
#[path = "m9/workload.rs"]
mod workload;

use faro_engine::{
    candidate::{
        Analysis, Claim, ClaimRequest, Inspection, ProofOptions, Scope, Selection, Stage,
        Validation, Verdict, analyze,
    },
    catalog::snapshot::{Snapshot, Source},
};
use std::time::{Duration, Instant};

const WARMUPS: usize = 2;
const MEASURED: usize = 30;
const TARGET: Duration = Duration::from_millis(200);
const OPTIONS: ProofOptions = ProofOptions {
    max_states: 100_000,
    max_trace_steps: usize::MAX,
    check_vacuity: false,
    exhaustive_reachability: true,
    max_post_violation_states: 4096,
    validate_bindings: false,
};

fn elapsed(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn observe(input: &Analysis, selection: &Selection) -> Inspection {
    input.inspect(&Scope::Full, selection, usize::MAX).unwrap()
}

struct Sample {
    analysis: Duration,
    total: Duration,
}

fn run(files: &[Source], previous: Option<Analysis>) -> (Analysis, Inspection, Sample) {
    let warm = previous.is_some();
    let start = Instant::now();
    let loaded = Snapshot::synthetic(files);
    let current = match previous {
        Some(old) => old.refresh(loaded).unwrap(),
        None => analyze(loaded.unwrap()),
    };
    let analysis = start.elapsed();
    let proof = current
        .assess(&Scope::Full, &ClaimRequest::All, OPTIONS)
        .unwrap_or_else(|e| {
            panic!(
                "{e:?} {:?}",
                observe(&current, &Selection::All).details.diagnostics
            )
        });
    let time = start.elapsed();
    let report = proof
        .inspect(&Scope::Full, &Selection::All, usize::MAX)
        .unwrap();
    drop(proof);
    let change = observe(&current, &Selection::Changes)
        .details
        .refresh
        .unwrap();
    let parses = if warm {
        (files.len(), 0)
    } else {
        (0, files.len())
    };
    assert_eq!(change.parses, Some(parses));
    assert_eq!(change.same_source, warm.then_some(true));
    assert_eq!(report.status, Validation::Checked);
    assert_eq!(report.proof, "all");
    assert!(!report.restricted && !report.truncated);
    let config = report.details.configuration.as_ref().unwrap();
    assert_eq!(config.requested, OPTIONS);
    assert_eq!(config.effective, OPTIONS);
    assert_eq!(config.solver, "z3");
    assert!(config.solver_version.is_some() && config.inputs_complete);
    for claim in &report.details.claims {
        if matches!(claim.kind, "conformance" | "unenforced") {
            assert_eq!(claim.verdict, None);
        } else {
            assert!(claim.verdict.is_some(), "{claim:?}");
        }
    }
    for row in &report.details.coverage {
        let search = row.search.as_ref().unwrap();
        assert!(!search.stopped && !search.capped);
        assert!(search.visited > search.roots && search.roots > 0);
        assert!(search.frontier > 0 && search.depth > 0);
    }
    (
        current,
        report,
        Sample {
            analysis,
            total: time,
        },
    )
}

fn count(view: &Inspection, kind: &str, verdict: Verdict) -> usize {
    view.details
        .claims
        .iter()
        .filter(|c| c.kind == kind && c.verdict == Some(verdict))
        .count()
}

fn verify(name: &str, report: &Inspection) {
    use Verdict::{Proved, Unknown, Violated};
    let (claims, entries, expected) = match name {
        "dispatch" => (5, 1, Violated),
        "transfers" => (4, 2, Violated),
        "depth" | "work" | "lock" => (3, 1, Proved),
        "catalog" => (246, 1, Unknown),
        _ => unreachable!(),
    };
    let checked = report
        .details
        .claims
        .iter()
        .filter(|c| c.verdict.is_some())
        .count();
    assert_eq!(checked, claims);
    assert_eq!(report.details.coverage.len(), entries);
    assert_eq!(
        report.verdict,
        Some(expected),
        "{:?}",
        report.details.diagnostics.first()
    );
    assert_eq!(count(report, "escalation", Proved), entries);
    let expected_unknowns = match name {
        "dispatch" => 2,
        "catalog" => 243,
        _ => 0,
    };
    assert_eq!(report.presence.unknowns, expected_unknowns > 0);
    assert_eq!(report.presence.violations, expected == Violated);
    let unresolved = report
        .details
        .claims
        .iter()
        .filter(|c| !c.reasons.is_empty())
        .count();
    assert_eq!(unresolved, expected_unknowns);
    for c in report
        .details
        .claims
        .iter()
        .filter(|c| !c.reasons.is_empty())
    {
        assert_eq!(c.verdict, Some(Unknown));
        assert_eq!(c.reasons.len(), 1);
        assert_eq!(c.reasons[0].category, "unsupported_semantics");
        assert_eq!(c.reasons[0].dimension, Some("declared_requirement"));
    }
    match name {
        "dispatch" => {
            assert_eq!(count(report, "delivery", Unknown), 1);
            assert_eq!(count(report, "fifo", Unknown), 1);
            let search = report.details.coverage[0].search.as_ref().unwrap();
            assert_eq!(search.roots, 2);
            for tag in ["'Idle'", "'Queued'"] {
                assert!(
                    search
                        .initial
                        .iter()
                        .flatten()
                        .any(|(_, s)| s.iter().any(|v| v == tag))
                );
            }
            for (kind, code) in [
                ("safety", "E_OBLIGATION_LEAK"),
                ("invariant", "E_INVARIANT_VIOLATED"),
            ] {
                assert!(report.details.claims.iter().any(|c| {
                    c.kind == kind
                        && c.verdict == Some(Violated)
                        && c.witnesses
                            .iter()
                            .any(|w| w.code == code && w.trace.iter().any(|s| s.kind == "source"))
                }));
            }
        }
        "transfers" => {
            assert_eq!(count(report, "safety", Violated), 2);
            for c in report.details.claims.iter().filter(|c| c.kind == "safety") {
                assert!(c.witnesses.iter().any(|w| w.code == "E_DEADLOCK"));
            }
        }
        "lock" => {
            assert_eq!(count(report, "realizability", Proved), 1);
            // Both actors complete 4 protected and 32 independent calls.
            assert!(report.details.coverage[0].search.as_ref().unwrap().depth >= 2 * (4 + 32));
        }
        _ => {
            assert_eq!(count(report, "invariant", Proved), 1);
            assert_eq!(count(report, "idempotence", Unknown), expected_unknowns);
        }
    }
    for row in &report.details.coverage {
        assert_eq!(row.available, row.selected);
        if name != "dispatch" {
            assert_eq!(row.explored, row.selected);
            assert!(row.omitted.is_empty());
        }
    }
}

fn describe(report: &Inspection) {
    let details = &report.details;
    let (charge, depth) = details.expansion.unwrap();
    println!(
        "  expansion_units={charge} expansion_depth={depth} config={:?}",
        details.configuration.as_ref().unwrap()
    );
    for row in &details.coverage {
        let s = row.search.as_ref().unwrap();
        println!(
            "  entry={} roots={} visited={} frontier_peak={} depth={} selected={} root_actors={} omitted_at_root={} seeds={:?} initial={:?}",
            row.entry.path.last().unwrap().name,
            s.roots,
            s.visited,
            s.frontier,
            s.depth,
            row.selected.len(),
            row.explored.len(),
            row.omitted.len(),
            row.seeds,
            s.initial
        );
    }
    let checks = details
        .claims
        .iter()
        .filter(|c| c.verdict.is_some())
        .count();
    let outside = details
        .claims
        .iter()
        .filter(|c| matches!(c.kind, "conformance" | "unenforced"))
        .count();
    let skipped = details.claims.len() - outside - checks;
    println!(
        "  verdict={:?} claims={checks} outside_proof={outside} skipped_requested={skipped} unknowns={} reasons={:?} witnesses={}",
        report.verdict,
        details
            .claims
            .iter()
            .filter(|c| c.verdict == Some(Verdict::Unknown))
            .count(),
        report.reasons,
        details
            .claims
            .iter()
            .map(|c| c.witnesses.len())
            .sum::<usize>()
    );
}

fn measure(name: &str, files: &[Source], representative: bool) -> Inspection {
    println!(
        "  files={} synthetic_sha256={}",
        files.len(),
        workload::digest(files)
    );
    let (mut current, reference, cold) = run(files, None);
    verify(name, &reference);
    describe(&reference);
    let mut times = vec![];
    let mut analysis_ms = vec![];
    let stress = name == "catalog";
    let warmups = if stress { 0 } else { WARMUPS };
    let samples = if stress { 1 } else { MEASURED };
    for index in 0..warmups + samples {
        let (next, report, time) = run(files, Some(current));
        // Compare every projection and audit, including the two excluded runs.
        assert!(
            report == reference,
            "changed evidence in {name} warm run {index}"
        );
        if index >= warmups {
            times.push(time.total);
            analysis_ms.push(elapsed(time.analysis));
        }
        current = next;
    }
    println!(
        "  cold_ms={:.3} cold_parses={} warm_hits={} warmups={warmups} warm_ms={:.3?}",
        elapsed(cold.total),
        files.len(),
        files.len(),
        times.iter().copied().map(elapsed).collect::<Vec<_>>()
    );
    println!(
        "  cold_load_analysis_ms={:.3} warm_load_analysis_ms={analysis_ms:.3?}",
        elapsed(cold.analysis)
    );
    if !stress {
        times.sort_unstable();
        let p50 = times[(50 * samples).div_ceil(100) - 1];
        let p95 = times[(95 * samples).div_ceil(100) - 1];
        println!(
            "  p50_ms={:.3} p95_ms={:.3} latency_gate={representative}",
            elapsed(p50),
            elapsed(p95)
        );
        assert!(
            !representative || p95 < TARGET,
            "{name} p95 {p95:?} missed strict 200 ms target"
        );
    }
    reference
}

fn normalize(mut claims: Vec<Claim>) -> Vec<Claim> {
    // Source positions must differ between the two ownership forms. Keep
    // resolved owners, triggers, limitations, witness steps and machine states.
    for c in &mut claims {
        c.site = None;
        for w in &mut c.witnesses {
            w.primary = None;
            w.related.clear();
        }
    }
    claims
}

fn paired(name: &str) {
    println!("inline");
    let left = workload::pair(name, false);
    let direct = measure(name, &left, true);
    println!("composed");
    let right = workload::pair(name, true);
    let composed = measure(name, &right, true);
    let update = analyze(Snapshot::synthetic(&left).unwrap())
        .refresh(Snapshot::synthetic(&right))
        .unwrap();
    let delta = observe(&update, &Selection::Changes)
        .details
        .refresh
        .unwrap();
    let units = match name {
        // Definitions cost 21, bound spreads another 16. The lock
        // definitions cost 3 + 4 and each transfer set costs 4. Each
        // lock or transfer policy is instantiated once.
        "dispatch" => [(21, 2), (37, 2)],
        "lock" => [(0, 0), (14, 1)],
        "transfers" => [(0, 0), (16, 1)],
        _ => unreachable!(),
    };
    assert_eq!(direct.details.expansion, Some(units[0]));
    assert_eq!(composed.details.expansion, Some(units[1]));
    assert_eq!(delta.same_model, Some(true));
    assert_eq!(delta.same_ownership, Some(false));
    assert_eq!(direct.details.configuration, composed.details.configuration);
    assert_eq!(direct.details.coverage, composed.details.coverage);
    assert_eq!(direct.details.activation, composed.details.activation);
    assert_eq!(direct.presence, composed.presence);
    assert_eq!(direct.reasons, composed.reasons);
    assert_eq!(
        normalize(direct.details.claims),
        normalize(composed.details.claims)
    );
    println!("  equal model, states, frontier, seeds, claims and traces");
}

fn boundary(name: &str) {
    let (units, depth, code) = match name {
        "depth" => (560, 32, "E_POLICY_DEPTH"),
        "work" => (4096, 1, "E_POLICY_ROOT_WORK"),
        "catalog" => (1_000_000, 1, "E_POLICY_CATALOG_WORK"),
        _ => unreachable!(),
    };
    let report = measure(name, &workload::boundary(name, false), false);
    assert_eq!(report.details.expansion, Some((units, depth)));
    if name == "catalog" {
        let keys = report
            .details
            .settings
            .iter()
            .filter(|s| {
                s.key == "idempotent_by" && s.owner.path.last().is_some_and(|p| p.kind == "Port")
            })
            .collect::<Vec<_>>();
        assert_eq!(keys.len(), 243);
        let wanted = (1..=4093)
            .map(|i| format!("a{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        assert!(keys.iter().all(|s| s.value == wanted));
    }
    drop(report);
    let files = workload::boundary(name, true);
    let start = Instant::now();
    let input = analyze(Snapshot::synthetic(&files).unwrap());
    let time = start.elapsed();
    let invalid = observe(&input, &Selection::All);
    assert_eq!(invalid.status, Validation::Invalid(Some(Stage::Preflight)));
    assert_eq!(invalid.details.diagnostics[0].code, code);
    assert!(
        input
            .assess(&Scope::Full, &ClaimRequest::All, OPTIONS)
            .is_err()
    );
    println!(
        "  excess synthetic_sha256={} preflight_ms={:.3} rejection={code} expansion_and_proof_skipped=true",
        workload::digest(&files),
        elapsed(time)
    );
}

fn suite(name: &str) {
    println!("=== {name} ===");
    match name {
        "dispatch" | "lock" | "transfers" => paired(name),
        "depth" | "work" | "catalog" => boundary(name),
        _ => panic!("unknown M9 suite"),
    }
}

fn main() {
    if let Some(name) = std::env::args()
        .nth(1)
        .and_then(|a| a.strip_prefix("--m9-suite=").map(str::to_owned))
    {
        suite(&name);
        return;
    }
    println!(
        "M9 public synthetic load + analyze/refresh + fresh all-claim proof. Deterministic canonical BFS seeds, Z3 -in defaults. Inspection excluded."
    );
    let rss = cfg!(target_os = "macos")
        && std::process::Command::new("/usr/bin/time")
            .args(["-l", "/usr/bin/true"])
            .output()
            .is_ok_and(|o| o.status.success());
    if !rss {
        eprintln!("Darwin per-suite RSS unavailable. Collect externally for reference results.");
    }
    for name in ["dispatch", "lock", "transfers", "depth", "work", "catalog"] {
        // The reference machine uses Darwin time. Isolate RSS from Cargo,
        // other workload high-water marks and release compilation.
        if rss {
            let success = std::process::Command::new("/usr/bin/time")
                .arg("-l")
                .arg(std::env::current_exe().unwrap())
                .arg(format!("--m9-suite={name}"))
                .status()
                .unwrap();
            assert!(success.success(), "{name} failed: {success}");
        } else {
            suite(name);
        }
    }
}
