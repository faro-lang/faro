//! Thin CLI subcommands for deterministic offline HTML & Mermaid rendering
//! (`faro render` and `faro proposal render`).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_engine::catalog::Catalog;
use faro_engine::query::packet::sanitize_artifact_stem;
use faro_engine::query::propose::{ProposalStatus, load_proposal_by_id, proposal_html_rel_path};
use faro_engine::query::render::{
    RenderFormat, RenderLens, RenderRequest, render_catalog, render_proposal,
};
use faro_engine::query::short_digest;

use crate::take_flag_value;

static CLI_TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

/// Runs `faro render [catalog_dir] [flags]`.
#[allow(clippy::too_many_lines)]
pub fn run_render_cmd<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut dir = ".";
    let mut dir_set = false;
    let mut proposal_id: Option<String> = None;
    let mut out_path: Option<String> = None;
    let mut req = RenderRequest::default();

    let mut i = 0;
    while i < args.len() {
        let parsed: Result<usize, String> = match args[i].as_str() {
            "--proposal" => take_flag_value(args, i, "--proposal").map(|v| {
                proposal_id = Some(v.to_owned());
                2
            }),
            flag @ ("--target" | "-t") => take_flag_value(args, i, flag).map(|v| {
                req.targets.push(v.to_owned());
                2
            }),
            "--ns" => take_flag_value(args, i, "--ns").map(|v| {
                req.default_ns = Some(v.to_owned());
                2
            }),
            "--lens" => take_flag_value(args, i, "--lens").and_then(|v| {
                req.lens = RenderLens::parse(v).ok_or_else(|| {
                    format!(
                        "invalid `--lens` value `{v}` (expected `all`, `topology`, `contracts`, or `flows`)"
                    )
                })?;
                Ok(2)
            }),
            "--format" => take_flag_value(args, i, "--format").and_then(|v| {
                req.format = RenderFormat::parse(v).ok_or_else(|| {
                    format!("invalid `--format` value `{v}` (expected `html` or `mermaid`)")
                })?;
                Ok(2)
            }),
            "--no-prove" => {
                req.prove = false;
                Ok(1)
            }
            "--max-states" => take_flag_value(args, i, "--max-states").and_then(|v| {
                let ms: usize = v
                    .parse()
                    .ok()
                    .filter(|&n| n >= 1)
                    .ok_or_else(|| format!("invalid `--max-states` value `{v}`"))?;
                req.max_states = ms;
                Ok(2)
            }),
            "--out" | "-o" => take_flag_value(args, i, args[i].as_str()).map(|v| {
                out_path = Some(v.to_owned());
                2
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
            unknown => Err(format!("unknown flag `{unknown}` for `faro render`")),
        };
        match parsed {
            Ok(step) => i += step,
            Err(msg) => {
                let _ = writeln!(stderr, "error: {msg}");
                return ExitCode::FAILURE;
            }
        }
    }

    execute_render(
        dir,
        proposal_id.as_deref(),
        out_path.as_deref(),
        &req,
        stdout,
        stderr,
    )
}

/// Runs `faro proposal render <P-nnnn> [catalog_dir] [flags]`.
pub fn run_proposal_render_cmd<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut id: Option<String> = None;
    let mut dir = ".";
    let mut dir_set = false;
    let mut out_path: Option<String> = None;
    let mut req = RenderRequest::default();

    let mut i = 0;
    while i < args.len() {
        let parsed: Result<usize, String> = match args[i].as_str() {
            "--lens" => take_flag_value(args, i, "--lens").and_then(|v| {
                req.lens = RenderLens::parse(v).ok_or_else(|| {
                    format!(
                        "invalid `--lens` value `{v}` (expected `all`, `topology`, `contracts`, or `flows`)"
                    )
                })?;
                Ok(2)
            }),
            "--format" => take_flag_value(args, i, "--format").and_then(|v| {
                req.format = RenderFormat::parse(v).ok_or_else(|| {
                    format!("invalid `--format` value `{v}` (expected `html` or `mermaid`)")
                })?;
                Ok(2)
            }),
            "--no-prove" => {
                req.prove = false;
                Ok(1)
            }
            "--max-states" => take_flag_value(args, i, "--max-states").and_then(|v| {
                let ms: usize = v
                    .parse()
                    .ok()
                    .filter(|&n| n >= 1)
                    .ok_or_else(|| format!("invalid `--max-states` value `{v}`"))?;
                req.max_states = ms;
                Ok(2)
            }),
            "--out" | "-o" => take_flag_value(args, i, args[i].as_str()).map(|v| {
                out_path = Some(v.to_owned());
                2
            }),
            other if !other.starts_with('-') => {
                if id.is_none() {
                    id = Some(other.to_owned());
                    Ok(1)
                } else if !dir_set {
                    dir = other;
                    dir_set = true;
                    Ok(1)
                } else {
                    Err(format!("unexpected positional argument `{other}`"))
                }
            }
            unknown => Err(format!(
                "unknown flag `{unknown}` for `faro proposal render`"
            )),
        };
        match parsed {
            Ok(step) => i += step,
            Err(msg) => {
                let _ = writeln!(stderr, "error: {msg}");
                return ExitCode::FAILURE;
            }
        }
    }

    let Some(prop_id) = id else {
        let _ = writeln!(
            stderr,
            "error: missing proposal ID for `faro proposal render`"
        );
        return ExitCode::FAILURE;
    };

    execute_render(
        dir,
        Some(&prop_id),
        out_path.as_deref(),
        &req,
        stdout,
        stderr,
    )
}

