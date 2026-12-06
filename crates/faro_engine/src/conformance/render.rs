//! Token-budgeted deterministic line & JSON rendering for [`ConformanceReport`].

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::json::JsonValue;
use crate::query::{OutputFormat, estimate_tokens, short_digest};

use super::eval::{CodeSyncStatus, ConformanceFinding, ConformanceReport, ObligationVerdict};
use super::{MIN_CONFORMANCE_JSON_TOKENS, MIN_CONFORMANCE_TOKENS};

/// Renders `report` into its `rendered`, `tok_used`, `tok_cap`, `truncated_count`, and
/// `budget_error` fields according to `format` and `max_tokens`.
pub fn render_conformance_report(
    report: &mut ConformanceReport,
    max_tokens: usize,
    format: OutputFormat,
) {
    let min_tok = match format {
        OutputFormat::Line => MIN_CONFORMANCE_TOKENS,
        OutputFormat::Json => MIN_CONFORMANCE_JSON_TOKENS,
    };
    report.tok_cap = max_tokens;
    if max_tokens < min_tok {
        report.budget_error = true;
        report.error_code = Some("E_BUDGET".to_owned());
        report.error_message = Some(format!(
            "max_tokens={max_tokens} is below minimum required budget ({min_tok})"
        ));
        render_error_into(report, max_tokens, format);
        return;
    }

    let short_dig = short_digest(&report.semantic_digest);
    let mut shown_findings = report.findings.clone();
    let mut truncated = 0usize;

    loop {
        let rendered = match format {
            OutputFormat::Line => {
                render_line(report, &short_dig, &shown_findings, truncated, max_tokens)
            }
            OutputFormat::Json => {
                render_json(report, &short_dig, &shown_findings, truncated, max_tokens)
            }
        };
        let tok = estimate_tokens(&rendered);
        if tok <= max_tokens || shown_findings.is_empty() {
            report.truncated_count = truncated;
            report.tok_used = tok;
            report.rendered = rendered;
            return;
        }
        shown_findings.pop();
        truncated += 1;
    }
}

/// Renders an error-only [`ConformanceReport`] (`E_BUDGET`, `E_CATALOG_LOAD`, `E_BINDING_*`).
pub fn render_error_into(report: &mut ConformanceReport, max_tokens: usize, format: OutputFormat) {
    let short_dig = short_digest(&report.semantic_digest);
    let code = report.error_code.as_deref().unwrap_or("E_CONFORMANCE");
    let msg = report
        .error_message
        .as_deref()
        .unwrap_or("conformance error");

    let rendered = match format {
        OutputFormat::Line => {
            let mut est = 0usize;
            let mut out = String::new();
            for _ in 0..3 {
                out = format!(
                    "FARO conformance dom={} digest={short_dig} code_sync=unverified tok={est}/{max_tokens}\nerror {code} {msg}\n",
                    report.catalog_name
                );
                let next = estimate_tokens(&out);
                if next == est {
                    break;
                }
                est = next;
            }
            out
        }
        OutputFormat::Json => {
            let mut est = 0usize;
            let mut out = String::new();
            for _ in 0..3 {
                let mut hdr = BTreeMap::new();
                hdr.insert(
                    "dom".to_owned(),
                    JsonValue::Str(report.catalog_name.clone()),
                );
                hdr.insert("digest".to_owned(), JsonValue::Str(short_dig.clone()));
                #[allow(clippy::cast_precision_loss)]
                hdr.insert(
                    "tok".to_owned(),
                    JsonValue::Array(vec![
                        JsonValue::Number(est as f64),
                        JsonValue::Number(max_tokens as f64),
                    ]),
                );
                hdr.insert(
                    "code_sync".to_owned(),
                    JsonValue::Str(CodeSyncStatus::Unverified.as_str().to_owned()),
                );
                hdr.insert("truncated".to_owned(), JsonValue::Number(0.0));

                let mut err = BTreeMap::new();
                err.insert("code".to_owned(), JsonValue::Str(code.to_owned()));
                err.insert("msg".to_owned(), JsonValue::Str(msg.to_owned()));

                let mut root = BTreeMap::new();
                root.insert("hdr".to_owned(), JsonValue::Object(hdr));
                root.insert("error".to_owned(), JsonValue::Object(err));
                out = JsonValue::Object(root).to_json_string();
                let next = estimate_tokens(&out);
                if next == est {
                    break;
                }
                est = next;
            }
            out
        }
    };
    report.tok_used = estimate_tokens(&rendered);
    report.tok_cap = max_tokens;
    report.rendered = rendered;
}

