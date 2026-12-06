//! Core compiler & verification CLI subcommands (`check`, `prove`, `expand`, `parse`, `fmt`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use faro_engine::catalog::Catalog;
use faro_engine::diag::{Severity, SourceMap};
use faro_engine::json::JsonValue;
use faro_engine::query::OutputFormat;
use faro_engine::query::sensitivity::run_assumption_sensitivity;
use faro_engine::query::what_if::WhatIfDepth;

use crate::{parse_output_format, take_flag_value};

/// Runs `faro check` (`expand` + `E0` + `E1` + `E2a` static checks) on a catalog directory.
pub fn run_check<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let dir = args.first().map_or(".", String::as_str);
    let catalog = match Catalog::load(Path::new(dir)) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let report = faro_engine::check_catalog(&catalog);
    for (rel_path, diag) in &report.diagnostics {
        let rendered = catalog
            .files
            .values()
            .find(|cf| &cf.rel_path == rel_path)
            .map_or_else(
                || {
                    format!(
                        "{rel_path}: {}[{}]: {}",
                        diag.severity, diag.code, diag.message
                    )
                },
                |cf| diag.render(rel_path, &cf.source_map),
            );
        let _ = writeln!(stderr, "{rendered}");
    }

    let errors = report.count(Severity::Error);
    let warnings = report.count(Severity::Warning);
    let _ = writeln!(
        stdout,
        "catalog `{}`: {} namespace(s), digest={}, {} error(s), {} warning(s)",
        catalog.manifest.name,
        catalog.files.len(),
        &report.semantic_digest[..16],
        errors,
        warnings
    );

    if report.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Runs `faro prove` (`E0`–`E3` verification, optional `--vacuity` and `--assumption-sensitivity`).
