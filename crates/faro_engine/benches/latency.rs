//! Pure-std deterministic §4.3 latency benchmark harness (`cargo bench --workspace`).
//!
//! Covers all 6 scenarios from `docs/lang/03-language-review-and-prototype-plan.md` §4.3
//! across `examples/acme-platform`, `examples/faro-self`, `examples/iam-showcase`, and
//! `examples/webhook-showcase` using 2 warmup iterations and 30 measured warm iterations
//! (plus cold iter-0 load time and exhaustive defaults-ON probes).

use std::path::{Path, PathBuf};
use std::time::Instant;

use faro_engine::catalog::Catalog;
use faro_engine::check::e0_resolve::resolve_catalog;
use faro_engine::check::e3::{ProofOptions, VerdictStatus, explore::explore_model, model};
use faro_engine::query::WorkbenchSession;
use faro_engine::query::slice::SliceRequest;
use faro_engine::query::what_if::{
    WhatIfDepth, WhatIfRequest, discover_bench_targets, lift_catalog_assumptions,
};

const WARMUP_ITERS: usize = 2;
const MEASURED_ITERS: usize = 30;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn measure_ms_warm<F: FnMut()>(warmup: usize, iters: usize, mut f: F) -> Vec<f64> {
    for _ in 0..warmup {
        f();
    }
    let mut samples = Vec::with_capacity(iters);
    for _ in 0..iters {
        let start = Instant::now();
        f();
        samples.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(f64::total_cmp);
    samples
}

fn percentile(sorted: &[f64], pct: usize) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (sorted.len() * pct).div_ceil(100);
    let idx = rank.saturating_sub(1).min(sorted.len() - 1);
    sorted[idx]
}

fn status_str(status: &VerdictStatus) -> String {
    match status {
        VerdictStatus::Proved => "PROVED".to_owned(),
        VerdictStatus::Violated => "VIOLATED".to_owned(),
        VerdictStatus::Unknown(reason) => format!("UNKNOWN({reason})"),
    }
}

