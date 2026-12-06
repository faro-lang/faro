//! CLI subcommand `faro conformance` (`M7a`): code-drift conformance checking over `.faro/bindings/*.yaml`,
//! `--facts` bundles, and pluggable `--extractor <lang>=<cmd>` subprocesses.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use faro_engine::bindings::{is_valid_lang_id, load_catalog_bindings};
use faro_engine::catalog::Catalog;
use faro_engine::conformance::{
    CodeSyncStatus, ConformanceRequest, DEFAULT_CONFORMANCE_TOKENS, DEFAULT_EXTRACTOR_TIMEOUT_SECS,
    MAX_EXTRACTOR_TIMEOUT_SECS, collect_bound_langs, run_conformance,
};
use faro_engine::query::OutputFormat;

use crate::{parse_output_format, take_flag_value};

/// Runs `faro conformance [catalog_dir] [flags]`.
#[allow(clippy::too_many_lines)]
pub fn run_conformance_cmd<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut dir: Option<String> = None;
    let mut repo_root: Option<PathBuf> = None;
    let mut facts_files: Vec<PathBuf> = Vec::new();
    let mut extractors: BTreeMap<String, String> = BTreeMap::new();
    let mut strict_unknown = false;
    let mut max_tokens = DEFAULT_CONFORMANCE_TOKENS;
    let mut format = OutputFormat::Line;
    let mut timeout_secs = DEFAULT_EXTRACTOR_TIMEOUT_SECS;

    let mut i = 0usize;
    while i < args.len() {
        let step: Result<usize, String> = match args[i].as_str() {
            "--repo-root" => take_flag_value(args, i, "--repo-root").map(|v| {
                repo_root = Some(PathBuf::from(v));
                2
            }),
            raw if raw.starts_with("--repo-root=") => {
                repo_root = Some(PathBuf::from(&raw["--repo-root=".len()..]));
                Ok(1)
            }
            "--facts" => take_flag_value(args, i, "--facts").map(|v| {
                facts_files.push(PathBuf::from(v));
                2
            }),
            raw if raw.starts_with("--facts=") => {
                facts_files.push(PathBuf::from(&raw["--facts=".len()..]));
                Ok(1)
            }
            "--extractor" => take_flag_value(args, i, "--extractor").and_then(|v| {
                insert_extractor_spec(v, &mut extractors)?;
                Ok(2)
            }),
            raw if raw.starts_with("--extractor=") => {
                insert_extractor_spec(&raw["--extractor=".len()..], &mut extractors).map(|()| 1)
            }
            "--strict-unknown" => {
                strict_unknown = true;
                Ok(1)
            }
            "--max-tokens" => take_flag_value(args, i, "--max-tokens").and_then(|v| {
                max_tokens = v
                    .parse::<usize>()
                    .map_err(|_| format!("invalid `--max-tokens` value `{v}`"))?;
                Ok(2)
            }),
            raw if raw.starts_with("--max-tokens=") => {
                let v = &raw["--max-tokens=".len()..];
                v.parse::<usize>()
                    .map(|n| {
                        max_tokens = n;
                        1
                    })
                    .map_err(|_| format!("invalid `--max-tokens` value `{v}`"))
            }
            "--timeout" => take_flag_value(args, i, "--timeout").and_then(|v| {
                timeout_secs = v
                    .parse::<u64>()
                    .ok()
                    .filter(|&n| (1..=MAX_EXTRACTOR_TIMEOUT_SECS).contains(&n))
                    .ok_or_else(|| {
                        format!(
                            "invalid `--timeout` value `{v}` (expected 1..={MAX_EXTRACTOR_TIMEOUT_SECS})"
                        )
                    })?;
                Ok(2)
            }),
            raw if raw.starts_with("--timeout=") => {
                let v = &raw["--timeout=".len()..];
                v.parse::<u64>()
                    .ok()
                    .filter(|&n| (1..=MAX_EXTRACTOR_TIMEOUT_SECS).contains(&n))
                    .map(|n| {
                        timeout_secs = n;
                        1
                    })
                    .ok_or_else(|| {
                        format!(
                            "invalid `--timeout` value `{v}` (expected 1..={MAX_EXTRACTOR_TIMEOUT_SECS})"
                        )
                    })
            }
            "--format" => take_flag_value(args, i, "--format").and_then(|v| {
                format = parse_output_format(v)?;
                Ok(2)
            }),
            raw if raw.starts_with("--format=") => parse_output_format(&raw["--format=".len()..])
                .map(|f| {
                    format = f;
                    1
                }),
            other if !other.starts_with('-') => {
                if dir.is_some() {
                    Err(format!(
                        "unexpected positional argument `{other}` for `faro conformance`"
                    ))
                } else {
                    dir = Some(other.to_owned());
                    Ok(1)
                }
            }
            unknown => Err(format!("unknown flag `{unknown}` for `faro conformance`")),
        };
        match step {
            Ok(n) => i += n,
            Err(msg) => {
                let _ = writeln!(stderr, "error: {msg}");
                return ExitCode::FAILURE;
            }
        }
    }

    let catalog_path = dir.as_deref().unwrap_or(".");
    let catalog = match Catalog::load(Path::new(catalog_path)) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let effective_repo_root = repo_root
        .or_else(|| catalog.catalog_dir.clone())
        .unwrap_or_else(|| PathBuf::from("."));

    // Populate optional host-configured `FARO_EXTRACTOR_<LANG>` env vars for validated bound langs.
    let bset = load_catalog_bindings(&catalog);
    for lang in collect_bound_langs(&bset) {
        if !extractors.contains_key(&lang) && is_valid_lang_id(&lang) {
            let env_key = format!("FARO_EXTRACTOR_{}", lang.to_ascii_uppercase());
            if let Ok(cmd) = std::env::var(&env_key)
                && !cmd.trim().is_empty()
            {
                extractors.insert(lang, cmd);
            }
        }
    }

    let req = ConformanceRequest {
        repo_root: effective_repo_root,
        facts_files,
        extractors,
        preloaded_bundles: BTreeMap::new(),
        timeout_secs,
        output_format: format,
        max_tokens,
    };

    let report = run_conformance(&catalog, &req);
    let _ = write!(stdout, "{}", report.rendered);
    if !report.rendered.ends_with('\n') {
        let _ = writeln!(stdout);
    }

    if report.error_code.is_some()
        || report.code_sync == CodeSyncStatus::Drifted
        || (strict_unknown && report.summary.unknown > 0)
    {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn insert_extractor_spec(
    raw: &str,
    extractors: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let Some((lang, cmd)) = raw.split_once('=') else {
        return Err(format!(
            "invalid `--extractor` value `{raw}` (expected `<lang>=<cmd>`)"
        ));
    };
    let lang = lang.trim();
    let cmd = cmd.trim();
    if !is_valid_lang_id(lang) {
        return Err(format!(
            "invalid extractor language `{lang}` (must match `[a-z0-9_]+`)"
        ));
    }
    if cmd.is_empty() {
        return Err(format!("empty extractor command for `{lang}`"));
    }
    extractors.insert(lang.to_owned(), cmd.to_owned());
    Ok(())
}
