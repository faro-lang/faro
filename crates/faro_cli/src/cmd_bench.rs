//! Performance benchmark CLI subcommand (`bench`).

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use faro_engine::catalog::Catalog;
use faro_engine::check::e0_resolve::resolve_catalog;
use faro_engine::check::e3::{ProofOptions, VerdictStatus, explore::explore_model, model};
use faro_engine::query::slice::SliceRequest;
use faro_engine::query::what_if::{
    WhatIfDepth, WhatIfRequest, discover_bench_targets, lift_catalog_assumptions,
};
use faro_engine::query::{OutputFormat, WorkbenchSession};

use crate::{json, parse_output_format, take_flag_value};

struct FlowBenchRow {
    flow_fqn: String,
    status: String,
    states_explored: usize,
    p50_ms: f64,
    p95_ms: f64,
}

fn format_verdict_status(status: &VerdictStatus) -> String {
    match status {
        VerdictStatus::Proved => "PROVED".to_owned(),
        VerdictStatus::Violated => "VIOLATED".to_owned(),
        VerdictStatus::Unknown(r) => format!("UNKNOWN({r})"),
    }
}

fn bench_flows(
    catalog: &Catalog,
    options: ProofOptions,
    warmup: usize,
    iters: usize,
) -> Vec<FlowBenchRow> {
    let expanded = faro_engine::expand_catalog(catalog);
    let resolved = resolve_catalog(&expanded.catalog);
    let models = model::compile_catalog_models(&expanded.catalog, &resolved);
    let mut rows = Vec::with_capacity(models.len());
    for fm in &models {
        let mut last_status = String::new();
        let mut explored_count = 0usize;
        let samples = measure_ms_warm(warmup, iters, || {
            let v = explore_model(fm, options);
            last_status = format_verdict_status(&v.status);
            explored_count = v.states_explored;
        });
        rows.push(FlowBenchRow {
            flow_fqn: fm.flow_fqn.clone(),
            status: last_status,
            states_explored: explored_count,
            p50_ms: percentile(&samples, 50),
            p95_ms: percentile(&samples, 95),
        });
    }
    rows
}

fn flow_rows_to_json(rows: &[FlowBenchRow]) -> json::JsonValue {
    json::JsonValue::Array(
        rows.iter()
            .map(|r| {
                let mut m = BTreeMap::new();
                m.insert("flow".to_owned(), json::JsonValue::Str(r.flow_fqn.clone()));
                m.insert("status".to_owned(), json::JsonValue::Str(r.status.clone()));
                #[allow(clippy::cast_precision_loss)]
                m.insert(
                    "states_explored".to_owned(),
                    json::JsonValue::Number(r.states_explored as f64),
                );
                m.insert("p50_ms".to_owned(), json::JsonValue::Number(r.p50_ms));
                m.insert("p95_ms".to_owned(), json::JsonValue::Number(r.p95_ms));
                json::JsonValue::Object(m)
            })
            .collect(),
    )
}