#[allow(clippy::too_many_lines, clippy::cast_precision_loss)]
pub fn run_prove<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut check_vacuity = false;
    let mut assumption_sensitivity = false;
    let mut format = OutputFormat::Line;
    let mut dir = ".";
    let mut dir_set = false;
    let mut i = 0;
    while i < args.len() {
        let parsed: Result<usize, String> = match args[i].as_str() {
            "--vacuity" => {
                check_vacuity = true;
                Ok(1)
            }
            "--assumption-sensitivity" => {
                assumption_sensitivity = true;
                Ok(1)
            }
            "--format" => take_flag_value(args, i, "--format").and_then(|v| {
                format = parse_output_format(v)?;
                Ok(2)
            }),
            raw if raw.starts_with("--format=") => {
                let v = &raw["--format=".len()..];
                parse_output_format(v).map(|f| {
                    format = f;
                    1
                })
            }
            other if !other.starts_with('-') => {
                if dir_set {
                    Err(format!(
                        "unexpected positional argument `{other}` for `faro prove`"
                    ))
                } else {
                    dir = other;
                    dir_set = true;
                    Ok(1)
                }
            }
            unknown => Err(format!("unknown flag `{unknown}` for `faro prove`")),
        };
        match parsed {
            Ok(step) => i += step,
            Err(msg) => {
                let _ = writeln!(stderr, "error: {msg}");
                return ExitCode::FAILURE;
            }
        }
    }

    let catalog = match Catalog::load(Path::new(dir)) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let options = faro_engine::check::e3::ProofOptions {
        check_vacuity,
        ..faro_engine::check::e3::ProofOptions::default()
    };
    let report = faro_engine::prove_catalog(&catalog, options);
    for (rel_path, diag) in &report.diagnostics {
        let rendered = catalog
            .files
            .values()
            .find(|cf| &cf.rel_path == rel_path)
            .map_or_else(
                || {
                    format!(
                        "{rel_path}: {}[{}]: {}",
                        diag.severity, diag.code, diag.message
                    )
                },
                |cf| diag.render(rel_path, &cf.source_map),
            );
        let _ = writeln!(stderr, "{rendered}");
    }

    let sens_report = assumption_sensitivity.then(|| {
        run_assumption_sensitivity(
            &catalog,
            None,
            WhatIfDepth::Prove,
            options.max_states,
            format,
        )
    });

    for verdict in report.e3.flow_verdicts.values() {
        for cex in &verdict.counterexamples {
            let _ = writeln!(stderr, "  cex [{}]: {}", cex.code, cex.message);
            for (idx, step) in cex.steps.iter().enumerate() {
                let _ = writeln!(
                    stderr,
                    "    {}. [actor {}] {}.{}: {} | {}",
                    idx + 1,
                    step.actor,
                    step.flow,
                    step.step,
                    step.action,
                    step.state_summary
                );
            }
        }
    }

    let errors = report.count(Severity::Error);
    let warnings = report.count(Severity::Warning);

    match format {
        OutputFormat::Line => {
            for verdict in report.e3.flow_verdicts.values() {
                let status = match &verdict.status {
                    faro_engine::check::e3::VerdictStatus::Proved => "PROVED".to_owned(),
                    faro_engine::check::e3::VerdictStatus::Violated => "VIOLATED".to_owned(),
                    faro_engine::check::e3::VerdictStatus::Unknown(r) => format!("UNKNOWN({r})"),
                };
                let _ = writeln!(
                    stdout,
                    "flow {}: {status} (states={}, escalation_share={:.2}, trusted_contracts={}, design_only={})",
                    verdict.flow_fqn,
                    verdict.states_explored,
                    verdict.escalation_share,
                    verdict.trusted_contracts.len(),
                    verdict.design_only_invariants.len(),
                );
            }

            if check_vacuity {
                let killed = report
                    .e3
                    .vacuity
                    .iter()
                    .filter(|v| v.killed_by.is_some())
                    .count();
                let _ = writeln!(
                    stdout,
                    "vacuity: {killed}/{} enforced invariant(s) broken by automatic mutants",
                    report.e3.vacuity.len()
                );
            }

            if let Some(bind) = &report.bindings {
                let c = bind.coverage;
                let _ = writeln!(
                    stdout,
                    "bindings: ports={}/{}, invariants={}/{}, tests={} (code_sync=unverified)",
                    c.bound_ports,
                    c.total_ports,
                    c.bound_invariants,
                    c.total_invariants,
                    c.bound_tests
                );
            }

            let _ = writeln!(
                stdout,
                "prove `{}`: {} flow(s), smt={}, digest={}, {} error(s), {} warning(s)",
                catalog.manifest.name,
                report.e3.flow_verdicts.len(),
                report.smt.solver,
                &report.semantic_digest[..16],
                errors,
                warnings
            );

            if let Some(sens) = &sens_report {
                let _ = write!(stdout, "{}", sens.rendered);
            }
        }
        OutputFormat::Json => {
            let mut root = BTreeMap::new();
            root.insert(
                "catalog".to_owned(),
                JsonValue::Str(catalog.manifest.name.clone()),
            );
            root.insert(
                "semantic_digest".to_owned(),
                JsonValue::Str(report.semantic_digest.clone()),
            );
            root.insert(
                "smt_solver".to_owned(),
                JsonValue::Str(report.smt.solver.clone()),
            );
            root.insert("ok".to_owned(), JsonValue::Bool(report.is_ok()));
            root.insert("errors".to_owned(), JsonValue::Number(errors as f64));
            root.insert("warnings".to_owned(), JsonValue::Number(warnings as f64));

            let flows_js: Vec<JsonValue> = report
                .e3
                .flow_verdicts
                .values()
                .map(|v| {
                    let status = match &v.status {
                        faro_engine::check::e3::VerdictStatus::Proved => "PROVED".to_owned(),
                        faro_engine::check::e3::VerdictStatus::Violated => "VIOLATED".to_owned(),
                        faro_engine::check::e3::VerdictStatus::Unknown(r) => {
                            format!("UNKNOWN({r})")
                        }
                    };
                    let mut fm = BTreeMap::new();
                    fm.insert("flow".to_owned(), JsonValue::Str(v.flow_fqn.clone()));
                    fm.insert("status".to_owned(), JsonValue::Str(status));
                    fm.insert(
                        "states_explored".to_owned(),
                        JsonValue::Number(v.states_explored as f64),
                    );
                    fm.insert(
                        "escalation_share".to_owned(),
                        JsonValue::Number(v.escalation_share),
                    );
                    fm.insert(
                        "trusted_contracts".to_owned(),
                        JsonValue::Array(
                            v.trusted_contracts
                                .iter()
                                .map(|tc| {
                                    JsonValue::Str(format!(
                                        "{}#{}@{}",
                                        tc.port_fqn, tc.outcome, tc.machine
                                    ))
                                })
                                .collect(),
                        ),
                    );
                    fm.insert(
                        "design_only_invariants".to_owned(),
                        JsonValue::Array(
                            v.design_only_invariants
                                .iter()
                                .cloned()
                                .map(JsonValue::Str)
                                .collect(),
                        ),
                    );
                    let cex_js: Vec<JsonValue> = v
                        .counterexamples
                        .iter()
                        .map(|c| {
                            let mut cm = BTreeMap::new();
                            cm.insert("code".to_owned(), JsonValue::Str(c.code.to_owned()));
                            cm.insert("message".to_owned(), JsonValue::Str(c.message.clone()));
                            let steps_js: Vec<JsonValue> = c
                                .steps
                                .iter()
                                .map(|st| {
                                    let mut sm = BTreeMap::new();
                                    sm.insert(
                                        "actor".to_owned(),
                                        JsonValue::Number(st.actor as f64),
                                    );
                                    sm.insert("flow".to_owned(), JsonValue::Str(st.flow.clone()));
                                    sm.insert("step".to_owned(), JsonValue::Str(st.step.clone()));
                                    sm.insert(
                                        "action".to_owned(),
                                        JsonValue::Str(st.action.clone()),
                                    );
                                    sm.insert(
                                        "state_summary".to_owned(),
                                        JsonValue::Str(st.state_summary.clone()),
                                    );
                                    JsonValue::Object(sm)
                                })
                                .collect();
                            cm.insert("steps".to_owned(), JsonValue::Array(steps_js));
                            JsonValue::Object(cm)
                        })
                        .collect();
                    fm.insert("counterexamples".to_owned(), JsonValue::Array(cex_js));
                    JsonValue::Object(fm)
                })
                .collect();
            root.insert("flows".to_owned(), JsonValue::Array(flows_js));

            let diags_js: Vec<JsonValue> = report
                .diagnostics
                .iter()
                .map(|(f, d)| {
                    let mut dm = BTreeMap::new();
                    dm.insert("file".to_owned(), JsonValue::Str(f.clone()));
                    dm.insert(
                        "severity".to_owned(),
                        JsonValue::Str(d.severity.to_string()),
                    );
                    dm.insert("code".to_owned(), JsonValue::Str(d.code.to_owned()));
                    dm.insert("message".to_owned(), JsonValue::Str(d.message.clone()));
                    JsonValue::Object(dm)
                })
                .collect();
            root.insert("diagnostics".to_owned(), JsonValue::Array(diags_js));

            if check_vacuity {
                let killed = report
                    .e3
                    .vacuity
                    .iter()
                    .filter(|v| v.killed_by.is_some())
                    .count();
                let entries: Vec<JsonValue> = report
                    .e3
                    .vacuity
                    .iter()
                    .map(|v| {
                        let mut vm = BTreeMap::new();
                        vm.insert(
                            "invariant".to_owned(),
                            JsonValue::Str(v.invariant_fqn.clone()),
                        );
                        vm.insert(
                            "killed_by".to_owned(),
                            v.killed_by
                                .as_ref()
                                .map_or(JsonValue::Null, |k| JsonValue::Str(k.clone())),
                        );
                        JsonValue::Object(vm)
                    })
                    .collect();
                let mut vac_obj = BTreeMap::new();
                vac_obj.insert(
                    "total".to_owned(),
                    JsonValue::Number(report.e3.vacuity.len() as f64),
                );
                vac_obj.insert("killed".to_owned(), JsonValue::Number(killed as f64));
                vac_obj.insert("entries".to_owned(), JsonValue::Array(entries));
                root.insert("vacuity".to_owned(), JsonValue::Object(vac_obj));
            }

            if let Some(bind) = &report.bindings {
                let c = bind.coverage;
                let mut b_obj = BTreeMap::new();
                b_obj.insert(
                    "files".to_owned(),
                    JsonValue::Array(bind.files.iter().cloned().map(JsonValue::Str).collect()),
                );
                b_obj.insert(
                    "bound_ports".to_owned(),
                    JsonValue::Number(c.bound_ports as f64),
                );
                b_obj.insert(
                    "total_ports".to_owned(),
                    JsonValue::Number(c.total_ports as f64),
                );
                b_obj.insert(
                    "bound_invariants".to_owned(),
                    JsonValue::Number(c.bound_invariants as f64),
                );
                b_obj.insert(
                    "total_invariants".to_owned(),
                    JsonValue::Number(c.total_invariants as f64),
                );
                b_obj.insert(
                    "design_only_invariants".to_owned(),
                    JsonValue::Number(c.design_only_invariants as f64),
                );
                b_obj.insert(
                    "bound_tests".to_owned(),
                    JsonValue::Number(c.bound_tests as f64),
                );
                b_obj.insert(
                    "code_sync".to_owned(),
                    JsonValue::Str("unverified".to_owned()),
                );
                root.insert("bindings".to_owned(), JsonValue::Object(b_obj));
            }

            if let Some(sens) = &sens_report {
                root.insert("assumption_sensitivity".to_owned(), sens.to_json());
            }

            let _ = writeln!(stdout, "{}", JsonValue::Object(root).to_json_string());
        }
    }

    if report.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Runs `faro expand`, printing the deterministic library-expanded Core Kernel `.faro` source.