#[allow(clippy::too_many_lines)]
fn run_catalog_suite(label: &str, dir: &Path, domain_ports: &[(&str, &str)]) {
    let cold_start = Instant::now();
    let catalog = match Catalog::load(dir) {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("error loading `{label}` at {}: {msg}", dir.display());
            std::process::exit(1);
        }
    };
    let _ = faro_engine::check_catalog(&catalog);
    let cold_ms = cold_start.elapsed().as_secs_f64() * 1000.0;

    let targets = discover_bench_targets(&catalog);
    let mut session = WorkbenchSession::new(catalog.clone());
    let _ = session.baseline_check();
    let _ = session.baseline_proof(100_000);

    let load_samples = measure_ms_warm(WARMUP_ITERS, MEASURED_ITERS, || {
        if let Ok(loaded) = Catalog::load(dir) {
            let _ = faro_engine::check_catalog(&loaded);
        }
    });

    let slice_req = SliceRequest {
        targets: targets.sample_port.iter().cloned().collect(),
        default_ns: targets.default_ns.clone(),
        radius: 1,
        max_tokens: 1500,
        ..SliceRequest::default()
    };
    let slice_samples = measure_ms_warm(WARMUP_ITERS, MEASURED_ITERS, || {
        let _ = session.slice(&slice_req);
    });

    let impact_req = WhatIfRequest {
        default_ns: targets.default_ns.clone(),
        shared: targets.impact_op.iter().cloned().collect(),
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    };
    let impact_samples = measure_ms_warm(WARMUP_ITERS, MEASURED_ITERS, || {
        let _ = session.what_if(&impact_req);
    });

    let parallel_req = WhatIfRequest {
        default_ns: None,
        variants: targets.parallel_variants.clone(),
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    };
    let mut par_states = Vec::new();
    let parallel_samples = measure_ms_warm(WARMUP_ITERS, MEASURED_ITERS, || {
        let res = session.what_if(&parallel_req);
        par_states = res.variants.iter().map(|v| v.states_explored).collect();
    });

    println!(
        "=== §4.3 Latency Suite: `{label}` (warmup={WARMUP_ITERS}, iters={MEASURED_ITERS}) ==="
    );
    println!(
        "  cold_load+check       cold={cold_ms:.2}ms  p50={:.2}ms  p95={:.2}ms  [gate <=50ms target / 1500ms]",
        percentile(&load_samples, 50),
        percentile(&load_samples, 95)
    );
    println!(
        "  faro_slice(r=1,port)  p50={:.2}ms  p95={:.2}ms  [gate <=50ms] target={}",
        percentile(&slice_samples, 50),
        percentile(&slice_samples, 95),
        targets.sample_port.as_deref().unwrap_or("<catalog>")
    );
    for (domain, port) in domain_ports {
        let req = SliceRequest {
            targets: vec![(*port).to_owned()],
            radius: 1,
            max_tokens: 1500,
            ..SliceRequest::default()
        };
        let samples = measure_ms_warm(WARMUP_ITERS, MEASURED_ITERS, || {
            let _ = session.slice(&req);
        });
        println!(
            "    slice({domain:<8})    p50={:.2}ms  p95={:.2}ms  target={port}",
            percentile(&samples, 50),
            percentile(&samples, 95)
        );
    }
    println!(
        "  what_if(impact,1op)   p50={:.2}ms  p95={:.2}ms  [gate <=50ms]",
        percentile(&impact_samples, 50),
        percentile(&impact_samples, 95)
    );
    println!(
        "  what_if(prove,3var)   p50={:.2}ms  p95={:.2}ms  [gate <=300ms] states={par_states:?}",
        percentile(&parallel_samples, 50),
        percentile(&parallel_samples, 95)
    );
    assert!(
        par_states.len() == 3 && par_states.iter().all(|&s| s > 0),
        "all 3 parallel bench variants must execute E3 BFS (states={par_states:?})"
    );

    print_per_flow_section("per_flow(opted_out)", &catalog, ProofOptions::default());

    if !targets.default_opt_out_assumptions.is_empty() {
        match lift_catalog_assumptions(&catalog, None, &targets.default_opt_out_assumptions) {
            Ok((lifted, _)) => {
                print_per_flow_section(
                    "per_flow(defaults_on_early_exit)",
                    &lifted,
                    ProofOptions {
                        exhaustive_reachability: false,
                        ..ProofOptions::default()
                    },
                );
                print_per_flow_section(
                    "per_flow(defaults_on_exhaustive)",
                    &lifted,
                    ProofOptions {
                        exhaustive_reachability: true,
                        ..ProofOptions::default()
                    },
                );
            }
            Err(errs) => {
                eprintln!("error lifting assumptions for `{label}`: {errs:?}");
                std::process::exit(1);
            }
        }
    }
    println!();
}

fn print_per_flow_section(heading: &str, catalog: &Catalog, options: ProofOptions) {
    let expanded = faro_engine::expand_catalog(catalog);
    let resolved = resolve_catalog(&expanded.catalog);
    let models = model::compile_catalog_models(&expanded.catalog, &resolved);
    println!("  {heading}:");
    for fm in &models {
        let mut status = String::new();
        let mut explored_count = 0usize;
        let samples = measure_ms_warm(WARMUP_ITERS, MEASURED_ITERS, || {
            let v = explore_model(fm, options);
            status = status_str(&v.status);
            explored_count = v.states_explored;
        });
        println!(
            "    {:<60} {:<16} states={:<7} p50={:.2}ms  p95={:.2}ms",
            fm.flow_fqn,
            status,
            explored_count,
            percentile(&samples, 50),
            percentile(&samples, 95)
        );
    }
}

fn main() {
    let root = repo_root();
    run_catalog_suite(
        "acme-platform",
        &root.join("examples/acme-platform"),
        &[
            (
                "Security",
                "App::Security::Authentication::OAuth::oauth_service.refreshSession",
            ),
            (
                "Commerce",
                "App::Commerce::Checkout::checkout_service.submitOrder",
            ),
            (
                "Pipeline",
                "App::Pipeline::Workers::enrichment_worker.processFrame",
            ),
        ],
    );
    run_catalog_suite("faro-self", &root.join("examples/faro-self"), &[]);
    run_catalog_suite(
        "iam-showcase",
        &root.join("examples/iam-showcase"),
        &[("IAM", "App::Security::Iam::iam_service.rotate_password")],
    );
    run_catalog_suite(
        "webhook-showcase",
        &root.join("examples/webhook-showcase"),
        &[(
            "Webhook",
            "App::Payments::Settlement::settlement_worker.handle_webhook",
        )],
    );
}
