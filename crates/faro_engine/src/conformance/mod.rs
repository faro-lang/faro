//! Phase-2 language-neutral code-drift conformance engine (`faro conformance`).
//!
//! Ingests `.faro/bindings/*.yaml` sidecars plus pre-extracted [`FactsBundle`] JSON files or
//! pluggable language extractor subprocesses, evaluates 6 deterministic conformance checks, and
//! renders token-budgeted line/JSON reports with honest 4-state `code_sync` verdicts.

pub mod eval;
mod eval_flow;
pub mod facts;
pub mod render;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::bindings::{BindingCoverage, load_catalog_bindings, validate_bindings};
use crate::catalog::Catalog;
use crate::check::e0_resolve::resolve_catalog;
use crate::expand::expand_catalog;
use crate::query::OutputFormat;

pub use eval::{
    CodeSyncStatus, ConformanceFinding, ConformanceReport, ConformanceSummary, ObligationVerdict,
    evaluate_conformance,
};
pub use facts::{
    DEFAULT_EXTRACTOR_TIMEOUT_SECS, ExtractedSymbolFacts, ExtractedTestFacts, ExtractedTxScope,
    ExtractedWrite, ExtractorError, ExtractorMeta, FACTS_SCHEMA_VERSION, FactsBundle,
    MAX_EXTRACTOR_STDOUT_BYTES, MAX_EXTRACTOR_TIMEOUT_SECS, build_extractor_stdin_json,
    facts_bundle_to_json, parse_facts_bundle, run_extractor_subprocess, split_cmd_argv,
};
pub use render::{render_conformance_report, render_error_into};

/// Minimum token budget required for `faro conformance` in line format.
pub const MIN_CONFORMANCE_TOKENS: usize = 80;

/// Minimum token budget required for `faro conformance` in JSON format.
pub const MIN_CONFORMANCE_JSON_TOKENS: usize = 160;

/// Default token budget for `faro conformance`.
pub const DEFAULT_CONFORMANCE_TOKENS: usize = 2000;

/// Structured input for [`run_conformance`].
#[derive(Debug, Clone)]
pub struct ConformanceRequest {
    /// Repository root directory used to resolve bound `file:` paths.
    pub repo_root: PathBuf,
    /// Optional pre-extracted `FactsBundle` JSON file paths (`--facts`).
    pub facts_files: Vec<PathBuf>,
    /// Optional external extractor commands keyed by validated language ID (`--extractor <lang>=<cmd>`).
    pub extractors: BTreeMap<String, String>,
    /// Optional in-memory pre-extracted bundles (used by host callers like `faro-studio`).
    pub preloaded_bundles: BTreeMap<String, FactsBundle>,
    /// Wall-clock host safety-valve timeout in seconds (`G13`).
    pub timeout_secs: u64,
    /// Output rendering format (`Line` or `Json`).
    pub output_format: OutputFormat,
    /// Token budget cap.
    pub max_tokens: usize,
}

impl Default for ConformanceRequest {
    fn default() -> Self {
        Self {
            repo_root: PathBuf::from("."),
            facts_files: Vec::new(),
            extractors: BTreeMap::new(),
            preloaded_bundles: BTreeMap::new(),
            timeout_secs: DEFAULT_EXTRACTOR_TIMEOUT_SECS,
            output_format: OutputFormat::Line,
            max_tokens: DEFAULT_CONFORMANCE_TOKENS,
        }
    }
}

