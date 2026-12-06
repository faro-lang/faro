//! Cycle/diagnostic diff helpers and budget-disciplined `Line` rendering for `v0.2` `faro_what_if`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::Diagnostic;

use crate::query::{OutputFormat, estimate_tokens, json_str};

use super::render_json::render_what_if_json_budgeted;
use super::{MIN_WHAT_IF_TOKENS, VariantComparison, VariantOutcome, WhatIfDepth};

/// Extracts canonical `"<code>: <message>"` cycle diagnostic keys from `diags`.
#[must_use]
pub fn extract_cycle_set(diags: &[(String, Diagnostic)]) -> BTreeSet<String> {
    diags
        .iter()
        .filter(|(_, d)| {
            matches!(
                d.code,
                "E_NAMESPACE_IMPORT_CYCLE"
                    | "E_COMPONENT_CYCLE"
                    | "E_SCHEMA_FK_CYCLE"
                    | "E_LOCK_ORDER_CYCLE"
                    | "E_UNBOUNDED_FLOW_CYCLE"
            )
        })
        .map(|(_, d)| format!("{}: {}", d.code, d.message))
        .collect()
}

pub(super) fn diag_key((path, d): &(String, Diagnostic)) -> String {
    format!("{path}|{}|{}|{}", d.severity, d.code, d.message)
}

/// Builds a multiset count of diagnostics keyed by `(path, severity, code, message)`.
#[must_use]
pub fn diag_multiset(diags: &[(String, Diagnostic)]) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for item in diags {
        *counts.entry(diag_key(item)).or_insert(0) += 1;
    }
    counts
}

pub(super) fn render_budget_error(
    catalog_name: &str,
    short_base: &str,
    max_tokens: usize,
    format: OutputFormat,
) -> String {
    let reason = if max_tokens < MIN_WHAT_IF_TOKENS {
        format!("max_tokens={max_tokens} is below minimum ({MIN_WHAT_IF_TOKENS})")
    } else {
        format!("max_tokens={max_tokens} is too small to fit the minimal response envelope")
    };
    match format {
        OutputFormat::Line => {
            let mut est = 0usize;
            let mut out = String::new();
            for _ in 0..3 {
                out = format!(
                    "FARO what_if dom={catalog_name} base={short_base} tok={est}/{max_tokens} code_sync=unverified\nerror E_BUDGET {reason}\n"
                );
                let next = estimate_tokens(&out);
                if next == est {
                    break;
                }
                est = next;
            }
            if max_tokens >= MIN_WHAT_IF_TOKENS && estimate_tokens(&out) > max_tokens {
                let mut fb_est = 0usize;
                let mut fb = String::new();
                for _ in 0..3 {
                    fb = format!(
                        "FARO what_if base={short_base} tok={fb_est}/{max_tokens}\nerror E_BUDGET\n"
                    );
                    let next = estimate_tokens(&fb);
                    if next == fb_est {
                        break;
                    }
                    fb_est = next;
                }
                fb
            } else {
                out
            }
        }
        OutputFormat::Json => {
            let mut est = 0usize;
            let mut out = String::new();
            for _ in 0..3 {
                out = format!(
                    "{{\"hdr\":{{\"dom\":{},\"base\":{},\"tok_used\":{est},\"tok_cap\":{max_tokens},\"code_sync\":\"unverified\"}},\"error\":{{\"code\":\"E_BUDGET\",\"msg\":{},\"max_tokens\":{max_tokens},\"min_tokens\":{MIN_WHAT_IF_TOKENS}}}}}",
                    json_str(catalog_name),
                    json_str(short_base),
                    json_str(&reason),
                );
                let next = estimate_tokens(&out);
                if next == est {
                    break;
                }
                est = next;
            }
            if max_tokens >= MIN_WHAT_IF_TOKENS && estimate_tokens(&out) > max_tokens {
                format!(
                    "{{\"hdr\":{{\"base\":{},\"tok_cap\":{max_tokens}}},\"error\":{{\"code\":\"E_BUDGET\",\"max_tokens\":{max_tokens},\"min_tokens\":{MIN_WHAT_IF_TOKENS}}}}}",
                    json_str(short_base),
                )
            } else {
                out
            }
        }
    }
}

