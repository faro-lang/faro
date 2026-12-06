//! Deterministic token-budgeted `Line` and `Json` rendering for `faro_diff`.

use std::collections::BTreeMap;

use crate::check::e3::TrustedContract;
use crate::json::JsonValue;
use crate::query::what_if::WhatIfDepth;
use crate::query::{OutputFormat, estimate_tokens, json_str, short_digest};

use super::{CatalogDiffReport, DiffFinding, DiffItem, FlowVerdictDelta};

pub(super) fn render_budget_error(
    name_a: &str,
    name_b: &str,
    max_tokens: usize,
    min_tokens: usize,
    format: OutputFormat,
) -> String {
    let msg = format!("max_tokens={max_tokens} is below minimum required budget ({min_tokens})");
    match format {
        OutputFormat::Line => {
            format!("FARO diff a={name_a} -> b={name_b} tok=0/{max_tokens}\nerror E_BUDGET {msg}\n")
        }
        OutputFormat::Json => format!(
            "{{\"hdr\":{{\"a\":{},\"b\":{},\"tok\":[0,{max_tokens}]}},\"error\":{{\"code\":\"E_BUDGET\",\"msg\":{}}}}}",
            json_str(name_a),
            json_str(name_b),
            json_str(&msg)
        ),
    }
}

pub(super) fn render_diff(
    report: &CatalogDiffReport,
    max_tokens: usize,
    format: OutputFormat,
) -> (String, usize) {
    match format {
        OutputFormat::Line => render_diff_line(report, max_tokens),
        OutputFormat::Json => render_diff_json(report, max_tokens),
    }
}

const fn depth_str(depth: WhatIfDepth) -> &'static str {
    match depth {
        WhatIfDepth::Impact => "impact",
        WhatIfDepth::Prove => "prove",
    }
}

fn fmt_count_map(map: &BTreeMap<String, usize>) -> String {
    let total: usize = map.values().sum();
    if total == 0 {
        return "0".to_owned();
    }
    let parts: Vec<String> = map.iter().map(|(k, v)| format!("{k}:{v}")).collect();
    format!("{total}({})", parts.join(","))
}