/// Runs end-to-end conformance checking against `catalog` using `req`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn run_conformance(catalog: &Catalog, req: &ConformanceRequest) -> ConformanceReport {
    let semantic_digest = catalog.semantic_digest();
    let expanded = expand_catalog(catalog);
    let resolved = resolve_catalog(&expanded.catalog);
    let mut bset = load_catalog_bindings(catalog);
    let coverage = validate_bindings(&expanded.catalog, &resolved, &mut bset);

    let min_tok = match req.output_format {
        OutputFormat::Line => MIN_CONFORMANCE_TOKENS,
        OutputFormat::Json => MIN_CONFORMANCE_JSON_TOKENS,
    };
    if req.max_tokens < min_tok {
        let mut rep = empty_error_report(
            &catalog.manifest.name,
            &semantic_digest,
            coverage,
            bset.files,
            "E_BUDGET",
            format!(
                "max_tokens={} is below minimum required budget ({min_tok})",
                req.max_tokens
            ),
            true,
        );
        render_error_into(&mut rep, req.max_tokens, req.output_format);
        return rep;
    }

    if !bset.is_ok() {
        let (file, diag) = &bset.diagnostics[0];
        let mut rep = empty_error_report(
            &catalog.manifest.name,
            &semantic_digest,
            coverage,
            bset.files,
            diag.code,
            format!("{file}: {}", diag.message),
            false,
        );
        render_error_into(&mut rep, req.max_tokens, req.output_format);
        return rep;
    }

    let mut bundles = req.preloaded_bundles.clone();
    let mut unavailable: BTreeMap<String, (String, bool)> = BTreeMap::new();

    for facts_path in &req.facts_files {
        let src = match fs::read_to_string(facts_path) {
            Ok(s) => s,
            Err(e) => {
                let mut rep = empty_error_report(
                    &catalog.manifest.name,
                    &semantic_digest,
                    coverage,
                    bset.files,
                    "E_FACTS_IO",
                    format!(
                        "failed to read facts file `{}`: {e}",
                        facts_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("<facts>")
                    ),
                    false,
                );
                render_error_into(&mut rep, req.max_tokens, req.output_format);
                return rep;
            }
        };
        let parsed = match parse_facts_bundle(&src) {
            Ok(b) => b,
            Err(msg) => {
                let mut rep = empty_error_report(
                    &catalog.manifest.name,
                    &semantic_digest,
                    coverage,
                    bset.files,
                    "E_FACTS_INVALID",
                    msg,
                    false,
                );
                render_error_into(&mut rep, req.max_tokens, req.output_format);
                return rep;
            }
        };
        if let Err(msg) = merge_bundle(&mut bundles, parsed) {
            let mut rep = empty_error_report(
                &catalog.manifest.name,
                &semantic_digest,
                coverage,
                bset.files,
                "E_FACTS_INVALID",
                msg,
                false,
            );
            render_error_into(&mut rep, req.max_tokens, req.output_format);
            return rep;
        }
    }

    let needed_langs = collect_bound_langs(&bset);
    for lang in needed_langs {
        if bundles.contains_key(&lang) {
            continue;
        }
        let Some(cmd_spec) = req.extractors.get(&lang) else {
            unavailable.insert(lang.clone(), (format!("no_extractor:{lang}"), true));
            continue;
        };
        let stdin_json = build_extractor_stdin_json(&lang, &bset, &resolved);
        match run_extractor_subprocess(cmd_spec, &req.repo_root, &stdin_json, req.timeout_secs) {
            Ok(bundle) => {
                if bundle.extractor.lang != lang {
                    let mut rep = empty_error_report(
                        &catalog.manifest.name,
                        &semantic_digest,
                        coverage,
                        bset.files,
                        "E_EXTRACTOR_FAILED",
                        format!(
                            "extractor for `{lang}` emitted mismatched `extractor.lang` `{}`",
                            bundle.extractor.lang
                        ),
                        false,
                    );
                    render_error_into(&mut rep, req.max_tokens, req.output_format);
                    return rep;
                }
                if let Err(msg) = merge_bundle(&mut bundles, bundle) {
                    let mut rep = empty_error_report(
                        &catalog.manifest.name,
                        &semantic_digest,
                        coverage,
                        bset.files,
                        "E_EXTRACTOR_FAILED",
                        msg,
                        false,
                    );
                    render_error_into(&mut rep, req.max_tokens, req.output_format);
                    return rep;
                }
            }
            Err(ExtractorError::Unavailable(_)) => {
                unavailable.insert(lang.clone(), (format!("no_extractor:{lang}"), true));
            }
            Err(ExtractorError::HostBudget) => {
                unavailable.insert(lang, ("host_budget".to_owned(), false));
            }
            Err(ExtractorError::OutputTooLarge) => {
                unavailable.insert(lang, ("extractor_output_too_large".to_owned(), true));
            }
            Err(ExtractorError::Failed(msg)) => {
                let mut rep = empty_error_report(
                    &catalog.manifest.name,
                    &semantic_digest,
                    coverage,
                    bset.files,
                    "E_EXTRACTOR_FAILED",
                    msg,
                    false,
                );
                render_error_into(&mut rep, req.max_tokens, req.output_format);
                return rep;
            }
        }
    }

    let mut report = evaluate_conformance(
        &expanded.catalog,
        &resolved,
        &semantic_digest,
        &bset,
        &coverage,
        &bundles,
        &unavailable,
    );
    render_conformance_report(&mut report, req.max_tokens, req.output_format);
    report
}

