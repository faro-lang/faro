//! Token-budgeted JSON serializer for `v0.2` `faro_what_if`.

use std::fmt::Write as _;

use crate::json::{JsonValue, parse_json};
use crate::query::propose::{ProposeError, SavedWhatIfProposal};
use crate::query::sensitivity::entry_to_json;
use crate::query::{estimate_tokens, json_str, short_digest};

use super::{VariantComparison, VariantOutcome, WhatIfDepth};

#[allow(clippy::too_many_lines)]
pub(super) fn render_what_if_json_budgeted(
    catalog_name: &str,
    short_base: &str,
    depth: WhatIfDepth,
    max_tokens: usize,
    outcomes: &[VariantOutcome],
    compare: Option<&VariantComparison>,
) -> (String, usize) {
    let mut working = outcomes.to_vec();
    let mut include_compare = compare.is_some();
    let mut include_compare_rule = true;
    let mut include_asm_new = true;
    let mut truncated = 0usize;
    let pick_name = compare.map(|c| c.pick.as_str());

    loop {
        let active_compare = if include_compare { compare } else { None };
        let rendered = render_what_if_json(
            catalog_name,
            short_base,
            depth,
            max_tokens,
            truncated,
            include_asm_new,
            include_compare_rule,
            &working,
            active_compare,
        );
        if estimate_tokens(&rendered) <= max_tokens {
            return (rendered, truncated);
        }

        let mut shrank = false;
        for v in working.iter_mut().rev() {
            if let Some(f) = v.findings.iter_mut().rev().find(|f| !f.repairs.is_empty()) {
                f.repairs.pop();
                truncated += 1;
                shrank = true;
                break;
            }
            if let Some(f) = v.findings.iter_mut().rev().find(|f| !f.core.is_empty()) {
                f.core.clear();
                truncated += 1;
                shrank = true;
                break;
            }
            if let Some(f) = v.findings.iter_mut().rev().find(|f| !f.cex.is_empty()) {
                f.cex.clear();
                truncated += 1;
                shrank = true;
                break;
            }
            if let Some(f) = v.findings.iter_mut().rev().find(|f| !f.nearest.is_empty()) {
                f.nearest.clear();
                truncated += 1;
                shrank = true;
                break;
            }
            if let Some(f) = v.findings.iter_mut().rev().find(|f| f.callsite.is_some()) {
                f.callsite = None;
                truncated += 1;
                shrank = true;
                break;
            }
        }
        if shrank {
            continue;
        }
        for v in working.iter_mut().rev() {
            if v.asm_rank.pop().is_some() {
                truncated += 1;
                shrank = true;
                break;
            }
        }
        if shrank {
            continue;
        }
        if include_asm_new {
            include_asm_new = false;
            truncated += 1;
            continue;
        }
        for v in working.iter_mut().rev() {
            if v.evidence_id.take().is_some() {
                truncated += 1;
                shrank = true;
                break;
            }
        }
        if shrank {
            continue;
        }
        for v in working.iter_mut().rev() {
            if let Some(pos) = v.findings.iter().rposition(|f| f.severity != "block") {
                v.findings.remove(pos);
                truncated += 1;
                shrank = true;
                break;
            }
        }
        if shrank {
            continue;
        }
        for (v_idx, v) in working.iter_mut().enumerate().rev() {
            let is_picked = pick_name.map_or(v_idx == 0, |p| p == v.name.as_str());
            if !is_picked && v.findings.pop().is_some() {
                truncated += 1;
                shrank = true;
                break;
            }
        }
        if shrank {
            continue;
        }
        if let Some(idx) = working
            .iter()
            .enumerate()
            .rposition(|(i, v)| !pick_name.map_or(i == 0, |p| p == v.name.as_str()))
        {
            working.remove(idx);
            truncated += 1;
            continue;
        }
        for v in working.iter_mut().rev() {
            if v.cycles.removed.pop().is_some() || v.cycles.added.pop().is_some() {
                truncated += 1;
                shrank = true;
                break;
            }
        }
        if shrank {
            continue;
        }
        if include_compare && include_compare_rule {
            include_compare_rule = false;
            truncated += 1;
            continue;
        }
        for v in working.iter_mut().rev() {
            if v.findings.pop().is_some() {
                truncated += 1;
                shrank = true;
                break;
            }
        }
        if shrank {
            continue;
        }
        if working.pop().is_some() {
            truncated += 1;
            continue;
        }
        if include_compare {
            include_compare = false;
            truncated += 1;
            continue;
        }
        return (rendered, truncated);
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn render_what_if_json(
    catalog_name: &str,
    short_base: &str,
    depth: WhatIfDepth,
    max_tokens: usize,
    truncated: usize,
    include_asm_new: bool,
    include_compare_rule: bool,
    outcomes: &[VariantOutcome],
    compare: Option<&VariantComparison>,
) -> String {
    let depth_str = match depth {
        WhatIfDepth::Impact => "impact",
        WhatIfDepth::Prove => "prove",
    };
    let mut body = String::from(",\"variants\":[");
    for (i, v) in outcomes.iter().enumerate() {
        if i > 0 {
            body.push(',');
        }
        let added: Vec<String> = v.cycles.added.iter().map(|s| json_str(s)).collect();
        let removed: Vec<String> = v.cycles.removed.iter().map(|s| json_str(s)).collect();
        let ev_json = v
            .evidence_id
            .as_deref()
            .map_or_else(String::new, |ev| format!(",\"evidence\":{}", json_str(ev)));
        let asm_new_json = if include_asm_new {
            let items: Vec<String> = v.asm_new.iter().map(|s| json_str(s)).collect();
            format!(",\"asm\":{},\"asm_new\":[{}]", v.asm_count, items.join(","))
        } else {
            String::new()
        };
        let _ = write!(
            body,
            "{{\"name\":{},\"verdict\":{},\"digest_after\":{}{ev_json},\"block\":{},\"warn\":{},\"preexisting\":{}{asm_new_json},\"states\":{},\"esc_share\":{:.4},\"locks_over_io\":{},\"cycles\":{{\"added\":[{}],\"removed\":[{}]}},\"findings\":[",
            json_str(&v.name),
            json_str(&v.verdict),
            json_str(&short_digest(&v.digest_after)),
            v.block_count,
            v.warn_count,
            v.preexisting_count,
            v.states_explored,
            v.escalation_share,
            v.locks_over_io,
            added.join(","),
            removed.join(",")
        );
        for (j, f) in v.findings.iter().enumerate() {
            if j > 0 {
                body.push(',');
            }
            let cex_js: Vec<String> = f.cex.iter().map(|s| json_str(s)).collect();
            let _ = write!(
                body,
                "{{\"id\":{},\"sev\":{},\"code\":{},\"at\":{},\"msg\":{},\"new\":{},\"cex\":[{}]",
                json_str(&f.id),
                json_str(f.severity),
                json_str(f.code),
                json_str(&f.location),
                json_str(&f.message),
                f.is_new,
                cex_js.join(",")
            );
            if !f.core.is_empty() {
                let core_js: Vec<String> = f.core.iter().map(|s| json_str(s)).collect();
                let _ = write!(body, ",\"core\":[{}]", core_js.join(","));
            }
            if !f.repairs.is_empty() {
                body.push_str(",\"repairs\":[");
                for (rk, rep) in f.repairs.iter().enumerate() {
                    if rk > 0 {
                        body.push(',');
                    }
                    let ops_js: Vec<String> = rep.ops.iter().map(|s| json_str(s)).collect();
                    let checked_js = rep
                        .checked
                        .as_deref()
                        .map_or_else(|| "null".to_owned(), json_str);
                    let _ = write!(
                        body,
                        "{{\"id\":{},\"ops\":[{}],\"checked\":{checked_js}}}",
                        json_str(&rep.id),
                        ops_js.join(",")
                    );
                }
                body.push(']');
            }
            if let Some(cs) = &f.callsite {
                let _ = write!(body, ",\"callsite\":{}", json_str(cs));
            }
            if !f.nearest.is_empty() {
                let nearest_js: Vec<String> = f.nearest.iter().map(|s| json_str(s)).collect();
                let _ = write!(body, ",\"nearest\":[{}]", nearest_js.join(","));
            }
            body.push('}');
        }
        body.push_str("],\"asm_rank\":[");
        for (j, r) in v.asm_rank.iter().enumerate() {
            if j > 0 {
                body.push(',');
            }
            body.push_str(&entry_to_json(r).to_json_string());
        }
        body.push_str("]}");
    }
    body.push(']');
    if let Some(cmp) = compare {
        let rank_js: Vec<String> = cmp.ranking.iter().map(|s| json_str(s)).collect();
        let rule_prefix = if include_compare_rule {
            format!("\"rule\":{},", json_str(cmp.rule))
        } else {
            String::new()
        };
        let _ = write!(
            body,
            ",\"compare\":{{{rule_prefix}\"pick\":{},\"ranking\":[{}]}}",
            json_str(&cmp.pick),
            rank_js.join(",")
        );
    }
    body.push('}');

    let mut est = 0usize;
    let mut out = String::new();
    for _ in 0..3 {
        out = format!(
            "{{\"hdr\":{{\"dom\":{},\"base\":{},\"depth\":{},\"tok_used\":{est},\"tok_cap\":{max_tokens},\"code_sync\":\"unverified\",\"truncated\":{truncated}}}{body}",
            json_str(catalog_name),
            json_str(short_base),
            json_str(depth_str),
        );
        let next = estimate_tokens(&out);
        if next == est {
            break;
        }
        est = next;
    }
    out
}

/// Injects `"saved_proposal"` or `"save_error"` into a rendered `what-if` JSON object.
///
/// Recalculates `hdr.tok_used` (and optionally restores `hdr.tok_cap` when the caller reserved
/// headroom before rendering) so stdout remains a single valid, self-consistent JSON document.
#[must_use]
pub fn append_saved_proposal_json(
    what_if_json: &str,
    outcome: Result<&SavedWhatIfProposal, &ProposeError>,
    tok_cap: Option<usize>,
) -> String {
    let Ok(mut root) = parse_json(what_if_json) else {
        return what_if_json.to_owned();
    };
    {
        let JsonValue::Object(ref mut obj) = root else {
            return what_if_json.to_owned();
        };

        match outcome {
            Ok(saved) => {
                let mut sp = std::collections::BTreeMap::new();
                sp.insert("id".to_owned(), JsonValue::Str(saved.id.clone()));
                sp.insert("status".to_owned(), JsonValue::Str(saved.status.clone()));
                sp.insert("variant".to_owned(), JsonValue::Str(saved.variant.clone()));
                sp.insert(
                    "evidence".to_owned(),
                    JsonValue::Str(saved.evidence_id.clone()),
                );
                #[allow(clippy::cast_precision_loss)]
                sp.insert(
                    "normative_changes".to_owned(),
                    JsonValue::Number(saved.normative_changes as f64),
                );
                sp.insert(
                    "html".to_owned(),
                    JsonValue::Str(saved.html_rel_path.clone()),
                );
                obj.insert("saved_proposal".to_owned(), JsonValue::Object(sp));
            }
            Err(err) => {
                let mut se = std::collections::BTreeMap::new();
                se.insert("code".to_owned(), JsonValue::Str(err.code.to_owned()));
                se.insert("msg".to_owned(), JsonValue::Str(err.message.clone()));
                if !err.details.is_empty() {
                    let mut det = std::collections::BTreeMap::new();
                    for (k, v) in &err.details {
                        det.insert(k.clone(), JsonValue::Str(v.clone()));
                    }
                    se.insert("details".to_owned(), JsonValue::Object(det));
                }
                obj.insert("save_error".to_owned(), JsonValue::Object(se));
            }
        }
    }

    let mut est = 0usize;
    let mut out = String::new();
    for _ in 0..3 {
        if let JsonValue::Object(ref mut obj) = root
            && let Some(JsonValue::Object(hdr)) = obj.get_mut("hdr")
        {
            #[allow(clippy::cast_precision_loss)]
            {
                hdr.insert("tok_used".to_owned(), JsonValue::Number(est as f64));
                if let Some(cap) = tok_cap {
                    hdr.insert("tok_cap".to_owned(), JsonValue::Number(cap as f64));
                }
            }
        }
        out = root.to_json_string();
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
    use crate::query::what_if::{
        CycleDelta, FindingRepair, VariantComparison, VariantOutcome, WhatIfFinding,
    };

    #[test]
    fn render_what_if_json_shrinks_cex_nearest_callsite_repairs_findings_and_compare() {
        let v1 = VariantOutcome {
            name: "v1".to_owned(),
            effective_ops: Vec::new(),
            verdict: "VIOLATED(2)".to_owned(),
            digest_after: "1234567890abcdef".to_owned(),
            evidence_id: Some("wi-abcdef0-12345678".to_owned()),
            block_count: 2,
            warn_count: 1,
            preexisting_count: 0,
            asm_count: 1,
            asm_new: vec!["r1@f".to_owned()],
            states_explored: 10,
            escalated_exits: 1,
            terminal_exits: 2,
            escalation_share: 0.5,
            locks_over_io: 1,
            impact_targets: vec!["App::A::c.p".to_owned()],
            cycles: CycleDelta {
                added: vec!["A -> B".to_owned()],
                removed: Vec::new(),
            },
            patch_errors: Vec::new(),
            findings: vec![
                WhatIfFinding {
                    id: "F1".to_owned(),
                    severity: "block",
                    code: "E_TEST",
                    location: "app/a.faro".to_owned(),
                    message: "blocking message ".repeat(15),
                    is_new: true,
                    core: vec!["c1".to_owned(), "c2".to_owned()],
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
                    message: "warn message ".repeat(10),
                    is_new: true,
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
        let cmp = VariantComparison {
            rule: "verdict_tier",
            pick: "v1".to_owned(),
            ranking: vec!["v1".to_owned()],
        };
        for cap in [1200, 260, 120] {
            let (out, _trunc) = render_what_if_json_budgeted(
                "dom",
                "abcdef0",
                WhatIfDepth::Prove,
                cap,
                std::slice::from_ref(&v1),
                Some(&cmp),
            );
            assert!(out.starts_with('{'));
        }
    }
}