#[allow(clippy::too_many_lines)]
fn build_line_rows(report: &CatalogDiffReport) -> Vec<(u8, String)> {
    // Lower priority number = higher retention priority under tight `max_tokens`.
    let mut rows: Vec<(u8, String)> = Vec::new();

    rows.push((
        0,
        format!(
            "VERDICT {} -> {} (err {}->{}, warn {}->{})",
            report.verdicts.verdict_before,
            report.verdicts.verdict_after,
            report.verdicts.error_count_before,
            report.verdicts.error_count_after,
            report.verdicts.warn_count_before,
            report.verdicts.warn_count_after,
        ),
    ));

    if !report.regression_reasons.is_empty() {
        rows.push((
            0,
            format!("REGRESSION {}", report.regression_reasons.join("; ")),
        ));
    }

    rows.push((
        1,
        format!(
            "STRUCT add={} del={} mod={} files=+{}/-{}/~{}",
            fmt_count_map(&report.structural.add_counts),
            fmt_count_map(&report.structural.del_counts),
            fmt_count_map(&report.structural.mod_counts),
            report.structural.added_files.len(),
            report.structural.removed_files.len(),
            report.structural.modified_files.len(),
        ),
    ));

    for fd in &report.verdicts.flow_deltas {
        let before = fd.before.as_deref().unwrap_or("<absent>");
        let after = fd.after.as_deref().unwrap_or("<removed>");
        rows.push((
            1,
            format!(
                "FLOW {} {before} -> {after} (states {}->{}, esc {}/{}->{}/{})",
                fd.flow_fqn,
                fd.states_before,
                fd.states_after,
                fd.escalated_before,
                fd.terminal_before,
                fd.escalated_after,
                fd.terminal_after,
            ),
        ));
    }

    for f in &report.verdicts.added_findings {
        let prio = if f.severity == "block" { 1 } else { 2 };
        rows.push((
            prio,
            format!(
                "FINDING +[{}] {} {}: {}",
                f.severity, f.code, f.location, f.message
            ),
        ));
    }
    for f in &report.verdicts.resolved_findings {
        rows.push((
            2,
            format!(
                "FINDING -[{}] {} {}: {}",
                f.severity, f.code, f.location, f.message
            ),
        ));
    }

    for c in &report.verdicts.cycles.added {
        rows.push((1, format!("CYCLE +{c}")));
    }
    for c in &report.verdicts.cycles.removed {
        rows.push((2, format!("CYCLE -{c}")));
    }

    for r in &report.relaxations.added_wired_sites {
        rows.push((1, format!("RELAX_SITE +{r}")));
    }
    for r in &report.relaxations.removed_wired_sites {
        rows.push((2, format!("RELAX_SITE -{r}")));
    }
    for r in &report.relaxations.added_declared {
        rows.push((2, format!("RELAX_DECL +{r}")));
    }
    for r in &report.relaxations.removed_declared {
        rows.push((3, format!("RELAX_DECL -{r}")));
    }

    for tc in &report.trust_anchors.added_trusted_contracts {
        rows.push((
            2,
            format!(
                "TRUST_ANCHOR +trusted_contract {} ({} omits [{}])",
                tc.port_fqn,
                tc.machine,
                tc.omitted_states.join(",")
            ),
        ));
    }
    for tc in &report.trust_anchors.removed_trusted_contracts {
        rows.push((
            3,
            format!(
                "TRUST_ANCHOR -trusted_contract {} ({})",
                tc.port_fqn, tc.machine
            ),
        ));
    }
    for fqn in &report.trust_anchors.added_extern_fns {
        rows.push((2, format!("TRUST_ANCHOR +extern_fn {fqn}")));
    }
    for fqn in &report.trust_anchors.removed_extern_fns {
        rows.push((3, format!("TRUST_ANCHOR -extern_fn {fqn}")));
    }
    for fqn in &report.trust_anchors.added_design_only_invariants {
        rows.push((2, format!("TRUST_ANCHOR +design_only_invariant {fqn}")));
    }
    for fqn in &report.trust_anchors.removed_design_only_invariants {
        rows.push((3, format!("TRUST_ANCHOR -design_only_invariant {fqn}")));
    }

    for item in &report.structural.added_items {
        rows.push((3, format!("ITEM +{} {}", item.kind, item.fqn)));
    }
    for item in &report.structural.removed_items {
        rows.push((3, format!("ITEM -{} {}", item.kind, item.fqn)));
    }
    for item in &report.structural.modified_items {
        rows.push((3, format!("ITEM ~{} {}", item.kind, item.fqn)));
    }

    for (rel, diff_txt) in &report.structural.unified_diffs {
        rows.push((4, format!("DIFF {rel}\n{diff_txt}")));
    }

    rows
}

fn render_diff_line(report: &CatalogDiffReport, max_tokens: usize) -> (String, usize) {
    let a7 = short_digest(&report.catalog_a.digest);
    let b7 = short_digest(&report.catalog_b.digest);
    let depth = depth_str(report.depth);
    let mut rows = build_line_rows(report);
    let mut truncated = 0usize;

    loop {
        let mut body = String::new();
        for (_, line) in &rows {
            body.push_str(line);
            if !line.ends_with('\n') {
                body.push('\n');
            }
        }
        let mut est = 0usize;
        let mut out = String::new();
        for _ in 0..3 {
            let trunc_sfx = if truncated > 0 {
                format!(" truncated={truncated}")
            } else {
                String::new()
            };
            out = format!(
                "FARO diff a={}({a7}) -> b={}({b7}) depth={depth} norm={} reg={} tok={est}/{max_tokens}{trunc_sfx}\n{body}",
                report.catalog_a.name,
                report.catalog_b.name,
                report.structural.normative_changes,
                report.has_regression,
            );
            let next = estimate_tokens(&out);
            if next == est {
                break;
            }
            est = next;
        }

        if estimate_tokens(&out) <= max_tokens || rows.is_empty() {
            return (out, truncated);
        }

        // Drop the lowest-priority (highest prio number, latest index) row first.
        if let Some((drop_idx, _)) = rows
            .iter()
            .enumerate()
            .max_by(|(ia, (pa, _)), (ib, (pb, _))| pa.cmp(pb).then_with(|| ia.cmp(ib)))
        {
            rows.remove(drop_idx);
            truncated += 1;
        } else {
            return (out, truncated);
        }
    }
}