/// Collects sorted distinct language IDs referenced by `impls` and `tests` in `bindings`.
#[must_use]
pub fn collect_bound_langs(bindings: &crate::bindings::BindingSet) -> BTreeSet<String> {
    let mut langs = BTreeSet::new();
    for entry in bindings.entries.values() {
        for imp in &entry.impls {
            langs.insert(imp.lang.clone());
        }
        for t in &entry.tests {
            langs.insert(t.lang.clone());
        }
    }
    langs
}

/// Canonicalizes `rel_file` under `canon_repo_root` rejecting any escape outside `canon_repo_root`.
///
/// # Errors
///
/// Returns an error string if the path is not clean relative, does not exist, or escapes `canon_repo_root`.
pub fn resolve_confined_file(canon_repo_root: &Path, rel_file: &str) -> Result<PathBuf, String> {
    if !crate::bindings::is_clean_relative_path(rel_file) {
        return Err(format!(
            "invalid relative path `{rel_file}` (must be a clean forward-slash relative path without `..`)"
        ));
    }
    let joined = canon_repo_root.join(rel_file);
    let canon =
        fs::canonicalize(&joined).map_err(|e| format!("failed to access `{rel_file}`: {e}"))?;
    if !canon.starts_with(canon_repo_root) {
        return Err(format!(
            "path `{rel_file}` escapes repository root via symlink"
        ));
    }
    Ok(canon)
}

fn merge_bundle(
    target: &mut BTreeMap<String, FactsBundle>,
    incoming: FactsBundle,
) -> Result<(), String> {
    if let Some(existing) = target.get_mut(&incoming.extractor.lang) {
        for (file, unks) in incoming.file_unknowns {
            existing.file_unknowns.entry(file).or_default().extend(unks);
        }
        for (k, v) in incoming.symbols {
            if existing.symbols.contains_key(&k) {
                return Err(format!(
                    "duplicate symbol fact entry for `{}` in `{}` across bundles",
                    k.1, k.0
                ));
            }
            existing.symbols.insert(k, v);
        }
        for (k, v) in incoming.tests {
            if existing.tests.contains_key(&k) {
                return Err(format!(
                    "duplicate test fact entry for `{}` in `{}` across bundles",
                    k.1, k.0
                ));
            }
            existing.tests.insert(k, v);
        }
    } else {
        target.insert(incoming.extractor.lang.clone(), incoming);
    }
    Ok(())
}

fn empty_error_report(
    catalog_name: &str,
    semantic_digest: &str,
    coverage: BindingCoverage,
    binding_files: Vec<String>,
    code: &str,
    message: String,
    budget_error: bool,
) -> ConformanceReport {
    ConformanceReport {
        catalog_name: catalog_name.to_owned(),
        semantic_digest: semantic_digest.to_owned(),
        code_sync: CodeSyncStatus::Unverified,
        coverage,
        binding_files,
        summary: ConformanceSummary::default(),
        findings: Vec::new(),
        extractors: BTreeMap::new(),
        budget_error,
        error_code: Some(code.to_owned()),
        error_message: Some(message),
        truncated_count: 0,
        tok_used: 0,
        tok_cap: 0,
        rendered: String::new(),
    }
}

#[cfg(all(test, feature = "m9-stage"))]
pub(crate) use eval_flow::external_tx_finding;