#[allow(clippy::too_many_lines)]
pub fn run_bench_cmd<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut dir = ".";
    let mut dir_set = false;
    let mut iters: usize = 30;
    let mut format = OutputFormat::Line;
    let mut i = 0;
    while i < args.len() {
        let parsed: Result<usize, String> = match args[i].as_str() {
            "--iters" => take_flag_value(args, i, "--iters").and_then(|v| {
                let n: usize = v
                    .parse()
                    .map_err(|_| format!("invalid `--iters` value `{v}`"))?;
                if n == 0 {
                    return Err("`--iters` must be at least 1".to_owned());
                }
                iters = n;
                Ok(2)
            }),
            "--format" => take_flag_value(args, i, "--format").and_then(|v| {
                format = parse_output_format(v)?;
                Ok(2)
            }),
            other if !other.starts_with('-') => {
                if dir_set {
                    Err(format!("unexpected positional argument `{other}`"))
                } else {
                    dir = other;
                    dir_set = true;
                    Ok(1)
                }
            }
            unknown => Err(format!("unknown flag `{unknown}` for `faro bench`")),
        };
        match parsed {
            Ok(step) => i += step,
            Err(msg) => {
                let _ = writeln!(stderr, "error: {msg}");
                return ExitCode::FAILURE;
            }
        }
    }

    let path = Path::new(dir);
    let cold_start = Instant::now();
    let catalog = match Catalog::load(path) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };
    let _ = faro_engine::check_catalog(&catalog);
    let cold_load_ms = cold_start.elapsed().as_secs_f64() * 1000.0;

    let warmup = iters.min(2);
    let targets = discover_bench_targets(&catalog);
    let mut session = WorkbenchSession::new(catalog.clone());
    let _ = session.baseline_check();
    let _ = session.baseline_proof(100_000);

    let mut load_err: Option<String> = None;
    let load_ms = measure_ms_warm(warmup, iters, || {
        if load_err.is_some() {
            return;
        }
        match Catalog::load(path) {
            Ok(loaded) => {
                let _ = faro_engine::check_catalog(&loaded);
            }
            Err(msg) => {
                load_err = Some(msg);
            }
        }
    });
    if let Some(msg) = load_err {
        let _ = writeln!(
            stderr,
            "error: failed to reload catalog during bench: {msg}"
        );
        return ExitCode::FAILURE;
    }

    let slice_req = SliceRequest {
        targets: targets.sample_port.iter().cloned().collect(),
        default_ns: targets.default_ns.clone(),
        radius: 1,
        max_tokens: 1500,
        ..SliceRequest::default()
    };
    let slice_ms = measure_ms_warm(warmup, iters, || {
        let _ = session.slice(&slice_req);
    });

    let impact_req = WhatIfRequest {
        default_ns: targets.default_ns.clone(),
        shared: targets.impact_op.iter().cloned().collect(),
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    };
    let impact_ms = measure_ms_warm(warmup, iters, || {
        let _ = session.what_if(&impact_req);
    });

    let parallel_req = WhatIfRequest {
        default_ns: targets.default_ns.clone(),
        variants: targets.parallel_variants.clone(),
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    };
    let mut parallel_states = Vec::new();
    let parallel_ms = measure_ms_warm(warmup, iters, || {
        let r = session.what_if(&parallel_req);
        parallel_states = r.variants.iter().map(|v| v.states_explored).collect();
    });

    let opted_out_rows = bench_flows(&catalog, ProofOptions::default(), warmup, iters);
    let total_states: usize = opted_out_rows.iter().map(|r| r.states_explored).sum();

    let (early_rows, exhaustive_rows) = if targets.default_opt_out_assumptions.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        match lift_catalog_assumptions(&catalog, None, &targets.default_opt_out_assumptions) {
            Ok((lifted, _)) => (
                bench_flows(
                    &lifted,
                    ProofOptions {
                        exhaustive_reachability: false,
                        ..ProofOptions::default()
                    },
                    warmup,
                    iters,
                ),
                bench_flows(
                    &lifted,
                    ProofOptions {
                        exhaustive_reachability: true,
                        ..ProofOptions::default()
                    },
                    warmup,
                    iters,
                ),
            ),
            Err(errs) => {
                let _ = writeln!(stderr, "error: failed to lift assumptions: {errs:?}");
                return ExitCode::FAILURE;
            }
        }
    };

    if format == OutputFormat::Json {
        let mut root = BTreeMap::new();
        root.insert(
            "catalog".to_owned(),
            json::JsonValue::Str(catalog.manifest.name.clone()),
        );
        #[allow(clippy::cast_precision_loss)]
        {
            root.insert("iters".to_owned(), json::JsonValue::Number(iters as f64));
            root.insert("warmup".to_owned(), json::JsonValue::Number(warmup as f64));
            root.insert(
                "total_states".to_owned(),
                json::JsonValue::Number(total_states as f64),
            );
        }
        root.insert(
            "cold_load_ms".to_owned(),
            json::JsonValue::Number(cold_load_ms),
        );
        root.insert(
            "load_check_p50_ms".to_owned(),
            json::JsonValue::Number(percentile(&load_ms, 50)),
        );
        root.insert(
            "load_check_p95_ms".to_owned(),
            json::JsonValue::Number(percentile(&load_ms, 95)),
        );
        root.insert(
            "slice_p50_ms".to_owned(),
            json::JsonValue::Number(percentile(&slice_ms, 50)),
        );
        root.insert(
            "slice_p95_ms".to_owned(),
            json::JsonValue::Number(percentile(&slice_ms, 95)),
        );
        root.insert(
            "slice_target".to_owned(),
            targets
                .sample_port
                .map_or(json::JsonValue::Null, json::JsonValue::Str),
        );
        root.insert(
            "what_if_impact_p50_ms".to_owned(),
            json::JsonValue::Number(percentile(&impact_ms, 50)),
        );
        root.insert(
            "what_if_impact_p95_ms".to_owned(),
            json::JsonValue::Number(percentile(&impact_ms, 95)),
        );
        root.insert(
            "what_if_prove_3var_p50_ms".to_owned(),
            json::JsonValue::Number(percentile(&parallel_ms, 50)),
        );
        root.insert(
            "what_if_prove_3var_p95_ms".to_owned(),
            json::JsonValue::Number(percentile(&parallel_ms, 95)),
        );
        root.insert(
            "what_if_prove_3var_states".to_owned(),
            json::JsonValue::Array(
                parallel_states
                    .iter()
                    .map(|&s| {
                        #[allow(clippy::cast_precision_loss)]
                        json::JsonValue::Number(s as f64)
                    })
                    .collect(),
            ),
        );
        root.insert(
            "lifted_assumptions".to_owned(),
            json::JsonValue::Array(
                targets
                    .default_opt_out_assumptions
                    .iter()
                    .cloned()
                    .map(json::JsonValue::Str)
                    .collect(),
            ),
        );
        root.insert(
            "per_flow_opted_out".to_owned(),
            flow_rows_to_json(&opted_out_rows),
        );
        root.insert(
            "per_flow_defaults_on_early_exit".to_owned(),
            flow_rows_to_json(&early_rows),
        );
        root.insert(
            "per_flow_defaults_on_exhaustive".to_owned(),
            flow_rows_to_json(&exhaustive_rows),
        );
        let _ = writeln!(stdout, "{}", json::JsonValue::Object(root).to_json_string());
        return ExitCode::SUCCESS;
    }

    let _ = writeln!(
        stdout,
        "bench `{}` ({iters} warm iters, warmup={warmup}, flows={}, total_states={total_states}):",
        catalog.manifest.name,
        opted_out_rows.len()
    );
    let _ = writeln!(
        stdout,
        "  cold_load+check       cold={cold_load_ms:.2}ms  p50={:.2}ms  p95={:.2}ms",
        percentile(&load_ms, 50),
        percentile(&load_ms, 95)
    );
    let _ = writeln!(
        stdout,
        "  faro_slice(r=1,port)  p50={:.2}ms  p95={:.2}ms  target={}",
        percentile(&slice_ms, 50),
        percentile(&slice_ms, 95),
        targets.sample_port.as_deref().unwrap_or("<catalog>")
    );
    let _ = writeln!(
        stdout,
        "  what_if(impact,1op)   p50={:.2}ms  p95={:.2}ms",
        percentile(&impact_ms, 50),
        percentile(&impact_ms, 95)
    );
    let _ = writeln!(
        stdout,
        "  what_if(prove,3var)   p50={:.2}ms  p95={:.2}ms  variants={} (parallel) states={parallel_states:?}",
        percentile(&parallel_ms, 50),
        percentile(&parallel_ms, 95),
        parallel_states.len()
    );
    let _ = writeln!(stdout, "  per_flow(opted_out):");
    for r in &opted_out_rows {
        let _ = writeln!(
            stdout,
            "    {:<60} {:<16} states={:<6} p50={:.2}ms  p95={:.2}ms",
            r.flow_fqn, r.status, r.states_explored, r.p50_ms, r.p95_ms
        );
    }
    if !early_rows.is_empty() {
        let _ = writeln!(
            stdout,
            "  per_flow(defaults_on_early_exit, lifted={}):",
            targets.default_opt_out_assumptions.len()
        );
        for r in &early_rows {
            let _ = writeln!(
                stdout,
                "    {:<60} {:<16} states={:<6} p50={:.2}ms  p95={:.2}ms",
                r.flow_fqn, r.status, r.states_explored, r.p50_ms, r.p95_ms
            );
        }
        let _ = writeln!(stdout, "  per_flow(defaults_on_exhaustive):");
        for r in &exhaustive_rows {
            let _ = writeln!(
                stdout,
                "    {:<60} {:<16} states={:<6} p50={:.2}ms  p95={:.2}ms",
                r.flow_fqn, r.status, r.states_explored, r.p50_ms, r.p95_ms
            );
        }
    }
    ExitCode::SUCCESS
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