struct DiffJsonLimits {
    include_unified: bool,
    include_cex: bool,
    include_counts: bool,
    item_limit: usize,
    file_limit: usize,
    trust_limit: usize,
    flow_limit: usize,
    relax_limit: usize,
    cycle_limit: usize,
    finding_limit: usize,
    reason_limit: usize,
}

impl DiffJsonLimits {
    fn full(report: &CatalogDiffReport) -> Self {
        let item_limit = report
            .structural
            .added_items
            .len()
            .max(report.structural.removed_items.len())
            .max(report.structural.modified_items.len());
        let file_limit = report
            .structural
            .added_files
            .len()
            .max(report.structural.removed_files.len())
            .max(report.structural.modified_files.len());
        let trust_limit = report
            .trust_anchors
            .added_trusted_contracts
            .len()
            .max(report.trust_anchors.removed_trusted_contracts.len())
            .max(report.trust_anchors.added_extern_fns.len())
            .max(report.trust_anchors.removed_extern_fns.len())
            .max(report.trust_anchors.added_design_only_invariants.len())
            .max(report.trust_anchors.removed_design_only_invariants.len());
        let relax_limit = report
            .relaxations
            .added_declared
            .len()
            .max(report.relaxations.removed_declared.len())
            .max(report.relaxations.added_wired_sites.len())
            .max(report.relaxations.removed_wired_sites.len());
        let cycle_limit = report
            .verdicts
            .cycles
            .added
            .len()
            .max(report.verdicts.cycles.removed.len());
        let finding_limit = report
            .verdicts
            .added_findings
            .len()
            .max(report.verdicts.resolved_findings.len());
        Self {
            include_unified: !report.structural.unified_diffs.is_empty(),
            include_cex: true,
            include_counts: true,
            item_limit,
            file_limit,
            trust_limit,
            flow_limit: report.verdicts.flow_deltas.len(),
            relax_limit,
            cycle_limit,
            finding_limit,
            reason_limit: report.regression_reasons.len(),
        }
    }

    fn has_visible_cex(&self, report: &CatalogDiffReport) -> bool {
        report
            .verdicts
            .added_findings
            .iter()
            .take(self.finding_limit)
            .chain(
                report
                    .verdicts
                    .resolved_findings
                    .iter()
                    .take(self.finding_limit),
            )
            .any(|f| !f.cex.is_empty())
    }

