//! Agent workbench CLI subcommands (`slice`, `what-if`, `propose`, `packet`, `mcp`).

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use faro_engine::catalog::Catalog;
use faro_engine::query::packet::{PacketFormat, PacketRequest};
use faro_engine::query::pool::{PoolConfig, WorkbenchPool};
use faro_engine::query::propose::{
    ApprovalMode, ProposalEvidence, ProposeRequest, SaveWhatIfRequest, save_what_if_proposal,
};
use faro_engine::query::slice::{SliceRequest, SliceView};
use faro_engine::query::what_if::{
    CheckRepairsMode, MIN_WHAT_IF_TOKENS, WhatIfDepth, WhatIfRequest, append_saved_proposal_json,
};
use faro_engine::query::{OutputFormat, WorkbenchSession, estimate_tokens};

use crate::{mcp, parse_output_format, take_flag_value};

const SAVE_PROPOSAL_BUDGET_RESERVE: usize = 64;

/// Runs `faro slice`, extracting a token-budgeted architectural neighborhood slice.
pub fn run_slice_cmd<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut dir = ".";
    let mut dir_set = false;
    let mut req = SliceRequest::default();
    let mut i = 0;
    while i < args.len() {
        let parsed: Result<usize, String> = match args[i].as_str() {
            flag @ ("--target" | "-t") => take_flag_value(args, i, flag).map(|v| {
                req.targets.push(v.to_owned());
                2
            }),
            "--ns" => take_flag_value(args, i, "--ns").map(|v| {
                req.default_ns = Some(v.to_owned());
                2
            }),
            "--radius" => take_flag_value(args, i, "--radius").and_then(|v| {
                let r: usize = v
                    .parse()
                    .map_err(|_| format!("invalid `--radius` value `{v}`"))?;
                if r > 2 {
                    return Err(format!("invalid `--radius` value `{v}` (expected 0..=2)"));
                }
                req.radius = r;
                Ok(2)
            }),
            "--view" => take_flag_value(args, i, "--view").and_then(|v| {
                req.view = match v {
                    "full" => SliceView::Full,
                    "boundary" => SliceView::Boundary,
                    other => {
                        return Err(format!(
                            "invalid `--view` value `{other}` (expected `full` or `boundary`)"
                        ));
                    }
                };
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
            other if !other.starts_with('-') => {
                if dir_set {
                    Err(format!("unexpected positional argument `{other}`"))
                } else {
                    dir = other;
                    dir_set = true;
                    Ok(1)
                }
            }
            unknown => Err(format!("unknown flag `{unknown}` for `faro slice`")),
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
    let mut session = WorkbenchSession::new(catalog);
    let res = session.slice(&req);
    let _ = write!(stdout, "{}", res.rendered);
    if !res.rendered.ends_with('\n') {
        let _ = writeln!(stdout);
    }
    if res.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Maximum distinct `--variant` entries accepted by `faro what-if` (matches MCP `faro_what_if`).
const MAX_CLI_WHAT_IF_VARIANTS: usize = 3;

fn register_what_if_variant(
    req: &mut WhatIfRequest,
    active_variant: &mut Option<String>,
    raw: &str,
) -> Result<(), String> {
    if raw.is_empty()
        || raw.starts_with('-')
        || raw.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(format!("invalid `--variant` name `{raw}`"));
    }
    if !req.variants.contains_key(raw) {
        if req.variants.len() >= MAX_CLI_WHAT_IF_VARIANTS {
            return Err(format!(
                "`--variant` accepts at most {MAX_CLI_WHAT_IF_VARIANTS} distinct variants"
            ));
        }
        req.variants.insert(raw.to_owned(), Vec::new());
    }
    *active_variant = Some(raw.to_owned());
    Ok(())
}

/// Runs `faro what-if`, executing stateless speculative op-line verification and repair checks.
#[allow(clippy::too_many_lines)]
pub fn run_what_if_cmd<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut dir = ".";
    let mut dir_set = false;
    let mut req = WhatIfRequest::default();
    let mut active_variant: Option<String> = None;
    let mut save_proposal = false;
    let mut save_req = SaveWhatIfRequest::default();
    let mut save_flag_used = false;
    let mut i = 0;
    while i < args.len() {
        let parsed: Result<usize, String> = match args[i].as_str() {
            "--ns" => take_flag_value(args, i, "--ns").map(|v| {
                req.default_ns = Some(v.to_owned());
                2
            }),
            "--variant" => take_flag_value(args, i, "--variant").and_then(|v| {
                register_what_if_variant(&mut req, &mut active_variant, v)?;
                Ok(2)
            }),
            raw if raw.starts_with("--variant=") => {
                let v = &raw["--variant=".len()..];
                register_what_if_variant(&mut req, &mut active_variant, v).map(|()| 1)
            }
            "--op" => take_flag_value(args, i, "--op").map(|v| {
                if let Some(ref vname) = active_variant {
                    req.variants
                        .entry(vname.clone())
                        .or_default()
                        .push(v.to_owned());
                } else {
                    req.shared.push(v.to_owned());
                }
                2
            }),
            "--base" => take_flag_value(args, i, "--base").map(|v| {
                req.base = Some(v.to_owned());
                2
            }),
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
            "--lift" => take_flag_value(args, i, "--lift").map(|v| {
                req.assume_lift.push(v.to_owned());
                2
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
            "--save-proposal" => {
                save_proposal = true;
                Ok(1)
            }
            "--title" => take_flag_value(args, i, "--title").map(|v| {
                v.clone_into(&mut save_req.title);
                save_flag_used = true;
                2
            }),
            "--rationale" => take_flag_value(args, i, "--rationale").map(|v| {
                v.clone_into(&mut save_req.rationale);
                save_flag_used = true;
                2
            }),
            "--question" => take_flag_value(args, i, "--question").map(|v| {
                save_req.open_questions.push(v.to_owned());
                save_flag_used = true;
                2
            }),
            "--save-variant" => take_flag_value(args, i, "--save-variant").map(|v| {
                save_req.variant_name = Some(v.to_owned());
                save_flag_used = true;
                2
            }),
            "--rank-assumptions" => {
                req.assume_rank = true;
                Ok(1)
            }
            "--check-repairs" => take_flag_value(args, i, "--check-repairs").and_then(|v| {
                req.check_repairs = CheckRepairsMode::parse(v).ok_or_else(|| {
                    format!(
                        "invalid `--check-repairs` value `{v}` (expected `off`, `first`, or `all`)"
                    )
                })?;
                Ok(2)
            }),
            raw if raw.starts_with("--check-repairs=") => {
                let v = &raw["--check-repairs=".len()..];
                CheckRepairsMode::parse(v)
                    .map(|mode| {
                        req.check_repairs = mode;
                        1
                    })
                    .ok_or_else(|| {
                        format!(
                            "invalid `--check-repairs` value `{v}` (expected `off`, `first`, or `all`)"
                        )
                    })
            }
            "--include-preexisting" => {
                req.include_preexisting = true;
                Ok(1)
            }
            "--vacuity" => {
                req.check_vacuity = true;
                Ok(1)
            }
            "--format" => take_flag_value(args, i, "--format").and_then(|v| {
                req.format = parse_output_format(v)?;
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
            unknown => Err(format!("unknown flag `{unknown}` for `faro what-if`")),
        };
        match parsed {
            Ok(step) => i += step,
            Err(msg) => {
                let _ = writeln!(stderr, "error: {msg}");
                return ExitCode::FAILURE;
            }
        }
    }
    if save_flag_used && !save_proposal {
        let _ = writeln!(
            stderr,
            "error: `--title`, `--rationale`, `--question`, and `--save-variant` require `--save-proposal`"
        );
        return ExitCode::FAILURE;
    }
    if save_proposal && save_req.title.trim().is_empty() {
        let _ = writeln!(
            stderr,
            "error: `--save-proposal` requires a non-empty `--title <text>`"
        );
        return ExitCode::FAILURE;
    }
    if req.is_empty_audit() {
        req.include_preexisting = true;
    }
    let catalog = match Catalog::load(Path::new(dir)) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };
    let orig_max_tokens = req.max_tokens;
    if save_proposal && orig_max_tokens >= MIN_WHAT_IF_TOKENS {
        req.max_tokens = orig_max_tokens
            .saturating_sub(SAVE_PROPOSAL_BUDGET_RESERVE)
            .max(MIN_WHAT_IF_TOKENS);
    }

    let mut session = WorkbenchSession::new(catalog);
    let res = session.what_if(&req);

    let what_if_fatal =
        res.stale_base.is_some() || res.catalog_load_error.is_some() || res.budget_error;
    if save_proposal && !what_if_fatal {
        let saved_outcome = save_what_if_proposal(&mut session, &req, &res, &save_req);
        match req.format {
            OutputFormat::Json => {
                let merged = append_saved_proposal_json(
                    &res.rendered,
                    saved_outcome.as_ref(),
                    Some(orig_max_tokens),
                );
                let _ = writeln!(stdout, "{merged}");
            }
            OutputFormat::Line => {
                let suffix = saved_outcome.as_ref().ok().map(|saved| {
                    format!(
                        "saved_proposal id={} status={} variant={} norm={} evidence={} html={}\n",
                        saved.id,
                        saved.status,
                        saved.variant,
                        saved.normative_changes,
                        saved.evidence_id,
                        saved.html_rel_path
                    )
                });
                let rendered_line =
                    append_saved_proposal_line(&res.rendered, suffix.as_deref(), orig_max_tokens);
                let _ = write!(stdout, "{rendered_line}");
                if let Err(err) = &saved_outcome {
                    let _ = writeln!(stderr, "error: {} {}", err.code, err.message);
                }
            }
        }
        return if saved_outcome.is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    let _ = write!(stdout, "{}", res.rendered);
    if !res.rendered.ends_with('\n') {
        let _ = writeln!(stdout);
    }
    let failed = what_if_fatal
        || res.variants.iter().any(|v| {
            v.block_count > 0
                || !v.patch_errors.is_empty()
                || v.verdict.starts_with("VIOLATED")
                || v.verdict.starts_with("UNKNOWN")
        });
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn append_saved_proposal_line(rendered: &str, suffix: Option<&str>, tok_cap: usize) -> String {
    let mut body = rendered.to_owned();
    if !body.ends_with('\n') {
        body.push('\n');
    }
    if let Some(sfx) = suffix {
        body.push_str(sfx);
    }
    let Some(nl) = body.find('\n') else {
        return body;
    };
    let first_line = &body[..nl];
    let rest = &body[nl..];
    let Some(tok_pos) = first_line.find(" tok=") else {
        return body;
    };
    let after_tok = &first_line[tok_pos + " tok=".len()..];
    let end_rel = after_tok.find(' ').unwrap_or(after_tok.len());
    let prefix = &first_line[..tok_pos];
    let line_tail = &after_tok[end_rel..];

    let mut est = 0usize;
    let mut out = String::new();
    for _ in 0..3 {
        out = format!("{prefix} tok={est}/{tok_cap}{line_tail}{rest}");
        let next = estimate_tokens(&out);
        if next == est {
            break;
        }
        est = next;
    }
    out
}

/// Runs `faro mcp`, serving the stdio JSON-RPC 2.0 MCP workbench server across zero, one, or
/// multiple workspace roots.
pub fn run_mcp_cmd<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let stdin = io::stdin();
    run_mcp_cmd_with_reader(args, stdin.lock(), stdout, stderr)
}

pub fn run_mcp_cmd_with_reader<R: BufRead, Out: Write, Err: Write>(
    args: &[String],
    reader: R,
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let config = match parse_mcp_pool_config(args) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };
    let mut pool = WorkbenchPool::new(&config);
    mcp::serve_mcp_pool(&mut pool, reader, stdout);
    ExitCode::SUCCESS
}

fn parse_mcp_pool_config(args: &[String]) -> Result<PoolConfig, String> {
    let mut config = PoolConfig::default();
    let mut positional: Option<&str> = None;
    let mut raw_roots: Vec<PathBuf> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let step = match args[i].as_str() {
            "--root" => {
                let val = take_flag_value(args, i, "--root")?;
                raw_roots.push(PathBuf::from(val));
                2
            }
            "--max-sessions" => {
                let val = take_flag_value(args, i, "--max-sessions")?;
                let n: usize = val.parse().ok().filter(|&n| n >= 1).ok_or_else(|| {
                    format!("invalid `--max-sessions` value `{val}` (expected >= 1)")
                })?;
                config.max_sessions = n;
                2
            }
            other if !other.starts_with('-') => {
                if positional.is_some() {
                    return Err(format!(
                        "unexpected positional argument `{other}` for `faro mcp`"
                    ));
                }
                positional = Some(other);
                1
            }
            unknown => return Err(format!("unknown flag `{unknown}` for `faro mcp`")),
        };
        i += step;
    }

    if let Some(dir_str) = positional {
        let dir_path = Path::new(dir_str);
        if !dir_path.exists() {
            return Err(format!("catalog path `{dir_str}` does not exist"));
        }
        let canon = std::fs::canonicalize(dir_path)
            .map_err(|e| format!("failed to resolve `{dir_str}`: {e}"))?;
        // Preserve backwards compatibility for `faro mcp <catalog_dir>` and `faro mcp <subdir>`
        // inside an existing catalog: treat the resolved manifest directory as the default
        // catalog so omitted `catalog` arguments do not fail on deep repository trees.
        if let Ok(found) = Catalog::find_dir(&canon) {
            let canon_cat = std::fs::canonicalize(&found).unwrap_or(found);
            config.default_catalog = Some(canon_cat.clone());
            config.cli_roots.push(canon_cat);
        } else {
            if !canon.is_dir() {
                return Err(format!("catalog path `{dir_str}` is not a directory"));
            }
            config.cli_roots.push(canon);
        }
    }

    for root in raw_roots {
        if !root.exists() {
            return Err(format!("root path `{}` does not exist", root.display()));
        }
        if !root.is_dir() {
            return Err(format!("root path `{}` is not a directory", root.display()));
        }
        config.cli_roots.push(root);
    }

    Ok(config)
}

/// Runs `faro propose`, persisting a governed proposal artifact under `base_digest` CAS.
#[allow(clippy::too_many_lines)]
pub fn run_propose_cmd<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut dir = ".";
    let mut dir_set = false;
    let mut req = ProposeRequest::default();
    let mut ev_what_if: Option<String> = None;
    let mut ev_variant: Option<String> = None;
    let mut approval_raw: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let parsed: Result<usize, String> = match args[i].as_str() {
            "--base" => take_flag_value(args, i, "--base").map(|v| {
                v.clone_into(&mut req.base);
                2
            }),
            "--title" => take_flag_value(args, i, "--title").map(|v| {
                v.clone_into(&mut req.title);
                2
            }),
            "--rationale" => take_flag_value(args, i, "--rationale").map(|v| {
                v.clone_into(&mut req.rationale);
                2
            }),
            "--question" => take_flag_value(args, i, "--question").map(|v| {
                req.open_questions.push(v.to_owned());
                2
            }),
            "--ns" => take_flag_value(args, i, "--ns").map(|v| {
                req.default_ns = Some(v.to_owned());
                2
            }),
            "--op" => take_flag_value(args, i, "--op").map(|v| {
                req.ops.push(v.to_owned());
                2
            }),
            "--evidence" => take_flag_value(args, i, "--evidence").map(|v| {
                ev_what_if = Some(v.to_owned());
                2
            }),
            "--variant" => take_flag_value(args, i, "--variant").map(|v| {
                ev_variant = Some(v.to_owned());
                2
            }),
            "--approval" => take_flag_value(args, i, "--approval").map(|v| {
                approval_raw = Some(v.to_owned());
                2
            }),
            "--max-states" => take_flag_value(args, i, "--max-states").and_then(|v| {
                let ms: usize = v
                    .parse()
                    .ok()
                    .filter(|&n| n >= 1)
                    .ok_or_else(|| format!("invalid `--max-states` value `{v}`"))?;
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
            other if !other.starts_with('-') => {
                if dir_set {
                    Err(format!("unexpected positional argument `{other}`"))
                } else {
                    dir = other;
                    dir_set = true;
                    Ok(1)
                }
            }
            unknown => Err(format!("unknown flag `{unknown}` for `faro propose`")),
        };
        match parsed {
            Ok(step) => i += step,
            Err(msg) => {
                let _ = writeln!(stderr, "error: {msg}");
                return ExitCode::FAILURE;
            }
        }
    }

    if let Some(mode) = approval_raw.as_deref() {
        match mode {
            "human" => req.approval = ApprovalMode::Human,
            "auto_if_non_normative" => req.approval = ApprovalMode::AutoIfNonNormative,
            other => {
                let _ = writeln!(
                    stderr,
                    "error: invalid `--approval` value `{other}` (expected `human`)"
                );
                return ExitCode::FAILURE;
            }
        }
    }
    if let Some(wi) = ev_what_if {
        req.evidence = Some(ProposalEvidence {
            what_if: wi,
            variant: ev_variant,
        });
    } else if ev_variant.is_some() {
        let _ = writeln!(stderr, "error: `--variant` requires `--evidence`");
        return ExitCode::FAILURE;
    }

    let catalog = match Catalog::load(Path::new(dir)) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };
    let mut session = WorkbenchSession::new(catalog);
    let res = session.propose(&req);
    let _ = write!(stdout, "{}", res.rendered);
    if !res.rendered.ends_with('\n') {
        let _ = writeln!(stdout);
    }
    if res.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Runs `faro packet`, exporting a deterministic checklist, scenario pack, DDL, or work package.
pub fn run_packet_cmd<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut dir = ".";
    let mut dir_set = false;
    let mut req = PacketRequest::default();
    let mut i = 0;
    while i < args.len() {
        let parsed: Result<usize, String> = match args[i].as_str() {
            "--proposal" => take_flag_value(args, i, "--proposal").map(|v| {
                req.proposal = Some(v.to_owned());
                2
            }),
            "--target" | "-t" => take_flag_value(args, i, args[i].as_str()).map(|v| {
                req.target = Some(v.to_owned());
                2
            }),
            "--ns" => take_flag_value(args, i, "--ns").map(|v| {
                req.default_ns = Some(v.to_owned());
                2
            }),
            "--kind" => take_flag_value(args, i, "--kind").and_then(|v| {
                req.packet_format = PacketFormat::parse(v).ok_or_else(|| {
                    format!(
                        "invalid `--kind` value `{v}` (expected checklist|scenarios|ddl|work_package|blueprint)"
                    )
                })?;
                Ok(2)
            }),
            "--max-states" => take_flag_value(args, i, "--max-states").and_then(|v| {
                let ms: usize = v
                    .parse()
                    .ok()
                    .filter(|&n| n >= 1)
                    .ok_or_else(|| format!("invalid `--max-states` value `{v}`"))?;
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
                req.output_format = parse_output_format(v)?;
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
            unknown => Err(format!("unknown flag `{unknown}` for `faro packet`")),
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
    let mut session = WorkbenchSession::new(catalog);
    let res = session.packet(&req);
    let _ = write!(stdout, "{}", res.rendered);
    if !res.rendered.ends_with('\n') {
        let _ = writeln!(stdout);
    }
    if res.error.is_some() || res.unknown_reason.is_some() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::{JsonValue, parse_json};

    #[test]
    fn positional_mcp_catalog_survives_deep_repository_dirs() {
        let dir = std::env::temp_dir().join(format!("faro_cli_pos_deep_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".faro/app")).expect("create .faro");
        std::fs::create_dir_all(dir.join("src/a/b/c/d/e/f/g/h")).expect("create deep dirs");
        std::fs::write(
            dir.join("faro.toml"),
            "[catalog]\nname = \"deep_repo\"\nfaro = \"0.1\"\nroot = \".faro\"\n\n[libs]\nstd = \"0.1\"\n",
        )
        .expect("write faro.toml");
        std::fs::write(
            dir.join(".faro/app/api.faro"),
            "faro 0.1\nnamespace App::Api\ndescription \"Deep repo catalog.\"\n\npub component api {\n  pub port ping() -> Unit\n    effects [pure]\n    atomic none\n  {\n    description \"Ping.\"\n  }\n}\n",
        )
        .expect("write faro");

        let input = [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"faro_slice","arguments":{}}}"#,
        ]
        .join("\n");
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_mcp_cmd_with_reader(
            &[dir.to_string_lossy().into_owned()],
            io::Cursor::new(input.as_bytes()),
            &mut out,
            &mut err,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        assert!(
            err.is_empty(),
            "unexpected stderr: {}",
            String::from_utf8_lossy(&err)
        );
        let replies: Vec<JsonValue> = String::from_utf8(out)
            .expect("utf8")
            .lines()
            .map(|l| parse_json(l).expect("json"))
            .collect();
        assert_eq!(replies.len(), 2);
        let is_err = replies[1]
            .get("result")
            .and_then(|r| r.get("isError"))
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        assert!(!is_err, "unexpected tool error: {:?}", replies[1]);
        let text = replies[1]
            .get("result")
            .and_then(|r| r.get("content"))
            .and_then(JsonValue::as_array)
            .and_then(|a| a.first())
            .and_then(|c| c.get("text"))
            .and_then(JsonValue::as_str)
            .expect("text");
        assert!(text.contains("App::Api"), "got: {text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