fn render_line(
    report: &ConformanceReport,
    short_dig: &str,
    findings: &[ConformanceFinding],
    truncated: usize,
    max_tokens: usize,
) -> String {
    let mut body = String::new();
    for f in findings {
        match &f.verdict {
            ObligationVerdict::Violated => {
                let _ = writeln!(
                    body,
                    "VIOLATED {} {} [{}] {}",
                    f.code, f.ir, f.file, f.message
                );
            }
            ObligationVerdict::Unknown(reason) => {
                let repro_sfx = if f.reproducible {
                    ""
                } else {
                    " (reproducible=false)"
                };
                let _ = writeln!(
                    body,
                    "UNKNOWN({reason}) {} [{}] {}{repro_sfx}",
                    f.ir, f.file, f.message
                );
            }
            ObligationVerdict::Verified => {}
        }
    }
    let trunc_sfx = if truncated > 0 {
        format!(" truncated={truncated}")
    } else {
        String::new()
    };
    let mut est = 0usize;
    let mut out = String::new();
    for _ in 0..3 {
        out = format!(
            "FARO conformance dom={} digest={short_dig} code_sync={} bind_ports={}/{} bind_inv={}/{} checked={} ok={} violated={} unknown={} tok={est}/{max_tokens}{trunc_sfx}\n{body}",
            report.catalog_name,
            report.code_sync.as_str(),
            report.coverage.bound_ports,
            report.coverage.total_ports,
            report.coverage.bound_invariants,
            report.coverage.total_invariants,
            report.summary.checked,
            report.summary.ok,
            report.summary.violated,
            report.summary.unknown,
        );
        let next = estimate_tokens(&out);
        if next == est {
            break;
        }
        est = next;
    }
    out
}

#[allow(clippy::cast_precision_loss)]
#[allow(clippy::too_many_lines)]
fn render_json(
    report: &ConformanceReport,
    short_dig: &str,
    findings: &[ConformanceFinding],
    truncated: usize,
    max_tokens: usize,
) -> String {
    let findings_js: Vec<JsonValue> = findings
        .iter()
        .map(|f| {
            let (verdict_s, unk_reason) = match &f.verdict {
                ObligationVerdict::Violated => ("violated", JsonValue::Null),
                ObligationVerdict::Unknown(r) => ("unknown", JsonValue::Str(r.clone())),
                ObligationVerdict::Verified => ("verified", JsonValue::Null),
            };
            let mut fm = BTreeMap::new();
            fm.insert("code".to_owned(), JsonValue::Str(f.code.clone()));
            fm.insert("verdict".to_owned(), JsonValue::Str(verdict_s.to_owned()));
            fm.insert("unknown_reason".to_owned(), unk_reason);
            fm.insert("ir".to_owned(), JsonValue::Str(f.ir.clone()));
            fm.insert("lang".to_owned(), JsonValue::Str(f.lang.clone()));
            fm.insert("file".to_owned(), JsonValue::Str(f.file.clone()));
            fm.insert("symbol".to_owned(), JsonValue::Str(f.symbol.clone()));
            fm.insert("message".to_owned(), JsonValue::Str(f.message.clone()));
            fm.insert("reproducible".to_owned(), JsonValue::Bool(f.reproducible));
            JsonValue::Object(fm)
        })
        .collect();

    let mut summary = BTreeMap::new();
    summary.insert(
        "checked".to_owned(),
        JsonValue::Number(report.summary.checked as f64),
    );
    summary.insert("ok".to_owned(), JsonValue::Number(report.summary.ok as f64));
    summary.insert(
        "violated".to_owned(),
        JsonValue::Number(report.summary.violated as f64),
    );
    summary.insert(
        "unknown".to_owned(),
        JsonValue::Number(report.summary.unknown as f64),
    );
    summary.insert(
        "design_only_invariants".to_owned(),
        JsonValue::Number(report.coverage.design_only_invariants as f64),
    );
    summary.insert(
        "bound_tests".to_owned(),
        JsonValue::Number(report.coverage.bound_tests as f64),
    );
    summary.insert(
        "files".to_owned(),
        JsonValue::Array(
            report
                .binding_files
                .iter()
                .cloned()
                .map(JsonValue::Str)
                .collect(),
        ),
    );

    let mut est = 0usize;
    let mut out = String::new();
    for _ in 0..3 {
        let mut hdr = BTreeMap::new();
        hdr.insert(
            "dom".to_owned(),
            JsonValue::Str(report.catalog_name.clone()),
        );
        hdr.insert("digest".to_owned(), JsonValue::Str(short_dig.to_owned()));
        hdr.insert(
            "tok".to_owned(),
            JsonValue::Array(vec![
                JsonValue::Number(est as f64),
                JsonValue::Number(max_tokens as f64),
            ]),
        );
        hdr.insert(
            "code_sync".to_owned(),
            JsonValue::Str(report.code_sync.as_str().to_owned()),
        );
        hdr.insert(
            "bind_ports".to_owned(),
            JsonValue::Array(vec![
                JsonValue::Number(report.coverage.bound_ports as f64),
                JsonValue::Number(report.coverage.total_ports as f64),
            ]),
        );
        hdr.insert(
            "bind_inv".to_owned(),
            JsonValue::Array(vec![
                JsonValue::Number(report.coverage.bound_invariants as f64),
                JsonValue::Number(report.coverage.total_invariants as f64),
            ]),
        );
        hdr.insert("truncated".to_owned(), JsonValue::Number(truncated as f64));

        let mut root = BTreeMap::new();
        root.insert("hdr".to_owned(), JsonValue::Object(hdr));
        root.insert("summary".to_owned(), JsonValue::Object(summary.clone()));
        root.insert("findings".to_owned(), JsonValue::Array(findings_js.clone()));
        out = JsonValue::Object(root).to_json_string();
        let next = estimate_tokens(&out);
        if next == est {
            break;
        }
        est = next;
    }
    out
}
