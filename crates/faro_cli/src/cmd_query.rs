//! Agent workbench CLI subcommands (`slice`, `what-if`, `propose`, `packet`, `mcp`).

use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use faro_engine::catalog::Catalog;
use faro_engine::query::WorkbenchSession;
use faro_engine::query::packet::{PacketFormat, PacketRequest};
use faro_engine::query::propose::{ApprovalMode, ProposalEvidence, ProposeRequest};
use faro_engine::query::slice::{SliceRequest, SliceView};
use faro_engine::query::what_if::{CheckRepairsMode, WhatIfDepth, WhatIfRequest};

use crate::{mcp, parse_output_format, take_flag_value};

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
            "--max-tokens" => take_flag_value(args, i, "--max-tokens").and_then(|v| {
                let mt: usize = v
                    .parse()
                    .map_err(|_| format!("invalid `--max-tokens` value `{v}`"))?;
                req.max_tokens = mt;
                Ok(2)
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
    let catalog = match Catalog::load(Path::new(dir)) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };
    let mut session = WorkbenchSession::new(catalog);
    let res = session.what_if(&req);
    let _ = write!(stdout, "{}", res.rendered);
    if !res.rendered.ends_with('\n') {
        let _ = writeln!(stdout);
    }
    let failed = res.stale_base.is_some()
        || res.catalog_load_error.is_some()
        || res.budget_error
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

/// Runs `faro mcp`, serving the stdio JSON-RPC 2.0 MCP workbench server.
pub fn run_mcp_cmd<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut dir = ".";
    let mut dir_set = false;
    for arg in args {
        if arg.starts_with('-') {
            let _ = writeln!(stderr, "error: unknown flag `{arg}` for `faro mcp`");
            return ExitCode::FAILURE;
        }
        if dir_set {
            let _ = writeln!(
                stderr,
                "error: unexpected positional argument `{arg}` for `faro mcp`"
            );
            return ExitCode::FAILURE;
        }
        dir = arg.as_str();
        dir_set = true;
    }
    let catalog = match Catalog::load(Path::new(dir)) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };
    let mut session = WorkbenchSession::new(catalog);
    let stdin = io::stdin();
    mcp::serve_mcp(&mut session, stdin.lock(), stdout);
    ExitCode::SUCCESS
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