    #[allow(clippy::too_many_lines)]
    fn count_omitted(&self, report: &CatalogDiffReport) -> usize {
        let mut omitted = 0usize;
        if !self.include_unified {
            omitted += report.structural.unified_diffs.len();
        }
        if !self.include_cex {
            omitted += report
                .verdicts
                .added_findings
                .iter()
                .take(self.finding_limit)
                .chain(
                    report
                        .verdicts
                        .resolved_findings
                        .iter()
                        .take(self.finding_limit),
                )
                .filter(|f| !f.cex.is_empty())
                .count();
        }
        if !self.include_counts {
            omitted += report.structural.add_counts.len()
                + report.structural.del_counts.len()
                + report.structural.mod_counts.len();
        }
        omitted += report
            .structural
            .added_items
            .len()
            .saturating_sub(self.item_limit)
            + report
                .structural
                .removed_items
                .len()
                .saturating_sub(self.item_limit)
            + report
                .structural
                .modified_items
                .len()
                .saturating_sub(self.item_limit);
        omitted += report
            .structural
            .added_files
            .len()
            .saturating_sub(self.file_limit)
            + report
                .structural
                .removed_files
                .len()
                .saturating_sub(self.file_limit)
            + report
                .structural
                .modified_files
                .len()
                .saturating_sub(self.file_limit);
        omitted += report
            .trust_anchors
            .added_trusted_contracts
            .len()
            .saturating_sub(self.trust_limit)
            + report
                .trust_anchors
                .removed_trusted_contracts
                .len()
                .saturating_sub(self.trust_limit)
            + report
                .trust_anchors
                .added_extern_fns
                .len()
                .saturating_sub(self.trust_limit)
            + report
                .trust_anchors
                .removed_extern_fns
                .len()
                .saturating_sub(self.trust_limit)
            + report
                .trust_anchors
                .added_design_only_invariants
                .len()
                .saturating_sub(self.trust_limit)
            + report
                .trust_anchors
                .removed_design_only_invariants
                .len()
                .saturating_sub(self.trust_limit);
        omitted += report
            .verdicts
            .flow_deltas
            .len()
            .saturating_sub(self.flow_limit);
        omitted += report
            .relaxations
            .added_declared
            .len()
            .saturating_sub(self.relax_limit)
            + report
                .relaxations
                .removed_declared
                .len()
                .saturating_sub(self.relax_limit)
            + report
                .relaxations
                .added_wired_sites
                .len()
                .saturating_sub(self.relax_limit)
            + report
                .relaxations
                .removed_wired_sites
                .len()
                .saturating_sub(self.relax_limit);
        omitted += report
            .verdicts
            .cycles
            .added
            .len()
            .saturating_sub(self.cycle_limit)
            + report
                .verdicts
                .cycles
                .removed
                .len()
                .saturating_sub(self.cycle_limit);
        omitted += report
            .verdicts
            .added_findings
            .len()
            .saturating_sub(self.finding_limit)
            + report
                .verdicts
                .resolved_findings
                .len()
                .saturating_sub(self.finding_limit);
        omitted += report
            .regression_reasons
            .len()
            .saturating_sub(self.reason_limit);
        omitted
    }

    fn shrink_once(&mut self, report: &CatalogDiffReport) -> bool {
        if self.include_unified {
            self.include_unified = false;
            return true;
        }
        if self.include_cex && self.has_visible_cex(report) {
            self.include_cex = false;
            return true;
        }
        if self.item_limit > 0 {
            self.item_limit /= 2;
            return true;
        }
        if self.file_limit > 0 {
            self.file_limit /= 2;
            return true;
        }
        if self.trust_limit > 0 {
            self.trust_limit /= 2;
            return true;
        }
        if self.flow_limit > 0 {
            self.flow_limit /= 2;
            return true;
        }
        if self.relax_limit > 0 {
            self.relax_limit /= 2;
            return true;
        }
        if self.cycle_limit > 0 {
            self.cycle_limit /= 2;
            return true;
        }
        if self.finding_limit > 0 {
            self.finding_limit /= 2;
            return true;
        }
        if self.reason_limit > 0 {
            self.reason_limit /= 2;
            return true;
        }
        if self.include_counts
            && (!report.structural.add_counts.is_empty()
                || !report.structural.del_counts.is_empty()
                || !report.structural.mod_counts.is_empty())
        {
            self.include_counts = false;
            return true;
        }
        false
    }
}

fn render_diff_json(report: &CatalogDiffReport, max_tokens: usize) -> (String, usize) {
    let mut lim = DiffJsonLimits::full(report);

    loop {
        let truncated = lim.count_omitted(report);
        let mut est = 0usize;
        let mut out = String::new();
        for _ in 0..3 {
            let val = build_diff_json_value(report, est, max_tokens, truncated, &lim);
            out = val.to_json_string();
            let next = estimate_tokens(&out);
            if next == est {
                break;
            }
            est = next;
        }
        if estimate_tokens(&out) <= max_tokens || !lim.shrink_once(report) {
            return (out, truncated);
        }
    }
}

fn count_map_to_json(map: &BTreeMap<String, usize>) -> JsonValue {
    let mut obj = BTreeMap::new();
    for (k, &v) in map {
        #[allow(clippy::cast_precision_loss)]
        obj.insert(k.clone(), JsonValue::Number(v as f64));
    }
    JsonValue::Object(obj)
}

