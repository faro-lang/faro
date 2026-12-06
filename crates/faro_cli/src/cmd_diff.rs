//! Standalone catalog diff CLI subcommand (`faro diff <catalog_a> <catalog_b>`).

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use faro_engine::catalog::Catalog;
use faro_engine::query::diff::{DiffRequest, diff_catalogs};
use faro_engine::query::what_if::WhatIfDepth;

use crate::{parse_output_format, take_flag_value};

/// Runs `faro diff <catalog_a> <catalog_b>`, comparing structural, verdict, relaxation, and
/// trust-anchor deltas across two catalog directories.
#[allow(clippy::too_many_lines)]
pub fn run_diff_cmd<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut dir_a: Option<&str> = None;
    let mut dir_b: Option<&str> = None;
    let mut req = DiffRequest::default();
    let mut fail_on_regression = false;

    let mut i = 0;
    while i < args.len() {
        let parsed: Result<usize, String> = match args[i].as_str() {
            "--depth" => take_flag_value(args, i, "--depth").and_then(|v| {
                req.depth = match v {
                    "impact" => WhatIfDepth::Impact,
                    "prove" => WhatIfDepth::Prove,
                    other => {
                        return Err(format!(
                            "invalid `--depth` value `{other}` (expected `impact` or `prove`)"
                        ));
                    }
                };
                Ok(2)
            }),
            "--max-states" => take_flag_value(args, i, "--max-states").and_then(|v| {
                let ms: usize =
                    v.parse().ok().filter(|&n| n >= 1).ok_or_else(|| {
                        format!("invalid `--max-states` value `{v}` (expected >= 1)")
                    })?;
                req.max_states = ms;
                Ok(2)
            }),
            "--max-tokens" => take_flag_value(args, i, "--max-tokens").and_then(|v| {
                let mt: usize = v
                    .parse()
                    .map_err(|_| format!("invalid `--max-tokens` value `{v}`"))?;
                req.max_tokens = mt;
                Ok(2)
            }),
            "--format" => take_flag_value(args, i, "--format").and_then(|v| {
                req.format = parse_output_format(v)?;
                Ok(2)
            }),
            "--unified" => {
                req.include_unified_diffs = true;
                Ok(1)
            }
            "--fail-on-regression" => {
                fail_on_regression = true;
                Ok(1)
            }
            other if !other.starts_with('-') => {
                if dir_a.is_none() {
                    dir_a = Some(other);
                    Ok(1)
                } else if dir_b.is_none() {
                    dir_b = Some(other);
                    Ok(1)
                } else {
                    Err(format!("unexpected positional argument `{other}`"))
                }
            }
            unknown => Err(format!("unknown flag `{unknown}` for `faro diff`")),
        };
        match parsed {
            Ok(step) => i += step,
            Err(msg) => {
                let _ = writeln!(stderr, "error: {msg}");
                return ExitCode::FAILURE;
            }
        }
    }

    let (Some(path_a), Some(path_b)) = (dir_a, dir_b) else {
        let _ = writeln!(
            stderr,
            "error: `faro diff` requires two catalog directories: `faro diff <catalog_a> <catalog_b>`"
        );
        return ExitCode::FAILURE;
    };

    let cat_a = match Catalog::load(Path::new(path_a)) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(stderr, "error: failed to load `{path_a}`: {msg}");
            return ExitCode::FAILURE;
        }
    };
    let cat_b = match Catalog::load(Path::new(path_b)) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(stderr, "error: failed to load `{path_b}`: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let res = diff_catalogs(&cat_a, &cat_b, &req);
    let _ = write!(stdout, "{}", res.rendered);
    if !res.rendered.ends_with('\n') {
        let _ = writeln!(stdout);
    }

    if res.budget_error {
        return ExitCode::FAILURE;
    }
    if fail_on_regression && res.report.as_ref().is_some_and(|r| r.has_regression) {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
