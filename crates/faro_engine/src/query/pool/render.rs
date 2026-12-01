//! Deterministic, token-budgeted line and JSON rendering for `faro_catalogs`.

use std::fmt::Write as _;
use std::path::PathBuf;

use crate::catalog::DiscoveredCatalog;
use crate::query::{OutputFormat, estimate_tokens, json_str};

use super::{CatalogsResult, MIN_CATALOGS_JSON_TOKENS, MIN_CATALOGS_LINE_TOKENS};

pub fn check_catalogs_budget(
    roots_pending: bool,
    max_tokens: usize,
    format: OutputFormat,
) -> Option<CatalogsResult> {
    let min_budget = match format {
        OutputFormat::Line => MIN_CATALOGS_LINE_TOKENS,
        OutputFormat::Json => MIN_CATALOGS_JSON_TOKENS,
    };
    if max_tokens >= min_budget {
        return None;
    }
    let rendered = match format {
        OutputFormat::Line => {
            format!("ERROR E_BUDGET max_tokens={max_tokens} below minimum {min_budget}")
        }
        OutputFormat::Json => format!(
            "{{\"error\":\"E_BUDGET\",\"message\":{},\"min_tokens\":{min_budget},\"max_tokens\":{max_tokens}}}",
            json_str(&format!(
                "max_tokens {max_tokens} below minimum {min_budget}"
            ))
        ),
    };
    let tokens_used = estimate_tokens(&rendered);
    Some(CatalogsResult {
        roots: Vec::new(),
        catalogs: Vec::new(),
        roots_pending,
        discovery_truncated: false,
        discovery_unknown_reason: None,
        output_truncated: false,
        budget_error: true,
        tokens_used,
        max_tokens,
        rendered,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn render_catalogs_payload(
    roots: &[PathBuf],
    catalogs: &[DiscoveredCatalog],
    roots_pending: bool,
    discovery_truncated: bool,
    discovery_unknown_reason: Option<&'static str>,
    hints: &[String],
    max_tokens: usize,
    format: OutputFormat,
) -> CatalogsResult {
    let (rendered, output_truncated, tokens_used) = match format {
        OutputFormat::Line => render_catalogs_line(
            roots,
            catalogs,
            roots_pending,
            discovery_truncated,
            discovery_unknown_reason,
            hints,
            max_tokens,
        ),
        OutputFormat::Json => render_catalogs_json(
            roots,
            catalogs,
            roots_pending,
            discovery_truncated,
            discovery_unknown_reason,
            hints,
            max_tokens,
        ),
    };

    CatalogsResult {
        roots: roots.to_vec(),
        catalogs: catalogs.to_vec(),
        roots_pending,
        discovery_truncated,
        discovery_unknown_reason,
        output_truncated,
        budget_error: false,
        tokens_used,
        max_tokens,
        rendered,
    }
}

#[allow(clippy::too_many_arguments)]
fn format_catalogs_line(
    count: usize,
    root_count: usize,
    roots_pending: bool,
    tok_used: usize,
    max_tokens: usize,
    discovery_truncated: bool,
    discovery_unknown_reason: Option<&str>,
    output_truncated: bool,
    body_lines: &[String],
) -> String {
    let mut out = String::new();
    let reason_part = discovery_unknown_reason
        .map(|r| format!(" reason={r}"))
        .unwrap_or_default();
    let _ = writeln!(
        out,
        "CATALOGS count={count} roots={root_count} roots_pending={roots_pending} tok={tok_used}/{max_tokens} discovery_truncated={discovery_truncated}{reason_part} output_truncated={output_truncated}"
    );
    for line in body_lines {
        let _ = writeln!(out, "{line}");
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn stabilize_catalogs_line(
    count: usize,
    root_count: usize,
    roots_pending: bool,
    max_tokens: usize,
    discovery_truncated: bool,
    discovery_unknown_reason: Option<&str>,
    output_truncated: bool,
    body_lines: &[String],
) -> String {
    let mut guess = 0usize;
    for _ in 0..3 {
        let s = format_catalogs_line(
            count,
            root_count,
            roots_pending,
            guess,
            max_tokens,
            discovery_truncated,
            discovery_unknown_reason,
            output_truncated,
            body_lines,
        );
        let actual = estimate_tokens(&s);
        if actual == guess {
            return s;
        }
        guess = actual;
    }
    format_catalogs_line(
        count,
        root_count,
        roots_pending,
        guess,
        max_tokens,
        discovery_truncated,
        discovery_unknown_reason,
        output_truncated,
        body_lines,
    )
}

fn render_catalogs_line(
    roots: &[PathBuf],
    catalogs: &[DiscoveredCatalog],
    roots_pending: bool,
    discovery_truncated: bool,
    discovery_unknown_reason: Option<&str>,
    hints: &[String],
    max_tokens: usize,
) -> (String, bool, usize) {
    let mut all_lines = Vec::new();
    for r in roots {
        all_lines.push(format!("ROOT {}", r.display()));
    }
    for c in catalogs {
        if let Some(err) = &c.manifest_error {
            all_lines.push(format!(
                "CATALOG path={} status=error error={}",
                c.catalog_dir.display(),
                err.replace('\n', " ")
            ));
        } else {
            all_lines.push(format!(
                "CATALOG name={} path={} faro={} root={} status=ok",
                c.name.as_deref().unwrap_or("unknown"),
                c.catalog_dir.display(),
                c.faro_version.as_deref().unwrap_or("0.1"),
                c.root.as_deref().unwrap_or(".faro")
            ));
        }
    }
    for h in hints {
        all_lines.push(format!("HINT {h}"));
    }

    let full = stabilize_catalogs_line(
        catalogs.len(),
        roots.len(),
        roots_pending,
        max_tokens,
        discovery_truncated,
        discovery_unknown_reason,
        false,
        &all_lines,
    );
    let full_tok = estimate_tokens(&full);
    if full_tok <= max_tokens {
        return (full, false, full_tok);
    }

    let mut kept = all_lines.len();
    while kept > 0 {
        kept -= 1;
        let cand = stabilize_catalogs_line(
            catalogs.len(),
            roots.len(),
            roots_pending,
            max_tokens,
            discovery_truncated,
            discovery_unknown_reason,
            true,
            &all_lines[..kept],
        );
        let tok = estimate_tokens(&cand);
        if tok <= max_tokens {
            return (cand, true, tok);
        }
    }
    let fallback = stabilize_catalogs_line(
        catalogs.len(),
        roots.len(),
        roots_pending,
        max_tokens,
        discovery_truncated,
        discovery_unknown_reason,
        true,
        &[],
    );
    let tok = estimate_tokens(&fallback);
    (fallback, true, tok)
}

#[allow(clippy::too_many_arguments)]
fn format_catalogs_json(
    roots: &[PathBuf],
    catalogs: &[DiscoveredCatalog],
    roots_pending: bool,
    discovery_truncated: bool,
    discovery_unknown_reason: Option<&str>,
    output_truncated: bool,
    tok_used: usize,
    max_tokens: usize,
    hints: &[String],
) -> String {
    let roots_json: Vec<String> = roots
        .iter()
        .map(|r| json_str(&r.display().to_string()))
        .collect();
    let cats_json: Vec<String> = catalogs
        .iter()
        .map(|c| {
            let name_j = c.name.as_deref().map_or_else(|| "null".to_owned(), json_str);
            let faro_j = c
                .faro_version
                .as_deref()
                .map_or_else(|| "null".to_owned(), json_str);
            let root_j = c.root.as_deref().map_or_else(|| "null".to_owned(), json_str);
            let (status, err_j) = c
                .manifest_error
                .as_ref()
                .map_or_else(|| ("ok", "null".to_owned()), |e| ("error", json_str(e)));
            format!(
                "{{\"name\":{name_j},\"path\":{},\"faro\":{faro_j},\"root\":{root_j},\"status\":\"{status}\",\"error\":{err_j}}}",
                json_str(&c.catalog_dir.display().to_string())
            )
        })
        .collect();
    let hints_json: Vec<String> = hints.iter().map(|h| json_str(h)).collect();
    let reason_j = discovery_unknown_reason.map_or_else(|| "null".to_owned(), json_str);
    format!(
        "{{\"roots\":[{}],\"catalogs\":[{}],\"roots_pending\":{roots_pending},\"discovery_truncated\":{discovery_truncated},\"discovery_unknown_reason\":{reason_j},\"output_truncated\":{output_truncated},\"tok_used\":{tok_used},\"tok_cap\":{max_tokens},\"hints\":[{}]}}",
        roots_json.join(","),
        cats_json.join(","),
        hints_json.join(",")
    )
}

#[allow(clippy::too_many_arguments)]
fn stabilize_catalogs_json(
    roots: &[PathBuf],
    catalogs: &[DiscoveredCatalog],
    roots_pending: bool,
    discovery_truncated: bool,
    discovery_unknown_reason: Option<&str>,
    output_truncated: bool,
    max_tokens: usize,
    hints: &[String],
) -> String {
    let mut guess = 0usize;
    for _ in 0..3 {
        let s = format_catalogs_json(
            roots,
            catalogs,
            roots_pending,
            discovery_truncated,
            discovery_unknown_reason,
            output_truncated,
            guess,
            max_tokens,
            hints,
        );
        let actual = estimate_tokens(&s);
        if actual == guess {
            return s;
        }
        guess = actual;
    }
    format_catalogs_json(
        roots,
        catalogs,
        roots_pending,
        discovery_truncated,
        discovery_unknown_reason,
        output_truncated,
        guess,
        max_tokens,
        hints,
    )
}

fn render_catalogs_json(
    roots: &[PathBuf],
    catalogs: &[DiscoveredCatalog],
    roots_pending: bool,
    discovery_truncated: bool,
    discovery_unknown_reason: Option<&str>,
    hints: &[String],
    max_tokens: usize,
) -> (String, bool, usize) {
    let full = stabilize_catalogs_json(
        roots,
        catalogs,
        roots_pending,
        discovery_truncated,
        discovery_unknown_reason,
        false,
        max_tokens,
        hints,
    );
    let full_tok = estimate_tokens(&full);
    if full_tok <= max_tokens {
        return (full, false, full_tok);
    }

    // Trim hints first, then catalogs, then roots deterministically until `<= max_tokens`.
    let mut n_hints = hints.len();
    let mut n_cats = catalogs.len();
    let mut n_roots = roots.len();
    loop {
        if n_hints > 0 {
            n_hints -= 1;
        } else if n_cats > 0 {
            n_cats -= 1;
        } else if n_roots > 0 {
            n_roots -= 1;
        } else {
            let fallback = stabilize_catalogs_json(
                &[],
                &[],
                roots_pending,
                discovery_truncated,
                discovery_unknown_reason,
                true,
                max_tokens,
                &[],
            );
            let tok = estimate_tokens(&fallback);
            return (fallback, true, tok);
        }
        let cand = stabilize_catalogs_json(
            &roots[..n_roots],
            &catalogs[..n_cats],
            roots_pending,
            discovery_truncated,
            discovery_unknown_reason,
            true,
            max_tokens,
            &hints[..n_hints],
        );
        let tok = estimate_tokens(&cand);
        if tok <= max_tokens {
            return (cand, true, tok);
        }
    }
}