fn str_list_to_json(items: &[String]) -> JsonValue {
    JsonValue::Array(items.iter().cloned().map(JsonValue::Str).collect())
}

fn str_list_limited_to_json(items: &[String], limit: usize) -> JsonValue {
    JsonValue::Array(
        items
            .iter()
            .take(limit)
            .cloned()
            .map(JsonValue::Str)
            .collect(),
    )
}

fn diff_items_to_json(items: &[DiffItem], limit: usize) -> JsonValue {
    JsonValue::Array(
        items
            .iter()
            .take(limit)
            .map(|it| {
                let mut m = BTreeMap::new();
                m.insert("kind".to_owned(), JsonValue::Str(it.kind.clone()));
                m.insert("fqn".to_owned(), JsonValue::Str(it.fqn.clone()));
                JsonValue::Object(m)
            })
            .collect(),
    )
}

fn diff_findings_to_json(items: &[DiffFinding], limit: usize, include_cex: bool) -> JsonValue {
    JsonValue::Array(
        items
            .iter()
            .take(limit)
            .map(|f| {
                let mut m = BTreeMap::new();
                m.insert("severity".to_owned(), JsonValue::Str(f.severity.clone()));
                m.insert("code".to_owned(), JsonValue::Str(f.code.clone()));
                m.insert("location".to_owned(), JsonValue::Str(f.location.clone()));
                m.insert("message".to_owned(), JsonValue::Str(f.message.clone()));
                let cex = if include_cex {
                    str_list_to_json(&f.cex)
                } else {
                    JsonValue::Array(Vec::new())
                };
                m.insert("cex".to_owned(), cex);
                JsonValue::Object(m)
            })
            .collect(),
    )
}

fn flow_delta_to_json(fd: &FlowVerdictDelta) -> JsonValue {
    let mut m = BTreeMap::new();
    m.insert("flow_fqn".to_owned(), JsonValue::Str(fd.flow_fqn.clone()));
    m.insert(
        "before".to_owned(),
        fd.before
            .as_ref()
            .map_or(JsonValue::Null, |s| JsonValue::Str(s.clone())),
    );
    m.insert(
        "after".to_owned(),
        fd.after
            .as_ref()
            .map_or(JsonValue::Null, |s| JsonValue::Str(s.clone())),
    );
    #[allow(clippy::cast_precision_loss)]
    {
        m.insert(
            "states_before".to_owned(),
            JsonValue::Number(fd.states_before as f64),
        );
        m.insert(
            "states_after".to_owned(),
            JsonValue::Number(fd.states_after as f64),
        );
        m.insert(
            "escalated_before".to_owned(),
            JsonValue::Number(fd.escalated_before as f64),
        );
        m.insert(
            "escalated_after".to_owned(),
            JsonValue::Number(fd.escalated_after as f64),
        );
        m.insert(
            "terminal_before".to_owned(),
            JsonValue::Number(fd.terminal_before as f64),
        );
        m.insert(
            "terminal_after".to_owned(),
            JsonValue::Number(fd.terminal_after as f64),
        );
    }
    JsonValue::Object(m)
}

fn trusted_contract_to_json(tc: &TrustedContract) -> JsonValue {
    let mut m = BTreeMap::new();
    m.insert("port_fqn".to_owned(), JsonValue::Str(tc.port_fqn.clone()));
    m.insert("machine".to_owned(), JsonValue::Str(tc.machine.clone()));
    m.insert("outcome".to_owned(), JsonValue::Str(tc.outcome.clone()));
    m.insert(
        "omitted_states".to_owned(),
        str_list_to_json(&tc.omitted_states),
    );
    JsonValue::Object(m)
}