pub fn run_expand<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let dir = args.first().map_or(".", String::as_str);
    let filter_ns = args.get(1).map(String::as_str);
    let catalog = match Catalog::load(Path::new(dir)) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let expanded = faro_engine::expand_catalog(&catalog);
    let mut has_errors = false;
    for (rel_path, diag) in &expanded.diagnostics {
        if diag.severity == Severity::Error {
            has_errors = true;
        }
        let rendered = catalog
            .files
            .values()
            .find(|cf| &cf.rel_path == rel_path)
            .map_or_else(
                || {
                    format!(
                        "{rel_path}: {}[{}]: {}",
                        diag.severity, diag.code, diag.message
                    )
                },
                |cf| diag.render(rel_path, &cf.source_map),
            );
        let _ = writeln!(stderr, "{rendered}");
    }
    if has_errors {
        return ExitCode::FAILURE;
    }

    let mut printed = 0usize;
    for (ns, cf) in &expanded.catalog.files {
        if let Some(target) = filter_ns
            && ns != target
        {
            continue;
        }
        let _ = writeln!(stdout, "// === {ns} ({}) ===", cf.rel_path);
        let _ = write!(stdout, "{}", faro_engine::fmt::format_file(&cf.file));
        printed += 1;
    }

    if printed == 0 {
        let _ = writeln!(
            stderr,
            "error: namespace `{}` not found in catalog",
            filter_ns.unwrap_or("")
        );
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// Runs `faro parse` across one or more `.faro` files or directories.
pub fn run_parse<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let files = match collect_faro_files(args) {
        Ok(files) if !files.is_empty() => files,
        Ok(_) => {
            let _ = writeln!(stderr, "error: no .faro files found");
            return ExitCode::FAILURE;
        }
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let mut had_error = false;
    let mut item_count = 0usize;
    for path in &files {
        let display = path.display().to_string();
        let Ok(src) = fs::read_to_string(path) else {
            let _ = writeln!(stderr, "error: failed to read {display}");
            had_error = true;
            continue;
        };
        let parsed = faro_engine::parse_file(&src);
        let sm = SourceMap::new(&src);
        for diag in &parsed.diagnostics {
            let _ = writeln!(stderr, "{}", diag.render(&display, &sm));
            had_error = true;
        }
        if let Some(file) = parsed.value {
            item_count += file.entries.len();
        }
    }
    if had_error {
        return ExitCode::FAILURE;
    }
    let _ = writeln!(
        stdout,
        "parsed {} file(s), {} top-level entries, 0 errors",
        files.len(),
        item_count
    );
    ExitCode::SUCCESS
}

/// Runs `faro fmt` (or `faro fmt --check`) across one or more `.faro` files or directories.
pub fn run_fmt<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut check_only = false;
    let mut paths = Vec::new();
    for arg in args {
        if arg == "--check" {
            check_only = true;
        } else {
            paths.push(arg.clone());
        }
    }

    let files = match collect_faro_files(&paths) {
        Ok(files) if !files.is_empty() => files,
        Ok(_) => {
            let _ = writeln!(stderr, "error: no .faro files found");
            return ExitCode::FAILURE;
        }
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let mut had_error = false;
    let mut changed = 0usize;
    for path in &files {
        let display = path.display().to_string();
        let Ok(src) = fs::read_to_string(path) else {
            let _ = writeln!(stderr, "error: failed to read {display}");
            had_error = true;
            continue;
        };
        match faro_engine::format_source(&src) {
            Ok(formatted) => {
                if formatted != src {
                    changed += 1;
                    if check_only {
                        let _ = writeln!(stderr, "unformatted: {display}");
                        had_error = true;
                    } else if fs::write(path, formatted).is_err() {
                        let _ = writeln!(stderr, "error: failed to write {display}");
                        had_error = true;
                    }
                }
            }
            Err(diags) => {
                let sm = SourceMap::new(&src);
                for diag in &diags {
                    let _ = writeln!(stderr, "{}", diag.render(&display, &sm));
                }
                had_error = true;
            }
        }
    }

    if had_error {
        return ExitCode::FAILURE;
    }
    let _ = writeln!(
        stdout,
        "formatted {} file(s) ({changed} changed)",
        files.len()
    );
    ExitCode::SUCCESS
}

fn collect_faro_files(inputs: &[String]) -> Result<Vec<PathBuf>, String> {
    let mut set = BTreeSet::new();
    for raw in inputs {
        let path = Path::new(raw);
        if !path.exists() {
            return Err(format!("path does not exist: {raw}"));
        }
        if path.is_file() {
            set.insert(path.to_path_buf());
        } else if path.is_dir() {
            walk_faro_dir(path, &mut set)?;
        }
    }
    Ok(set.into_iter().collect())
}

fn walk_faro_dir(dir: &Path, out: &mut BTreeSet<PathBuf>) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|e| format!("failed to read {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("directory entry error: {e}"))?;
        let path = entry.path();
        if path.is_dir() {
            walk_faro_dir(&path, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("faro") {
            out.insert(path);
        }
    }
    Ok(())
}
