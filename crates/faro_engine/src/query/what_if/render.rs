//! Cycle/diagnostic diff helpers and budget-disciplined `Line` rendering for `faro_what_if`.

use std::collections::{BTreeMap, BTreeSet};

use crate::diag::Diagnostic;
use crate::query::{OutputFormat, estimate_tokens, json_str};

use super::render_json::render_what_if_json_budgeted;
use super::{MIN_WHAT_IF_TOKENS, VariantComparison, VariantOutcome, WhatIfDepth};

/// Extracts canonical `"<code>: <message>"` cycle diagnostic keys from `diags`.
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
        // Priority 0 = `pick=...` line, 1 = picked/sole variant summary,
        // 2 = picked/sole `block` findings, 3 = compare rule, 4 = losing variant summary,
        // 5 = picked/sole `warn` findings, 6 = losing variant findings,
        // 7 = core/repairs/cex/callsite/nearest/asm_rank.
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
        // Stored in pop order: try stripping `ev=`/`asm_new=` first, then strip `asm=` too.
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
        // Before dropping losing/picked findings or summaries, strip optional `ev=`,
        // `asm_new=`, and `asm=` tokens from variant summaries.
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
    use super::super::eval::internal_panic_outcome;

    #[test]
    fn internal_panic_outcome_emits_honest_unknown_verdict() {
        let out = internal_panic_outcome("v_panicked", "abcdef1234567890");
        assert_eq!(out.name, "v_panicked");
        assert_eq!(out.verdict, "UNKNOWN(internal_panic)");
        assert_eq!(out.block_count, 1);
        assert_eq!(out.findings.len(), 1);
        assert_eq!(out.findings[0].code, "E_INTERNAL");
    }
}
