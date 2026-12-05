//! Deterministic unified diff and line/JSON rendering for `v0.2` `faro_propose`.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::json::JsonValue;
use crate::v02::query::patch::PatchError;
use crate::v02::query::{OutputFormat, estimate_tokens, json_str, short_digest};

use super::store::counts_to_json;
use super::{
    MIN_PROPOSE_JSON_TOKENS, MIN_PROPOSE_TOKENS, ProposalDiff, ProposalRecord, ProposeError,
    ProposeResult, proposal_html_rel_path,
};

/// Deterministic LCS unified diff over raw lines (zero external deps).
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn render_unified_diff(rel_path: &str, before: &str, after: &str) -> String {
    let old_lines: Vec<&str> = before.lines().collect();
    let new_lines: Vec<&str> = after.lines().collect();
    let old_len = old_lines.len();
    let new_len = new_lines.len();
    let mut out = format!("--- a/{rel_path}\n+++ b/{rel_path}\n");
    let ctx = 2usize;

    let mut prefix = 0usize;
    while prefix < old_len && prefix < new_len && old_lines[prefix] == new_lines[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < (old_len - prefix)
        && suffix < (new_len - prefix)
        && old_lines[old_len - 1 - suffix] == new_lines[new_len - 1 - suffix]
    {
        suffix += 1;
    }
    let old_mid_len = old_len - prefix - suffix;
    let new_mid_len = new_len - prefix - suffix;
    if old_mid_len == 0 && new_mid_len == 0 {
        return out;
    }

    let old_mid = &old_lines[prefix..prefix + old_mid_len];
    let new_mid = &new_lines[prefix..prefix + new_mid_len];
    let mut dp = vec![vec![0usize; new_mid_len + 1]; old_mid_len + 1];
    for old_idx in (0..old_mid_len).rev() {
        for new_idx in (0..new_mid_len).rev() {
            dp[old_idx][new_idx] = if old_mid[old_idx] == new_mid[new_idx] {
                dp[old_idx + 1][new_idx + 1] + 1
            } else {
                dp[old_idx + 1][new_idx].max(dp[old_idx][new_idx + 1])
            };
        }
    }

    let mut ops: Vec<(char, &str, usize, usize)> = Vec::new();
    let lead_start = prefix.saturating_sub(ctx);
    for (idx, line) in old_lines.iter().enumerate().take(prefix).skip(lead_start) {
        ops.push((' ', line, idx + 1, idx + 1));
    }
    let mut old_idx = 0;
    let mut new_idx = 0;
    while old_idx < old_mid_len && new_idx < new_mid_len {
        if old_mid[old_idx] == new_mid[new_idx] {
            ops.push((
                ' ',
                old_mid[old_idx],
                prefix + old_idx + 1,
                prefix + new_idx + 1,
            ));
            old_idx += 1;
            new_idx += 1;
        } else if dp[old_idx + 1][new_idx] >= dp[old_idx][new_idx + 1] {
            ops.push((
                '-',
                old_mid[old_idx],
                prefix + old_idx + 1,
                prefix + new_idx + 1,
            ));
            old_idx += 1;
        } else {
            ops.push((
                '+',
                new_mid[new_idx],
                prefix + old_idx + 1,
                prefix + new_idx + 1,
            ));
            new_idx += 1;
        }
    }
    while old_idx < old_mid_len {
        ops.push((
            '-',
            old_mid[old_idx],
            prefix + old_idx + 1,
            prefix + new_idx + 1,
        ));
        old_idx += 1;
    }
    while new_idx < new_mid_len {
        ops.push((
            '+',
            new_mid[new_idx],
            prefix + old_idx + 1,
            prefix + new_idx + 1,
        ));
        new_idx += 1;
    }
    let trail_take = suffix.min(ctx);
    for k in 0..trail_take {
        let old_pos = old_len - suffix + k;
        let new_pos = new_len - suffix + k;
        ops.push((' ', old_lines[old_pos], old_pos + 1, new_pos + 1));
    }

    let changed_indices: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter_map(|(idx, (ch, _, _, _))| (*ch != ' ').then_some(idx))
        .collect();
    if changed_indices.is_empty() {
        return out;
    }

    let mut idx = 0usize;
    while idx < changed_indices.len() {
        let start = changed_indices[idx].saturating_sub(ctx);
        let mut end = (changed_indices[idx] + ctx + 1).min(ops.len());
        idx += 1;
        while idx < changed_indices.len() && changed_indices[idx] <= end + ctx {
            end = (changed_indices[idx] + ctx + 1).min(ops.len());
            idx += 1;
        }
        let hunk = &ops[start..end];
        let old_count = hunk.iter().filter(|(ch, _, _, _)| *ch != '+').count();
        let new_count = hunk.iter().filter(|(ch, _, _, _)| *ch != '-').count();
        let old_start = if old_count == 0 {
            hunk[0].2.saturating_sub(1)
        } else {
            hunk[0].2
        };
        let new_start = if new_count == 0 {
            hunk[0].3.saturating_sub(1)
        } else {
            hunk[0].3
        };
        let _ = writeln!(
            out,
            "@@ -{old_start},{old_count} +{new_start},{new_count} @@"
        );
        for (ch, line, _, _) in hunk {
            let _ = writeln!(out, "{ch}{line}");
        }
    }
    out
}

fn format_diff_tokens(diff: &ProposalDiff) -> String {
    let mut parts = Vec::new();
    for (k, &v) in &diff.add {
        parts.push(format!("+{k} {v}"));
    }
    for (k, &v) in &diff.del {
        parts.push(format!("-{k} {v}"));
    }
    for (k, &v) in &diff.modified {
        parts.push(format!("~{k} {v}"));
    }
    if parts.is_empty() {
        "none".to_owned()
    } else {
        parts.join(" ")
    }
}

fn truncate_chars_propose(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

#[allow(clippy::too_many_lines)]
pub(super) fn render_propose_success(
    rec: &ProposalRecord,
    max_tokens: usize,
    format: OutputFormat,
) -> String {
    let short_base = short_digest(&rec.base_digest);
    let short_after = short_digest(&rec.digest_after);
    let html_url = proposal_html_rel_path(&rec.id);
    match format {
        OutputFormat::Line => {
            let mut diff_str = format_diff_tokens(&rec.diff);
            let mut include_line2 = true;
            let mut dom_shown = rec.catalog_name.clone();
            loop {
                let line2 = if include_line2 {
                    format!(
                        "\ndiff {diff_str} normative_changes={} verdict_after={} block={} warn={} esc={}/{}",
                        rec.normative_changes,
                        rec.verdict_after,
                        rec.block_count,
                        rec.warn_count,
                        rec.escalated_exits,
                        rec.terminal_exits
                    )
                } else {
                    String::new()
                };
                let mut est = 0usize;
                let mut out = String::new();
                for _ in 0..3 {
                    out = format!(
                        "FARO propose dom={dom_shown} base={short_base} {} {} url={html_url} digest_after={short_after} tok={est}/{max_tokens} code_sync=unverified{line2}\n",
                        rec.id,
                        rec.status.as_str()
                    );
                    let next = estimate_tokens(&out);
                    if next == est {
                        break;
                    }
                    est = next;
                }
                if estimate_tokens(&out) <= max_tokens {
                    return out;
                }
                if diff_str.len() > 8 {
                    diff_str = truncate_chars_propose(&diff_str, diff_str.chars().count() / 2);
                    continue;
                }
                if include_line2 {
                    include_line2 = false;
                    continue;
                }
                let dom_len = dom_shown.chars().count();
                if dom_len > 1 {
                    dom_shown = truncate_chars_propose(&dom_shown, dom_len / 2);
                    continue;
                }
                if dom_shown != "x" {
                    "x".clone_into(&mut dom_shown);
                    continue;
                }
                return out;
            }
        }
        OutputFormat::Json => {
            let add_js = counts_to_json(&rec.diff.add).to_json_string();
            let del_js = counts_to_json(&rec.diff.del).to_json_string();
            let mod_js = counts_to_json(&rec.diff.modified).to_json_string();
            let mut include_diff = true;
            let mut dom_shown = rec.catalog_name.clone();
            let mut verdict_shown = rec.verdict_after.clone();
            loop {
                let diff_field = if include_diff {
                    format!(",\"diff\":{{\"add\":{add_js},\"del\":{del_js},\"mod\":{mod_js}}}")
                } else {
                    String::new()
                };
                let mut est = 0usize;
                let mut out = String::new();
                for _ in 0..3 {
                    out = format!(
                        "{{\"hdr\":{{\"dom\":{},\"base\":{},\"tok_used\":{est},\"tok_cap\":{max_tokens},\"code_sync\":\"unverified\"}},\"id\":{},\"status\":{},\"url\":{},\"digest_after\":{}{diff_field},\"normative_changes\":{},\"verdict_after\":{},\"block\":{},\"total_errors\":{},\"warn\":{},\"esc\":[{},{}]}}",
                        json_str(&dom_shown),
                        json_str(&short_base),
                        json_str(&rec.id),
                        json_str(rec.status.as_str()),
                        json_str(&html_url),
                        json_str(&short_after),
                        rec.normative_changes,
                        json_str(&verdict_shown),
                        rec.block_count,
                        rec.total_errors,
                        rec.warn_count,
                        rec.escalated_exits,
                        rec.terminal_exits
                    );
                    let next = estimate_tokens(&out);
                    if next == est {
                        break;
                    }
                    est = next;
                }
                if estimate_tokens(&out) <= max_tokens {
                    return out;
                }
                if include_diff {
                    include_diff = false;
                    continue;
                }
                let dom_len = dom_shown.chars().count();
                if dom_len > 1 {
                    dom_shown = truncate_chars_propose(&dom_shown, dom_len / 2);
                    continue;
                }
                if dom_shown != "x" {
                    "x".clone_into(&mut dom_shown);
                    continue;
                }
                let v_len = verdict_shown.chars().count();
                if v_len > 8 {
                    verdict_shown = truncate_chars_propose(&verdict_shown, v_len / 2);
                    continue;
                }
                return out;
            }
        }
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn make_error_propose_result(
    catalog_name: &str,
    base_digest: &str,
    error: ProposeError,
    patch_errors: Vec<PatchError>,
    max_tokens: usize,
    format: OutputFormat,
) -> ProposeResult {
    let short_base = short_digest(base_digest);
    let mut dom_shown = catalog_name.to_owned();
    let mut msg = error.message.clone();
    let mut details: Vec<(&String, &String)> = error.details.iter().collect();
    let mut pe_limit = patch_errors.len();
    let rendered = loop {
        let out = match format {
            OutputFormat::Line => {
                let mut body = format!("error {} {msg}", error.code);
                for (k, v) in &details {
                    let _ = write!(body, " {k}={v}");
                }
                for pe in patch_errors.iter().take(pe_limit) {
                    let _ = write!(
                        body,
                        "\n  op[{}] {} {} ({})",
                        pe.op_index, pe.code, pe.target, pe.message
                    );
                    if let Some(cs) = &pe.callsite {
                        let _ = write!(body, " callsite={cs}");
                    }
                    if !pe.nearest.is_empty() {
                        let _ = write!(body, " nearest=[{}]", pe.nearest.join(", "));
                    }
                }
                let mut est = 0usize;
                let mut s = String::new();
                for _ in 0..3 {
                    s = format!(
                        "FARO propose dom={dom_shown} base={short_base} tok={est}/{max_tokens} code_sync=unverified\n{body}\n"
                    );
                    let next = estimate_tokens(&s);
                    if next == est {
                        break;
                    }
                    est = next;
                }
                s
            }
            OutputFormat::Json => {
                let mut details_map = BTreeMap::new();
                for (k, v) in &details {
                    details_map.insert((*k).clone(), JsonValue::Str((*v).clone()));
                }
                let patch_arr: Vec<JsonValue> = patch_errors
                    .iter()
                    .take(pe_limit)
                    .map(|pe| {
                        let mut m = BTreeMap::new();
                        m.insert("code".to_owned(), JsonValue::Str(pe.code.to_owned()));
                        #[allow(clippy::cast_precision_loss)]
                        m.insert("op_index".to_owned(), JsonValue::Number(pe.op_index as f64));
                        m.insert("target".to_owned(), JsonValue::Str(pe.target.clone()));
                        m.insert("msg".to_owned(), JsonValue::Str(pe.message.clone()));
                        if let Some(cs) = &pe.callsite {
                            m.insert("callsite".to_owned(), JsonValue::Str(cs.clone()));
                        }
                        if !pe.nearest.is_empty() {
                            m.insert(
                                "nearest".to_owned(),
                                JsonValue::Array(
                                    pe.nearest.iter().cloned().map(JsonValue::Str).collect(),
                                ),
                            );
                        }
                        JsonValue::Object(m)
                    })
                    .collect();
                let details_js = JsonValue::Object(details_map).to_json_string();
                let patch_js = JsonValue::Array(patch_arr).to_json_string();
                let mut est = 0usize;
                let mut s = String::new();
                for _ in 0..3 {
                    s = format!(
                        "{{\"hdr\":{{\"dom\":{},\"base\":{},\"tok_used\":{est},\"tok_cap\":{max_tokens},\"code_sync\":\"unverified\"}},\"error\":{{\"code\":{},\"msg\":{},\"details\":{details_js}}},\"patch_errors\":{patch_js}}}",
                        json_str(&dom_shown),
                        json_str(&short_base),
                        json_str(error.code),
                        json_str(&msg)
                    );
                    let next = estimate_tokens(&s);
                    if next == est {
                        break;
                    }
                    est = next;
                }
                s
            }
        };
        let min_tok = if format == OutputFormat::Json {
            MIN_PROPOSE_JSON_TOKENS
        } else {
            MIN_PROPOSE_TOKENS
        };
        if max_tokens < min_tok || estimate_tokens(&out) <= max_tokens {
            break out;
        }
        if pe_limit > 0 {
            pe_limit -= 1;
            continue;
        }
        if details.pop().is_some() {
            continue;
        }
        let len = msg.chars().count();
        if len > 12 {
            msg = truncate_chars_propose(&msg, len / 2);
            continue;
        }
        if !msg.is_empty() {
            msg.clear();
            continue;
        }
        let dom_len = dom_shown.chars().count();
        if dom_len > 1 {
            dom_shown = truncate_chars_propose(&dom_shown, dom_len / 2);
            continue;
        }
        if dom_shown != "x" {
            "x".clone_into(&mut dom_shown);
            continue;
        }
        break out;
    };
    let tok_used = estimate_tokens(&rendered);
    ProposeResult {
        catalog_name: catalog_name.to_owned(),
        base_digest: base_digest.to_owned(),
        proposal: None,
        error: Some(error),
        patch_errors,
        tok_used,
        tok_cap: max_tokens,
        rendered,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::too_many_lines)]
    fn propose_error_and_diff_renderers_shrink_to_budget_in_line_and_json() {
        let long_dom = "d".repeat(260);
        let mut err = ProposeError::new("E_OP_APPLY", "m".repeat(320));
        err.details
            .insert("key1".to_owned(), "value_one".to_owned());
        err.details
            .insert("key2".to_owned(), "value_two".to_owned());
        let pes = vec![
            PatchError {
                code: "E_PATTERN_OWNED",
                op_index: 0,
                target: "App::Shop::Hook_child".to_owned(),
                message: "owned by webhook".to_owned(),
                callsite: Some("App::Shop::Hook".to_owned()),
                nearest: vec!["App::Shop::Hook".to_owned()],
            },
            PatchError {
                code: "E_UNKNOWN_ID",
                op_index: 1,
                target: "App::Shop::missing".to_owned(),
                message: "not found".to_owned(),
                callsite: None,
                nearest: vec!["App::Shop::shop".to_owned()],
            },
        ];

        for fmt in [OutputFormat::Line, OutputFormat::Json] {
            let normal = make_error_propose_result(
                &long_dom,
                "abcdef0123456789",
                err.clone(),
                pes.clone(),
                600,
                fmt,
            );
            assert!(normal.error.is_some());
            assert!(normal.rendered.contains("E_OP_APPLY"));

            let min_tok = if fmt == OutputFormat::Json {
                MIN_PROPOSE_JSON_TOKENS
            } else {
                MIN_PROPOSE_TOKENS
            };
            let shrunk = make_error_propose_result(
                &long_dom,
                "abcdef0123456789",
                err.clone(),
                pes.clone(),
                min_tok,
                fmt,
            );
            assert!(!shrunk.rendered.is_empty());

            let tiny = make_error_propose_result(
                &long_dom,
                "abcdef0123456789",
                err.clone(),
                pes.clone(),
                10,
                fmt,
            );
            assert!(tiny.rendered.contains("E_OP_APPLY"));
        }

        // `render_propose_success` shrinking across Line & Json with long dom + rich diff!
        let rec = ProposalRecord {
            schema_version: 1,
            id: "P-0001".to_owned(),
            status: crate::v02::query::propose::ProposalStatus::Pending,
            catalog_name: long_dom,
            base_digest: "a".repeat(64),
            base_source_digest: "a".repeat(64),
            digest_after: "b".repeat(64),
            after_source_digest: "b".repeat(64),
            default_ns: None,
            title: "T".to_owned(),
            rationale: "R".to_owned(),
            open_questions: Vec::new(),
            ops: Vec::new(),
            evidence: None,
            evidence_id: "wi-aaaaaaa-bbbbbbbb".to_owned(),
            diff: ProposalDiff {
                add: BTreeMap::from([
                    ("port".to_owned(), 3),
                    ("lock".to_owned(), 2),
                    ("schema".to_owned(), 1),
                ]),
                del: BTreeMap::from([("obligation".to_owned(), 1)]),
                modified: BTreeMap::from([("flow".to_owned(), 2), ("machine".to_owned(), 1)]),
                touched_files: vec!["app/a.faro".to_owned()],
                touched_targets: vec!["App::A::c.p".to_owned()],
            },
            normative_changes: 5,
            verdict_after: "BOUNDED_OK(k=2,p=1)".to_owned(),
            block_count: 0,
            total_errors: 0,
            warn_count: 0,
            escalated_exits: 0,
            terminal_exits: 1,
            findings: Vec::new(),
            decision_note: None,
            applied_files: Vec::new(),
        };
        for fmt in [OutputFormat::Line, OutputFormat::Json] {
            assert!(!render_propose_success(&rec, 20, fmt).is_empty());
            assert!(!render_propose_success(&rec, 500, fmt).is_empty());
        }
    }
}
