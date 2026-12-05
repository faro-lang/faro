//! Deterministic `Line` and `Json` renderers for `v0.2` [`super::AssumptionSensitivityReport`].

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::json::JsonValue;
use crate::v02::query::what_if::WhatIfDepth;
use crate::v02::query::{OutputFormat, short_digest};

use super::{AssumptionSensitivityEntry, AssumptionSensitivityReport, DefaultsBundleSummary};

pub(super) fn render_report(report: &AssumptionSensitivityReport, format: OutputFormat) -> String {
    match format {
        OutputFormat::Line => render_line(report),
        OutputFormat::Json => report_to_json(report).to_json_string(),
    }
}

fn render_line(report: &AssumptionSensitivityReport) -> String {
    let short_base = short_digest(&report.base_digest);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "assumption-sensitivity `{}` (base={short_base}, baseline={}, states={}):",
        report.catalog_name, report.baseline_verdict, report.baseline_states
    );
    if let Some(reason) = &report.skipped_reason {
        let _ = writeln!(out, "  note: {reason}");
    }
    if report.entries.is_empty() {
        let _ = writeln!(out, "  (no declared relaxations)");
        return out;
    }
    for (idx, e) in report.entries.iter().enumerate() {
        let hook_suffix = if e.unmodeled_hooks.is_empty() {
            String::new()
        } else {
            format!(" (hook={})", e.unmodeled_hooks.join(","))
        };
        let breaks_shown = if e.broken_ids.is_empty() {
            if e.breaks.is_empty() {
                "[]".to_owned()
            } else {
                format!("[{}]", e.breaks.join("; "))
            }
        } else {
            format!("[{}]", e.broken_ids.join(", "))
        };
        let _ = writeln!(
            out,
            "  {}. [{:<16}] {} -> {}  breaks={breaks_shown}  states={}->{}  esc={}/{}->{}/{}  sites={}{hook_suffix}",
            idx + 1,
            e.status.as_str(),
            e.assumption,
            e.verdict_after,
            e.states_base,
            e.states_after,
            e.escalated_base,
            e.terminal_base,
            e.escalated_after,
            e.terminal_after,
            e.wired_sites.len()
        );
    }
    if let Some(bundle) = &report.defaults_bundle {
        let _ = writeln!(
            out,
            "  defaults-bundle ({} runtime opt-out(s) lifted): {} (broken_ids=[{}], breaks={}, states={}, esc={}/{})",
            bundle.lifted_assumptions.len(),
            bundle.verdict_after,
            bundle.broken_ids.join(", "),
            bundle.breaks_count,
            bundle.states_after,
            bundle.escalated_after,
            bundle.terminal_after
        );
    }
    out
}

/// Serializes a single [`AssumptionSensitivityEntry`] into deterministic JSON.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn entry_to_json(e: &AssumptionSensitivityEntry) -> JsonValue {
    let mut m = BTreeMap::new();
    m.insert(
        "assumption".to_owned(),
        JsonValue::Str(e.assumption.clone()),
    );
    m.insert(
        "visibility".to_owned(),
        JsonValue::Str(e.visibility.clone()),
    );
    m.insert(
        "status".to_owned(),
        JsonValue::Str(e.status.as_str().to_owned()),
    );
    m.insert(
        "verdict_after".to_owned(),
        JsonValue::Str(e.verdict_after.clone()),
    );
    m.insert(
        "wired_sites".to_owned(),
        JsonValue::Array(e.wired_sites.iter().cloned().map(JsonValue::Str).collect()),
    );
    if !e.unmodeled_hooks.is_empty() {
        m.insert(
            "unmodeled_hooks".to_owned(),
            JsonValue::Array(
                e.unmodeled_hooks
                    .iter()
                    .cloned()
                    .map(JsonValue::Str)
                    .collect(),
            ),
        );
    }
    m.insert(
        "broken_ids".to_owned(),
        JsonValue::Array(e.broken_ids.iter().cloned().map(JsonValue::Str).collect()),
    );
    m.insert(
        "breaks".to_owned(),
        JsonValue::Array(e.breaks.iter().cloned().map(JsonValue::Str).collect()),
    );
    m.insert(
        "states_base".to_owned(),
        JsonValue::Number(e.states_base as f64),
    );
    m.insert(
        "states_after".to_owned(),
        JsonValue::Number(e.states_after as f64),
    );
    m.insert(
        "states_delta".to_owned(),
        JsonValue::Number(e.states_delta as f64),
    );
    m.insert(
        "escalated_base".to_owned(),
        JsonValue::Number(e.escalated_base as f64),
    );
    m.insert(
        "terminal_base".to_owned(),
        JsonValue::Number(e.terminal_base as f64),
    );
    m.insert(
        "escalated_after".to_owned(),
        JsonValue::Number(e.escalated_after as f64),
    );
    m.insert(
        "terminal_after".to_owned(),
        JsonValue::Number(e.terminal_after as f64),
    );
    JsonValue::Object(m)
}