pub(super) fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}...")
    } else {
        head
    }
}

pub(super) fn render_stale_base(
    catalog_name: &str,
    short_base: &str,
    expected: &str,
    changed_ids: &[String],
    max_tokens: usize,
    format: OutputFormat,
) -> String {
    let mut shown = truncate_chars(expected, 24);
    let mut active_changed: Vec<&str> = changed_ids.iter().map(String::as_str).take(8).collect();
    loop {
        let out = match format {
            OutputFormat::Line => {
                let mut est = 0usize;
                let mut s = String::new();
                let changed_suffix = if active_changed.is_empty() {
                    String::new()
                } else {
                    format!(" changed_ids=[{}]", active_changed.join(","))
                };
                for _ in 0..3 {
                    s = format!(
                        "FARO what_if dom={catalog_name} base={short_base} tok={est}/{max_tokens} code_sync=unverified\nerror E_STALE_BASE requested base `{shown}` does not match current `{short_base}`{changed_suffix}\n"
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
                let mut est = 0usize;
                let mut s = String::new();
                let changed_js: Vec<String> = active_changed.iter().map(|c| json_str(c)).collect();
                for _ in 0..3 {
                    s = format!(
                        "{{\"hdr\":{{\"dom\":{},\"base\":{},\"tok_used\":{est},\"tok_cap\":{max_tokens},\"code_sync\":\"unverified\"}},\"error\":{{\"code\":\"E_STALE_BASE\",\"requested\":{},\"current\":{},\"changed_ids\":[{}]}}}}",
                        json_str(catalog_name),
                        json_str(short_base),
                        json_str(&shown),
                        json_str(short_base),
                        changed_js.join(",")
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
        if max_tokens < MIN_WHAT_IF_TOKENS || estimate_tokens(&out) <= max_tokens {
            return out;
        }
        if active_changed.pop().is_some() {
            continue;
        }
        let len = shown.chars().count();
        if len > 6 {
            let next = truncate_chars(&shown, len / 2);
            if next.chars().count() < len {
                shown = next;
                continue;
            }
        }
        if !shown.is_empty() {
            shown.clear();
            continue;
        }
        return match format {
            OutputFormat::Line => format!("error E_STALE_BASE current={short_base}\n"),
            OutputFormat::Json => format!(
                "{{\"error\":\"E_STALE_BASE\",\"current\":{}}}",
                json_str(short_base)
            ),
        };
    }
}

pub(super) fn render_what_if(
    catalog_name: &str,
    short_base: &str,
    depth: WhatIfDepth,
    max_tokens: usize,
    format: OutputFormat,
    outcomes: &[VariantOutcome],
    compare: Option<&VariantComparison>,
) -> (String, usize) {
    match format {
        OutputFormat::Line => render_what_if_line(
            catalog_name,
            short_base,
            depth,
            max_tokens,
            outcomes,
            compare,
        ),
        OutputFormat::Json => render_what_if_json_budgeted(
            catalog_name,
            short_base,
            depth,
            max_tokens,
            outcomes,
            compare,
        ),
    }
}

fn repair_badge(checked: Option<&str>) -> String {
    match checked {
        None => "?".to_owned(),
        Some(v) if v.starts_with("VIOLATED") => "✗VIOLATED".to_owned(),
        Some(v) if v.starts_with("UNKNOWN") => format!("~{v}"),
        Some(v) => format!("✓{v}"),
    }
}

struct LineItem {
    prio: u8,
    seq: usize,
    is_summary: bool,
    line: String,
    fallbacks: Vec<String>,
}

#[allow(clippy::too_many_lines)]
pub(super) fn render_what_if_line(
    catalog_name: &str,
    short_base: &str,
    depth: WhatIfDepth,
    max_tokens: usize,
    outcomes: &[VariantOutcome],
    compare: Option<&VariantComparison>,
) -> (String, usize) {
    let depth_str = match depth {
        WhatIfDepth::Impact => "impact",
        WhatIfDepth::Prove => "prove",
    };
    let pick_name = compare.map(|c| c.pick.as_str());
    let mut tagged: Vec<LineItem> = Vec::new();
    let mut seq = 0usize;

    for (v_idx, v) in outcomes.iter().enumerate() {
        let compact_tail = format!(
            "block={} warn={} preexisting={} states={} esc={:.2} locks_over_io={} cycles+{}-{} impact={}",
            v.block_count,
            v.warn_count,
            v.preexisting_count,
            v.states_explored,
            v.escalation_share,
            v.locks_over_io,
            v.cycles.added.len(),
            v.cycles.removed.len(),
            v.impact_targets.len()
        );
        let asm_new_part = if v.asm_new.is_empty() {
            String::new()
        } else {
            format!(" asm_new=[{}]", v.asm_new.join(","))
        };
        let full_tail = format!(
            "block={} warn={} preexisting={} asm={}{asm_new_part} states={} esc={:.2} locks_over_io={} cycles+{}-{} impact={}",
            v.block_count,
            v.warn_count,
            v.preexisting_count,
            v.asm_count,
            v.states_explored,
            v.escalation_share,
            v.locks_over_io,
            v.cycles.added.len(),
            v.cycles.removed.len(),
            v.impact_targets.len()
        );
        let compact_line = format!("{} {} {compact_tail}", v.name, v.verdict);
        let no_ev_asm_line = format!(
            "{} {} block={} warn={} preexisting={} asm={} states={} esc={:.2} locks_over_io={} cycles+{}-{} impact={}",
            v.name,
            v.verdict,
            v.block_count,
            v.warn_count,
            v.preexisting_count,
            v.asm_count,
            v.states_explored,
            v.escalation_share,
            v.locks_over_io,
            v.cycles.added.len(),
            v.cycles.removed.len(),
            v.impact_targets.len()
        );
        let primary_line = v.evidence_id.as_deref().map_or_else(
            || format!("{} {} {full_tail}", v.name, v.verdict),
            |ev| format!("{} {} ev={ev} {full_tail}", v.name, v.verdict),
        );
        let mut fallbacks = vec![compact_line];
        if no_ev_asm_line != primary_line {
            fallbacks.push(no_ev_asm_line);
        }

        let is_picked = pick_name.map_or(v_idx == 0, |p| p == v.name);
        let sum_prio = if is_picked { 1 } else { 4 };
        tagged.push(LineItem {
            prio: sum_prio,
            seq,
            is_summary: true,
            line: primary_line,
            fallbacks,
        });
        seq += 1;

        for f in &v.findings {
            let prio = match (is_picked, f.severity == "block") {
                (true, true) => 2,
                (true, false) => 5,
                (false, _) => 6,
            };
            tagged.push(LineItem {
                prio,
                seq,
                is_summary: false,
                line: format!(
                    "  {} {} {} {} ({})",
                    f.severity, f.id, f.code, f.location, f.message
                ),
                fallbacks: Vec::new(),
            });
            seq += 1;
            if !f.core.is_empty() {
                tagged.push(LineItem {
                    prio: 7,
                    seq,
                    is_summary: false,
                    line: format!("    core: {}", f.core.join(" | ")),
                    fallbacks: Vec::new(),
                });
                seq += 1;
            }
            for rep in &f.repairs {
                let badge = repair_badge(rep.checked.as_deref());
                tagged.push(LineItem {
                    prio: 7,
                    seq,
                    is_summary: false,
                    line: format!("    repair {} {badge}: {}", rep.id, rep.ops.join("; ")),
                    fallbacks: Vec::new(),
                });
                seq += 1;
            }
            if !f.cex.is_empty() {
                tagged.push(LineItem {
                    prio: 7,
                    seq,
                    is_summary: false,
                    line: format!("    cex({}): {}", f.cex.len(), f.cex.join(" > ")),
                    fallbacks: Vec::new(),
                });
                seq += 1;
            }
            if let Some(cs) = &f.callsite {
                tagged.push(LineItem {
                    prio: 7,
                    seq,
                    is_summary: false,
                    line: format!("    callsite={cs}"),
                    fallbacks: Vec::new(),
                });
                seq += 1;
            }
            if !f.nearest.is_empty() {
                tagged.push(LineItem {
                    prio: 7,
                    seq,
                    is_summary: false,
                    line: format!("    nearest=[{}]", f.nearest.join(", ")),
                    fallbacks: Vec::new(),
                });
                seq += 1;
            }
        }
        for rank in &v.asm_rank {
            let breaks_shown = if rank.broken_ids.is_empty() {
                format!("{}", rank.breaks.len())
            } else {
                format!("[{}]", rank.broken_ids.join(", "))
            };
            tagged.push(LineItem {
                prio: 7,
                seq,
                is_summary: false,
                line: format!(
                    "  asm_rank {} -> {} breaks={breaks_shown} states_delta={:+}",
                    rank.assumption, rank.verdict_after, rank.states_delta
                ),
                fallbacks: Vec::new(),
            });
            seq += 1;
        }
    }
    if let Some(cmp) = compare {
        tagged.push(LineItem {
            prio: 3,
            seq,
            is_summary: false,
            line: format!("compare rule: {}", cmp.rule),
            fallbacks: Vec::new(),
        });
        seq += 1;
        tagged.push(LineItem {
            prio: 0,
            seq,
            is_summary: false,
            line: format!("pick={}", cmp.pick),
            fallbacks: Vec::new(),
        });
    }

    let mut dropped = 0usize;
    loop {
        let joined: String = tagged
            .iter()
            .map(|it| it.line.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let rendered = format_what_if_line_converged(
            catalog_name,
            short_base,
            depth_str,
            outcomes.len(),
            max_tokens,
            dropped,
            &joined,
        );
        if estimate_tokens(&rendered) <= max_tokens || tagged.is_empty() {
            return (rendered, dropped);
        }
        let highest_prio = tagged.iter().map(|it| it.prio).max().unwrap_or(0);
        if highest_prio <= 6 {
            let mut shrank_summary = false;
            for item in tagged.iter_mut().rev() {
                if item.is_summary
                    && let Some(shorter) = item.fallbacks.pop()
                {
                    item.line = shorter;
                    dropped += 1;
                    shrank_summary = true;
                    break;
                }
            }
            if shrank_summary {
                continue;
            }
        }
        if let Some((drop_idx, _)) = tagged
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.prio.cmp(&b.prio).then_with(|| a.seq.cmp(&b.seq)))
        {
            tagged.remove(drop_idx);
            dropped += 1;
        } else {
            return (rendered, dropped);
        }
    }
}

pub(super) fn format_what_if_line_converged(
    catalog_name: &str,
    short_base: &str,
    depth_str: &str,
    variant_count: usize,
    max_tokens: usize,
    truncated: usize,
    body: &str,
) -> String {
    let mut est = 0usize;
    let mut out = String::new();
    for _ in 0..3 {
        out = format!(
            "FARO what_if dom={catalog_name} base={short_base} depth={depth_str} variants={variant_count} tok={est}/{max_tokens} code_sync=unverified truncated={truncated}\n{body}\n"
        );
        let next = estimate_tokens(&out);
        if next == est {
            break;
        }
        est = next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::what_if::eval::internal_panic_outcome;
    use crate::query::what_if::{
        CycleDelta, FindingRepair, VariantComparison, VariantOutcome, WhatIfFinding,
    };

    #[test]
    fn render_what_if_covers_panic_unknown_compare_stale_and_tight_truncation() {
        let panic_out = internal_panic_outcome("v_panic", "abcdef0123456789");
        assert!(panic_out.verdict.starts_with("UNKNOWN("));

        let rich_v = VariantOutcome {
            name: "v1".to_owned(),
            effective_ops: Vec::new(),
            digest_after: "1234567890abcdef".to_owned(),
            evidence_id: Some("wi-abcdef0-12345678".to_owned()),
            verdict: "VIOLATED(1)".to_owned(),
            block_count: 2,
            warn_count: 1,
            preexisting_count: 1,
            asm_count: 2,
            asm_new: vec!["r_new@f".to_owned()],
            states_explored: 42,
            escalated_exits: 1,
            terminal_exits: 4,
            escalation_share: 0.25,
            locks_over_io: 1,
            impact_targets: vec!["App::A::c.p".to_owned()],
            cycles: CycleDelta {
                added: vec!["A -> B".to_owned()],
                removed: vec!["C -> D".to_owned()],
            },
            patch_errors: Vec::new(),
            findings: vec![
                WhatIfFinding {
                    id: "F1".to_owned(),
                    severity: "block",
                    code: "E_TEST",
                    location: "app/a.faro".to_owned(),
                    message: "long blocking finding message for truncation loop coverage"
                        .to_owned(),
                    is_new: true,
                    core: vec!["clause_a".to_owned(), "clause_b".to_owned()],
                    repairs: vec![FindingRepair {
                        id: "R1".to_owned(),
                        ops: vec!["set App::A::c.p.env_err += 'E'".to_owned()],
                        checked: Some("VIABLE".to_owned()),
                    }],
                    cex: vec!["step s1".to_owned(), "step s2".to_owned()],
                    callsite: Some("App::A::Hook".to_owned()),
                    nearest: vec!["App::A::c.p".to_owned()],
                },
                WhatIfFinding {
                    id: "F2".to_owned(),
                    severity: "warn",
                    code: "W_TEST",
                    location: "app/a.faro".to_owned(),
                    message: "warning message".to_owned(),
                    is_new: false,
                    core: Vec::new(),
                    repairs: Vec::new(),
                    cex: Vec::new(),
                    callsite: None,
                    nearest: Vec::new(),
                },
            ],
            asm_rank: Vec::new(),
            asm_sensitivity: Vec::new(),
        };
        let mut v2 = rich_v.clone();
        v2.name = "v2".to_owned();
        v2.verdict = "BOUNDED_OK(k=2,p=1)".to_owned();
        v2.block_count = 0;

        let cmp = VariantComparison {
            rule: "verdict_tier,block_count",
            pick: "v2".to_owned(),
            ranking: vec!["v2".to_owned(), "v1".to_owned()],
        };

        for cap in [2000, 180, MIN_WHAT_IF_TOKENS] {
            let (out, _trunc) = render_what_if_line(
                "very_long_domain_name_for_render_coverage",
                "abcdef0",
                WhatIfDepth::Prove,
                cap,
                &[rich_v.clone(), v2.clone(), panic_out.clone()],
                Some(&cmp),
            );
            assert!(!out.is_empty());
        }
        let _ = render_budget_error("dom", "abcdef0", 10, OutputFormat::Line);
        let _ = render_budget_error("dom", "abcdef0", 10, OutputFormat::Json);

        // Exercise `render_stale_base_error` shrinking across Line & Json (popping changed_ids,
        // truncating requested base, clearing requested base, minimal fallback).
        let changed: Vec<String> = (0..12).map(|i| format!("App::LongNs::item_{i}")).collect();
        let long_req = "0".repeat(80);
        let long_dom = "d".repeat(200);
        for fmt in [OutputFormat::Line, OutputFormat::Json] {
            let s_norm = render_stale_base(&long_dom, "abcdef0", &long_req, &changed, 600, fmt);
            assert!(s_norm.contains("E_STALE_BASE"));
            let s_tight = render_stale_base(
                &long_dom,
                "abcdef0",
                &long_req,
                &changed,
                MIN_WHAT_IF_TOKENS,
                fmt,
            );
            assert!(s_tight.contains("E_STALE_BASE"));
        }
    }
}
