//! Human proposal review CLI subcommands (`proposal list|show|approve|reject`).

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use faro_engine::catalog::Catalog;
use faro_engine::query::propose::{
    ApproveOptions, ProposalStatus, approve_proposal, list_proposals, proposal_html_rel_path,
    reject_proposal, show_proposal,
};
use faro_engine::query::{OutputFormat, short_digest};

use crate::cmd_render::run_proposal_render_cmd;
use crate::{json, parse_output_format, take_flag_value};

pub fn run_proposal_cmd<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    match args.first().map(String::as_str) {
        Some("list") => run_proposal_list(&args[1..], stdout, stderr),
        Some("show") => run_proposal_show(&args[1..], stdout, stderr),
        Some("render") => run_proposal_render_cmd(&args[1..], stdout, stderr),
        Some("approve") => run_proposal_approve(&args[1..], stdout, stderr),
        Some("reject") => run_proposal_reject(&args[1..], stdout, stderr),
        other => {
            let _ = writeln!(
                stderr,
                "error: unknown `faro proposal` subcommand `{}` (expected list|show|render|approve|reject)",
                other.unwrap_or("<missing>")
            );
            ExitCode::FAILURE
        }
    }
}

fn resolve_catalog_dir(dir: &str) -> Result<PathBuf, String> {
    Catalog::find_dir(Path::new(dir))
}