#[allow(clippy::too_many_lines)]
fn execute_render<Out: Write, Err: Write>(
    dir: &str,
    proposal_id: Option<&str>,
    out_path: Option<&str>,
    req: &RenderRequest,
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    if let Some(p) = out_path
        && p != "-"
        && Path::new(p)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("faro"))
    {
        let _ = writeln!(
            stderr,
            "error E_INVALID_REQUEST: `--out` path `{p}` must not end in `.faro` (refusing to overwrite normative spec files)"
        );
        return ExitCode::FAILURE;
    }

    let catalog_dir = match Catalog::find_dir(Path::new(dir)) {
        Ok(d) => d,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };

    // Validate `--proposal` mutual exclusion before checking Approved-HTML overwrite protection.
    if proposal_id.is_some() && (!req.targets.is_empty() || req.default_ns.is_some()) {
        let _ = writeln!(
            stderr,
            "error E_INVALID_REQUEST: `--proposal` cannot be combined with `--target` or `--ns`; proposal renders always scope to the full proposal diff"
        );
        return ExitCode::FAILURE;
    }

    // Guard against silently overwriting an Approved proposal's pre-approval diff HTML.
    if let Some(pid) = proposal_id
        && req.format == RenderFormat::Html
        && out_path.is_none()
        && let Ok(record) = load_proposal_by_id(&catalog_dir, pid)
        && record.status == ProposalStatus::Approved
    {
        let default_html = catalog_dir.join(proposal_html_rel_path(pid));
        if default_html.is_file() {
            let _ = writeln!(
                stderr,
                "error E_WOULD_OVERWRITE_APPROVED_HTML: `{}` preserves the pre-approval diff for approved proposal `{pid}`; pass `--out <path>` or `--out -` to write a post-approval view",
                proposal_html_rel_path(pid)
            );
            return ExitCode::FAILURE;
        }
    }

    let rendered = if let Some(pid) = proposal_id {
        match render_proposal(&catalog_dir, pid, req) {
            Ok(r) => r,
            Err(err) => {
                let _ = writeln!(stderr, "error {}: {}", err.code, err.message);
                return ExitCode::FAILURE;
            }
        }
    } else {
        let catalog = match Catalog::load(&catalog_dir) {
            Ok(c) => c,
            Err(msg) => {
                let _ = writeln!(stderr, "error: {msg}");
                return ExitCode::FAILURE;
            }
        };
        match render_catalog(&catalog, req) {
            Ok(r) => r,
            Err(err) => {
                let _ = writeln!(stderr, "error {}: {}", err.code, err.message);
                return ExitCode::FAILURE;
            }
        }
    };

    // Determine output destination.
    let dest: Option<PathBuf> = match out_path {
        Some("-") => None,
        Some(p) => Some(PathBuf::from(p)),
        None => match req.format {
            RenderFormat::Mermaid => None,
            RenderFormat::Html => Some(proposal_id.map_or_else(
                || {
                    if !req.targets.is_empty() {
                        let stem =
                            sanitize_artifact_stem(None, req.targets.first().map(String::as_str));
                        catalog_dir
                            .join(".faro")
                            .join("out")
                            .join(format!("{stem}.html"))
                    } else if let Some(ns) = req.default_ns.as_deref() {
                        let stem = sanitize_artifact_stem(None, Some(ns));
                        catalog_dir
                            .join(".faro")
                            .join("out")
                            .join(format!("{stem}.html"))
                    } else {
                        catalog_dir
                            .join(".faro")
                            .join("out")
                            .join("architecture.html")
                    }
                },
                |pid| catalog_dir.join(proposal_html_rel_path(pid)),
            )),
        },
    };

    if let Some(path) = dest {
        if let Err(msg) = atomic_write_file(&path, rendered.output.as_bytes()) {
            let _ = writeln!(stderr, "error E_IO: {msg}");
            return ExitCode::FAILURE;
        }
        let base7 = short_digest(&rendered.base_digest);
        let trunc = if rendered.truncated {
            " truncated=true"
        } else {
            ""
        };
        let _ = writeln!(
            stdout,
            "rendered {} to {} ({} bytes, base={base7}, verdict={}, lens={}{trunc})",
            rendered.format.as_str(),
            path.display(),
            rendered.output.len(),
            rendered.verdict_summary,
            rendered.lens.as_str()
        );
    } else {
        let _ = write!(stdout, "{}", rendered.output);
        if !rendered.output.ends_with('\n') {
            let _ = writeln!(stdout);
        }
    }

    ExitCode::SUCCESS
}

fn atomic_write_file(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|e| format!("failed to create directory `{}`: {e}", parent.display()))?;
    let fname = target
        .file_name()
        .map_or_else(|| "render".to_owned(), |s| s.to_string_lossy().into_owned());
    let pid = std::process::id();
    let seq = CLI_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{fname}.tmp.{pid}.{seq}"));
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| format!("failed to create temp file `{}`: {e}", tmp.display()))?;
    let res = f.write_all(bytes).and_then(|()| f.flush());
    drop(f);
    if let Err(e) = res {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "failed to write temp file `{}`: {e}",
            tmp.display()
        ));
    }
    if let Err(e) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("failed to replace `{}`: {e}", target.display()));
    }
    Ok(())
}
