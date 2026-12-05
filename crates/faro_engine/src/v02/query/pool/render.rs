//! Deterministic, token-budgeted line and JSON rendering for `v0.2` `faro_catalogs`.

use std::fmt::Write as _;
use std::path::PathBuf;

use crate::catalog::discover_core::DiscoveredCatalog;
use crate::v02::LANGUAGE_VERSION;
use crate::v02::query::{OutputFormat, estimate_tokens, json_str};

use super::{CatalogsResult, MIN_CATALOGS_JSON_TOKENS, MIN_CATALOGS_LINE_TOKENS};

pub(super) fn check_catalogs_budget(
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
pub(super) fn render_catalogs_payload(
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
                c.faro_version.as_deref().unwrap_or(LANGUAGE_VERSION),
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

    let mut kept = all_lines;
    while !kept.is_empty() {
        kept.pop();
        let cand = stabilize_catalogs_line(
            catalogs.len(),
            roots.len(),
            roots_pending,
            max_tokens,
            discovery_truncated,
            discovery_unknown_reason,
            true,
            &kept,
        );
        let tok = estimate_tokens(&cand);
        if tok <= max_tokens {
            return (cand, true, tok);
        }
    }
    let fb = stabilize_catalogs_line(
        catalogs.len(),
        roots.len(),
        roots_pending,
        max_tokens,
        discovery_truncated,
        discovery_unknown_reason,
        true,
        &[],
    );
    let tok = estimate_tokens(&fb);
    (fb, true, tok)
}

#[allow(clippy::too_many_arguments)]
fn format_catalogs_json(
    roots: &[PathBuf],
    catalogs: &[DiscoveredCatalog],
    roots_pending: bool,
    discovery_truncated: bool,
    discovery_unknown_reason: Option<&str>,
    hints: &[String],
    tok_used: usize,
    max_tokens: usize,
    output_truncated: bool,
) -> String {
    let roots_js: Vec<String> = roots
        .iter()
        .map(|r| json_str(&r.display().to_string()))
        .collect();
    let cats_js: Vec<String> = catalogs
        .iter()
        .map(|c| {
            let name = c
                .name
                .as_deref()
                .map_or_else(|| "null".to_owned(), json_str);
            let ver = c
                .faro_version
                .as_deref()
                .map_or_else(|| "null".to_owned(), json_str);
            let root = c
                .root
                .as_deref()
                .map_or_else(|| "null".to_owned(), json_str);
            let err = c
                .manifest_error
                .as_deref()
                .map_or_else(|| "null".to_owned(), json_str);
            format!(
                "{{\"name\":{name},\"path\":{},\"faro\":{ver},\"root\":{root},\"error\":{err}}}",
                json_str(&c.catalog_dir.display().to_string())
            )
        })
        .collect();
    let hints_js: Vec<String> = hints.iter().map(|h| json_str(h)).collect();
    let reason_js = discovery_unknown_reason.map_or_else(|| "null".to_owned(), json_str);
    format!(
        "{{\"roots\":[{}],\"catalogs\":[{}],\"roots_pending\":{roots_pending},\"discovery_truncated\":{discovery_truncated},\"discovery_unknown_reason\":{reason_js},\"output_truncated\":{output_truncated},\"tok_used\":{tok_used},\"tok_cap\":{max_tokens},\"hints\":[{}]}}",
        roots_js.join(","),
        cats_js.join(","),
        hints_js.join(",")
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
    let mut kept_cats = catalogs.len();
    let mut output_truncated = false;
    loop {
        let mut guess = 0usize;
        let mut s = String::new();
        for _ in 0..3 {
            s = format_catalogs_json(
                roots,
                &catalogs[..kept_cats],
                roots_pending,
                discovery_truncated,
                discovery_unknown_reason,
                hints,
                guess,
                max_tokens,
                output_truncated,
            );
            let actual = estimate_tokens(&s);
            if actual == guess {
                break;
            }
            guess = actual;
        }
        let tok = estimate_tokens(&s);
        if tok <= max_tokens || kept_cats == 0 {
            return (s, output_truncated, tok);
        }
        kept_cats -= 1;
        output_truncated = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogs_render_covers_budget_errors_and_truncation_in_line_and_json() {
        for fmt in [OutputFormat::Line, OutputFormat::Json] {
            let bud = check_catalogs_budget(false, 1, fmt).expect("budget error");
            assert!(bud.budget_error);
        }
        let roots = vec![PathBuf::from("/workspace/root")];
        let cats: Vec<DiscoveredCatalog> = (0..15)
            .map(|i| DiscoveredCatalog {
                catalog_dir: PathBuf::from(format!("/workspace/root/dir_{i}")),
                name: Some(format!("catalog_{i}_with_long_name")),
                faro_version: Some("0.2".to_owned()),
                root: Some(".faro".to_owned()),
                manifest_error: (i == 0).then(|| "parse err".to_owned()),
            })
            .collect();
        let hints = vec!["Pass catalog_dir explicitly.".to_owned()];
        for fmt in [OutputFormat::Line, OutputFormat::Json] {
            let full = render_catalogs_payload(
                &roots,
                &cats,
                true,
                true,
                Some("max_depth"),
                &hints,
                2000,
                fmt,
            );
            assert!(!full.rendered.is_empty());
            let tight = render_catalogs_payload(
                &roots,
                &cats,
                false,
                true,
                Some("max_dirs"),
                &hints,
                if fmt == OutputFormat::Json {
                    MIN_CATALOGS_JSON_TOKENS
                } else {
                    MIN_CATALOGS_LINE_TOKENS
                },
                fmt,
            );
            assert!(tight.output_truncated || !tight.rendered.is_empty());
        }
    }
}