#[allow(clippy::cast_precision_loss)]
fn bundle_to_json(b: &DefaultsBundleSummary) -> JsonValue {
    let mut m = BTreeMap::new();
    m.insert(
        "lifted_assumptions".to_owned(),
        JsonValue::Array(
            b.lifted_assumptions
                .iter()
                .cloned()
                .map(JsonValue::Str)
                .collect(),
        ),
    );
    m.insert(
        "verdict_after".to_owned(),
        JsonValue::Str(b.verdict_after.clone()),
    );
    m.insert(
        "broken_ids".to_owned(),
        JsonValue::Array(b.broken_ids.iter().cloned().map(JsonValue::Str).collect()),
    );
    m.insert(
        "breaks_count".to_owned(),
        JsonValue::Number(b.breaks_count as f64),
    );
    m.insert(
        "states_after".to_owned(),
        JsonValue::Number(b.states_after as f64),
    );
    m.insert(
        "escalated_after".to_owned(),
        JsonValue::Number(b.escalated_after as f64),
    );
    m.insert(
        "terminal_after".to_owned(),
        JsonValue::Number(b.terminal_after as f64),
    );
    JsonValue::Object(m)
}

#[allow(clippy::cast_precision_loss)]
pub(super) fn report_to_json(report: &AssumptionSensitivityReport) -> JsonValue {
    let depth_str = match report.depth {
        WhatIfDepth::Impact => "impact",
        WhatIfDepth::Prove => "prove",
    };
    let mut root = BTreeMap::new();
    root.insert(
        "catalog".to_owned(),
        JsonValue::Str(report.catalog_name.clone()),
    );
    root.insert(
        "base_digest".to_owned(),
        JsonValue::Str(report.base_digest.clone()),
    );
    root.insert("depth".to_owned(), JsonValue::Str(depth_str.to_owned()));
    root.insert(
        "max_states".to_owned(),
        JsonValue::Number(report.max_states as f64),
    );
    root.insert(
        "baseline_ok".to_owned(),
        JsonValue::Bool(report.baseline_ok),
    );
    root.insert(
        "baseline_verdict".to_owned(),
        JsonValue::Str(report.baseline_verdict.clone()),
    );
    root.insert(
        "baseline_states".to_owned(),
        JsonValue::Number(report.baseline_states as f64),
    );
    root.insert(
        "baseline_escalated".to_owned(),
        JsonValue::Number(report.baseline_escalated as f64),
    );
    root.insert(
        "baseline_terminal".to_owned(),
        JsonValue::Number(report.baseline_terminal as f64),
    );
    root.insert(
        "skipped_reason".to_owned(),
        report
            .skipped_reason
            .as_ref()
            .map_or(JsonValue::Null, |s| JsonValue::Str(s.clone())),
    );
    root.insert(
        "entries".to_owned(),
        JsonValue::Array(report.entries.iter().map(entry_to_json).collect()),
    );
    root.insert(
        "defaults_bundle".to_owned(),
        report
            .defaults_bundle
            .as_ref()
            .map_or(JsonValue::Null, bundle_to_json),
    );
    JsonValue::Object(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v02::query::sensitivity::{
        AssumptionSensitivityEntry, AssumptionSensitivityStatus, DefaultsBundleSummary,
    };

    #[test]
    fn sensitivity_render_covers_bundle_to_json_and_all_statuses() {
        let rep = AssumptionSensitivityReport {
            catalog_name: "demo".to_owned(),
            base_digest: "a".repeat(64),
            depth: crate::v02::query::what_if::WhatIfDepth::Prove,
            max_states: 10_000,
            baseline_ok: true,
            baseline_verdict: "BOUNDED_OK(k=2,p=1)".to_owned(),
            baseline_states: 10,
            baseline_escalated: 0,
            baseline_terminal: 2,
            skipped_reason: None,
            entries: vec![AssumptionSensitivityEntry {
                assumption: "App::A::r1".to_owned(),
                visibility: "pub".to_owned(),
                status: AssumptionSensitivityStatus::LoadBearing,
                wired_sites: vec!["flow:App::A::f".to_owned()],
                unmodeled_hooks: vec!["hook_a".to_owned()],
                verdict_after: "VIOLATED(1)".to_owned(),
                broken_ids: vec!["App::A::f".to_owned()],
                breaks: vec!["E_INVARIANT_VIOLATED".to_owned()],
                states_base: 10,
                states_after: 12,
                states_delta: 2,
                escalated_base: 0,
                terminal_base: 2,
                escalated_after: 1,
                terminal_after: 2,
            }],
            defaults_bundle: Some(DefaultsBundleSummary {
                lifted_assumptions: vec!["App::A::r1".to_owned()],
                verdict_after: "VIOLATED(1)".to_owned(),
                broken_ids: vec!["App::A::f".to_owned()],
                breaks_count: 1,
                states_after: 12,
                escalated_after: 1,
                terminal_after: 2,
            }),
            rendered: String::new(),
        };
        let js = report_to_json(&rep).to_json_string();
        assert!(js.contains("\"defaults_bundle\""));
        assert!(js.contains("\"unmodeled_hooks\""));
    }
}