#[allow(clippy::too_many_lines)]
fn run_proposal_list<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut dir = ".";
    let mut dir_set = false;
    let mut status_filter: Option<ProposalStatus> = None;
    let mut format = OutputFormat::Line;
    let mut i = 0;
    while i < args.len() {
        let parsed: Result<usize, String> = match args[i].as_str() {
            "--status" => take_flag_value(args, i, "--status").and_then(|v| {
                status_filter = match v {
                    "all" => None,
                    other => Some(ProposalStatus::parse(other).ok_or_else(|| {
                        format!(
                            "invalid `--status` value `{other}` (expected pending|approved|rejected|all)"
                        )
                    })?),
                };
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
            unknown => Err(format!("unknown flag `{unknown}` for `faro proposal list`")),
        };
        match parsed {
            Ok(step) => i += step,
            Err(msg) => {
                let _ = writeln!(stderr, "error: {msg}");
                return ExitCode::FAILURE;
            }
        }
    }

    let catalog_dir = match resolve_catalog_dir(dir) {
        Ok(d) => d,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };
    let listed = match list_proposals(&catalog_dir, status_filter) {
        Ok(l) => l,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };

    match format {
        OutputFormat::Line => {
            if listed.proposals.is_empty() {
                let _ = writeln!(stdout, "no proposals found");
            } else {
                for p in &listed.proposals {
                    let b7 = short_digest(&p.base_digest);
                    let a7 = short_digest(&p.digest_after);
                    let _ = writeln!(
                        stdout,
                        "{}  {:<8}  base={b7} -> {a7}  verdict={}  norm={}  \"{}\"",
                        p.id,
                        p.status.as_str(),
                        p.verdict_after,
                        p.normative_changes,
                        p.title
                    );
                }
            }
            for (fname, err) in &listed.errors {
                let _ = writeln!(stderr, "error: corrupt proposal `{fname}`: {err}");
            }
        }
        OutputFormat::Json => {
            let mut root = BTreeMap::new();
            root.insert(
                "proposals".to_owned(),
                json::JsonValue::Array(
                    listed
                        .proposals
                        .iter()
                        .map(faro_engine::query::propose::ProposalRecord::to_json)
                        .collect(),
                ),
            );
            root.insert(
                "errors".to_owned(),
                json::JsonValue::Array(
                    listed
                        .errors
                        .iter()
                        .map(|(f, e)| {
                            let mut m = BTreeMap::new();
                            m.insert("file".to_owned(), json::JsonValue::Str(f.clone()));
                            m.insert("error".to_owned(), json::JsonValue::Str(e.clone()));
                            json::JsonValue::Object(m)
                        })
                        .collect(),
                ),
            );
            let _ = writeln!(stdout, "{}", json::JsonValue::Object(root).to_json_string());
        }
    }

    if listed.errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[allow(clippy::too_many_lines)]
fn run_proposal_show<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut id: Option<&str> = None;
    let mut dir = ".";
    let mut dir_set = false;
    let mut format = OutputFormat::Line;
    let mut i = 0;
    while i < args.len() {
        let parsed: Result<usize, String> = match args[i].as_str() {
            "--format" => take_flag_value(args, i, "--format").and_then(|v| {
                format = parse_output_format(v)?;
                Ok(2)
            }),
            other if !other.starts_with('-') => {
                if id.is_none() {
                    id = Some(other);
                    Ok(1)
                } else if !dir_set {
                    dir = other;
                    dir_set = true;
                    Ok(1)
                } else {
                    Err(format!("unexpected positional argument `{other}`"))
                }
            }
            unknown => Err(format!("unknown flag `{unknown}` for `faro proposal show`")),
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
            "error: missing proposal ID for `faro proposal show`"
        );
        return ExitCode::FAILURE;
    };
    let catalog_dir = match resolve_catalog_dir(dir) {
        Ok(d) => d,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };
    let shown = match show_proposal(&catalog_dir, prop_id) {
        Ok(s) => s,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let html_rel = proposal_html_rel_path(&shown.record.id);
    let html_exists = catalog_dir.join(&html_rel).is_file();
    match format {
        OutputFormat::Line => {
            let rec = &shown.record;
            let b7 = short_digest(&rec.base_digest);
            let a7 = short_digest(&rec.digest_after);
            let _ = writeln!(stdout, "Proposal {} [{}]", rec.id, rec.status.as_str());
            let _ = writeln!(stdout, "Title: {}", rec.title);
            if html_exists {
                let _ = writeln!(stdout, "HTML: {html_rel}");
            }
            if !rec.rationale.is_empty() {
                let _ = writeln!(stdout, "Rationale: {}", rec.rationale);
            }
            let _ = writeln!(
                stdout,
                "Base: {b7} -> After: {a7} (verdict: {}, delta_block={}, total_errors={}, warn={}, esc={}/{}, normative_changes={})",
                rec.verdict_after,
                rec.block_count,
                rec.total_errors,
                rec.warn_count,
                rec.escalated_exits,
                rec.terminal_exits,
                rec.normative_changes
            );
            if let Some(note) = &rec.decision_note {
                let _ = writeln!(stdout, "Decision note: {note}");
            }
            if let Some(warn) = &shown.stale_warning {
                let _ = writeln!(stdout, "Warning: {warn}");
            }
            if !rec.findings.is_empty() {
                let _ = writeln!(stdout, "Findings ({}):", rec.findings.len());
                for f in &rec.findings {
                    let _ = writeln!(
                        stdout,
                        "  {} [{}] {} ({}): {}",
                        f.id, f.severity, f.code, f.location, f.message
                    );
                    for step in &f.cex {
                        let _ = writeln!(stdout, "    cex: {step}");
                    }
                }
            }
            if !rec.open_questions.is_empty() {
                let _ = writeln!(stdout, "Open questions:");
                for (idx, q) in rec.open_questions.iter().enumerate() {
                    let _ = writeln!(stdout, "  {}. {q}", idx + 1);
                }
            }
            let _ = writeln!(stdout, "Ops ({}):", rec.ops.len());
            for (idx, op) in rec.ops.iter().enumerate() {
                let _ = writeln!(stdout, "  {}. {op}", idx + 1);
            }
            for (rel, diff_text) in &shown.unified_diffs {
                let _ = writeln!(stdout, "Diff ({rel}):");
                let _ = write!(stdout, "{diff_text}");
            }
        }
        OutputFormat::Json => {
            let mut root = BTreeMap::new();
            root.insert("proposal".to_owned(), shown.record.to_json());
            let mut diffs = BTreeMap::new();
            for (k, v) in &shown.unified_diffs {
                diffs.insert(k.clone(), json::JsonValue::Str(v.clone()));
            }
            root.insert("unified_diffs".to_owned(), json::JsonValue::Object(diffs));
            root.insert(
                "stale_warning".to_owned(),
                shown
                    .stale_warning
                    .as_ref()
                    .map_or(json::JsonValue::Null, |s| json::JsonValue::Str(s.clone())),
            );
            root.insert(
                "html_url".to_owned(),
                if html_exists {
                    json::JsonValue::Str(html_rel)
                } else {
                    json::JsonValue::Null
                },
            );
            let _ = writeln!(stdout, "{}", json::JsonValue::Object(root).to_json_string());
        }
    }
    ExitCode::SUCCESS
}

#[allow(clippy::too_many_lines)]
fn run_proposal_approve<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut id: Option<&str> = None;
    let mut dir = ".";
    let mut dir_set = false;
    let mut opts = ApproveOptions::default();
    let mut format = OutputFormat::Line;
    let mut i = 0;
    while i < args.len() {
        let parsed: Result<usize, String> = match args[i].as_str() {
            "--force" => {
                opts.force = true;
                Ok(1)
            }
            "--note" => take_flag_value(args, i, "--note").map(|v| {
                opts.note = Some(v.to_owned());
                2
            }),
            "--max-states" => take_flag_value(args, i, "--max-states").and_then(|v| {
                let ms: usize = v
                    .parse()
                    .ok()
                    .filter(|&n| n >= 1)
                    .ok_or_else(|| format!("invalid `--max-states` value `{v}`"))?;
                opts.max_states = ms;
                Ok(2)
            }),
            "--format" => take_flag_value(args, i, "--format").and_then(|v| {
                format = parse_output_format(v)?;
                Ok(2)
            }),
            other if !other.starts_with('-') => {
                if id.is_none() {
                    id = Some(other);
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
                "unknown flag `{unknown}` for `faro proposal approve`"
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
            "error: missing proposal ID for `faro proposal approve`"
        );
        return ExitCode::FAILURE;
    };
    let catalog_dir = match resolve_catalog_dir(dir) {
        Ok(d) => d,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };
    match approve_proposal(&catalog_dir, prop_id, &opts) {
        Ok(out) => {
            match format {
                OutputFormat::Line => {
                    let b7 = short_digest(&out.record.base_digest);
                    let a7 = short_digest(&out.record.digest_after);
                    let _ = writeln!(
                        stdout,
                        "approved {} (base={b7} -> {a7}), updated {} file(s): {}",
                        out.record.id,
                        out.updated_files.len(),
                        out.updated_files.join(", ")
                    );
                }
                OutputFormat::Json => {
                    let mut root = BTreeMap::new();
                    root.insert("proposal".to_owned(), out.record.to_json());
                    root.insert(
                        "updated_files".to_owned(),
                        json::JsonValue::Array(
                            out.updated_files
                                .iter()
                                .cloned()
                                .map(json::JsonValue::Str)
                                .collect(),
                        ),
                    );
                    let _ = writeln!(stdout, "{}", json::JsonValue::Object(root).to_json_string());
                }
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            let _ = writeln!(stderr, "error {}: {}", err.code, err.message);
            ExitCode::FAILURE
        }
    }
}

fn run_proposal_reject<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut id: Option<&str> = None;
    let mut dir = ".";
    let mut dir_set = false;
    let mut reason: Option<String> = None;
    let mut format = OutputFormat::Line;
    let mut i = 0;
    while i < args.len() {
        let parsed: Result<usize, String> = match args[i].as_str() {
            "--reason" | "--note" => take_flag_value(args, i, args[i].as_str()).map(|v| {
                reason = Some(v.to_owned());
                2
            }),
            "--format" => take_flag_value(args, i, "--format").and_then(|v| {
                format = parse_output_format(v)?;
                Ok(2)
            }),
            other if !other.starts_with('-') => {
                if id.is_none() {
                    id = Some(other);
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
                "unknown flag `{unknown}` for `faro proposal reject`"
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
            "error: missing proposal ID for `faro proposal reject`"
        );
        return ExitCode::FAILURE;
    };
    let catalog_dir = match resolve_catalog_dir(dir) {
        Ok(d) => d,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };
    match reject_proposal(&catalog_dir, prop_id, reason.as_deref()) {
        Ok(rec) => {
            match format {
                OutputFormat::Line => {
                    let note = rec
                        .decision_note
                        .as_deref()
                        .map_or_else(String::new, |r| format!(" ({r})"));
                    let _ = writeln!(stdout, "rejected {}{note}", rec.id);
                }
                OutputFormat::Json => {
                    let _ = writeln!(stdout, "{}", rec.to_json().to_json_string());
                }
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            let _ = writeln!(stderr, "error {}: {}", err.code, err.message);
            ExitCode::FAILURE
        }
    }
}