fn meta_to_json(meta: &super::CatalogMeta) -> JsonValue {
    let mut m = BTreeMap::new();
    m.insert("name".to_owned(), JsonValue::Str(meta.name.clone()));
    m.insert("digest".to_owned(), JsonValue::Str(meta.digest.clone()));
    m.insert(
        "source_digest".to_owned(),
        JsonValue::Str(meta.source_digest.clone()),
    );
    #[allow(clippy::cast_precision_loss)]
    m.insert(
        "file_count".to_owned(),
        JsonValue::Number(meta.file_count as f64),
    );
    JsonValue::Object(m)
}

#[allow(clippy::too_many_lines, clippy::cast_precision_loss)]
fn build_diff_json_value(
    report: &CatalogDiffReport,
    tok_used: usize,
    tok_cap: usize,
    truncated: usize,
    lim: &DiffJsonLimits,
) -> JsonValue {
    let mut hdr = BTreeMap::new();
    hdr.insert("a".to_owned(), meta_to_json(&report.catalog_a));
    hdr.insert("b".to_owned(), meta_to_json(&report.catalog_b));
    hdr.insert(
        "depth".to_owned(),
        JsonValue::Str(depth_str(report.depth).to_owned()),
    );
    hdr.insert(
        "tok".to_owned(),
        JsonValue::Array(vec![
            JsonValue::Number(tok_used as f64),
            JsonValue::Number(tok_cap as f64),
        ]),
    );
    hdr.insert("truncated".to_owned(), JsonValue::Number(truncated as f64));

    let empty_counts = BTreeMap::new();
    let mut structural = BTreeMap::new();
    structural.insert(
        "normative_changes".to_owned(),
        JsonValue::Number(report.structural.normative_changes as f64),
    );
    structural.insert(
        "add_counts".to_owned(),
        count_map_to_json(if lim.include_counts {
            &report.structural.add_counts
        } else {
            &empty_counts
        }),
    );
    structural.insert(
        "del_counts".to_owned(),
        count_map_to_json(if lim.include_counts {
            &report.structural.del_counts
        } else {
            &empty_counts
        }),
    );
    structural.insert(
        "mod_counts".to_owned(),
        count_map_to_json(if lim.include_counts {
            &report.structural.mod_counts
        } else {
            &empty_counts
        }),
    );
    structural.insert(
        "added_items".to_owned(),
        diff_items_to_json(&report.structural.added_items, lim.item_limit),
    );
    structural.insert(
        "removed_items".to_owned(),
        diff_items_to_json(&report.structural.removed_items, lim.item_limit),
    );
    structural.insert(
        "modified_items".to_owned(),
        diff_items_to_json(&report.structural.modified_items, lim.item_limit),
    );
    structural.insert(
        "added_files".to_owned(),
        str_list_limited_to_json(&report.structural.added_files, lim.file_limit),
    );
    structural.insert(
        "removed_files".to_owned(),
        str_list_limited_to_json(&report.structural.removed_files, lim.file_limit),
    );
    structural.insert(
        "modified_files".to_owned(),
        str_list_limited_to_json(&report.structural.modified_files, lim.file_limit),
    );
    let mut udiffs = BTreeMap::new();
    if lim.include_unified {
        for (k, v) in &report.structural.unified_diffs {
            udiffs.insert(k.clone(), JsonValue::Str(v.clone()));
        }
    }
    structural.insert("unified_diffs".to_owned(), JsonValue::Object(udiffs));

    let mut cycles = BTreeMap::new();
    cycles.insert(
        "added".to_owned(),
        str_list_limited_to_json(&report.verdicts.cycles.added, lim.cycle_limit),
    );
    cycles.insert(
        "removed".to_owned(),
        str_list_limited_to_json(&report.verdicts.cycles.removed, lim.cycle_limit),
    );

    let mut verdicts = BTreeMap::new();
    verdicts.insert(
        "verdict_before".to_owned(),
        JsonValue::Str(report.verdicts.verdict_before.clone()),
    );
    verdicts.insert(
        "verdict_after".to_owned(),
        JsonValue::Str(report.verdicts.verdict_after.clone()),
    );
    verdicts.insert(
        "error_count_before".to_owned(),
        JsonValue::Number(report.verdicts.error_count_before as f64),
    );
    verdicts.insert(
        "error_count_after".to_owned(),
        JsonValue::Number(report.verdicts.error_count_after as f64),
    );
    verdicts.insert(
        "warn_count_before".to_owned(),
        JsonValue::Number(report.verdicts.warn_count_before as f64),
    );
    verdicts.insert(
        "warn_count_after".to_owned(),
        JsonValue::Number(report.verdicts.warn_count_after as f64),
    );
    verdicts.insert(
        "added_findings".to_owned(),
        diff_findings_to_json(
            &report.verdicts.added_findings,
            lim.finding_limit,
            lim.include_cex,
        ),
    );
    verdicts.insert(
        "resolved_findings".to_owned(),
        diff_findings_to_json(
            &report.verdicts.resolved_findings,
            lim.finding_limit,
            lim.include_cex,
        ),
    );
    verdicts.insert("cycles".to_owned(), JsonValue::Object(cycles));
    verdicts.insert(
        "flow_deltas".to_owned(),
        JsonValue::Array(
            report
                .verdicts
                .flow_deltas
                .iter()
                .take(lim.flow_limit)
                .map(flow_delta_to_json)
                .collect(),
        ),
    );

    let mut relaxations = BTreeMap::new();
    relaxations.insert(
        "added_declared".to_owned(),
        str_list_limited_to_json(&report.relaxations.added_declared, lim.relax_limit),
    );
    relaxations.insert(
        "removed_declared".to_owned(),
        str_list_limited_to_json(&report.relaxations.removed_declared, lim.relax_limit),
    );
    relaxations.insert(
        "added_wired_sites".to_owned(),
        str_list_limited_to_json(&report.relaxations.added_wired_sites, lim.relax_limit),
    );
    relaxations.insert(
        "removed_wired_sites".to_owned(),
        str_list_limited_to_json(&report.relaxations.removed_wired_sites, lim.relax_limit),
    );

    let mut trust_anchors = BTreeMap::new();
    trust_anchors.insert(
        "added_trusted_contracts".to_owned(),
        JsonValue::Array(
            report
                .trust_anchors
                .added_trusted_contracts
                .iter()
                .take(lim.trust_limit)
                .map(trusted_contract_to_json)
                .collect(),
        ),
    );
    trust_anchors.insert(
        "removed_trusted_contracts".to_owned(),
        JsonValue::Array(
            report
                .trust_anchors
                .removed_trusted_contracts
                .iter()
                .take(lim.trust_limit)
                .map(trusted_contract_to_json)
                .collect(),
        ),
    );
    trust_anchors.insert(
        "added_extern_fns".to_owned(),
        str_list_limited_to_json(&report.trust_anchors.added_extern_fns, lim.trust_limit),
    );
    trust_anchors.insert(
        "removed_extern_fns".to_owned(),
        str_list_limited_to_json(&report.trust_anchors.removed_extern_fns, lim.trust_limit),
    );
    trust_anchors.insert(
        "added_design_only_invariants".to_owned(),
        str_list_limited_to_json(
            &report.trust_anchors.added_design_only_invariants,
            lim.trust_limit,
        ),
    );
    trust_anchors.insert(
        "removed_design_only_invariants".to_owned(),
        str_list_limited_to_json(
            &report.trust_anchors.removed_design_only_invariants,
            lim.trust_limit,
        ),
    );

    let mut root = BTreeMap::new();
    root.insert("hdr".to_owned(), JsonValue::Object(hdr));
    root.insert("structural".to_owned(), JsonValue::Object(structural));
    root.insert("verdicts".to_owned(), JsonValue::Object(verdicts));
    root.insert("relaxations".to_owned(), JsonValue::Object(relaxations));
    root.insert("trust_anchors".to_owned(), JsonValue::Object(trust_anchors));
    root.insert(
        "has_regression".to_owned(),
        JsonValue::Bool(report.has_regression),
    );
    root.insert(
        "regression_reasons".to_owned(),
        str_list_limited_to_json(&report.regression_reasons, lim.reason_limit),
    );
    JsonValue::Object(root)
}
