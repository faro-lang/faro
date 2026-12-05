//! In-scope diagnostic extraction and line/col resolution for `v0.2` `faro_render`
//! (pre-split from `extract_scope.rs` to stay `<= 800` LOC).

use std::collections::BTreeMap;

use faro_syntax::diag::{Diagnostic, Severity};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;

use super::extract_sanitize::sanitize_text;
use super::extract_scope::RenderScope;
use super::model::DiagnosticView;

pub(super) fn collect_scoped_diagnostics(
    raw_catalog: &Catalog,
    expanded_catalog: &Catalog,
    resolved: &ResolvedCatalog,
    diagnostics: &[(String, Diagnostic)],
    scope: &RenderScope,
) -> Vec<DiagnosticView> {
    let rel_to_ns: BTreeMap<&str, &str> = raw_catalog
        .files
        .iter()
        .chain(expanded_catalog.files.iter())
        .map(|(ns, cf)| (cf.rel_path.as_str(), ns.as_str()))
        .collect();

    let mut out = Vec::new();
    for (rel, d) in diagnostics {
        let diag_ns = rel_to_ns.get(rel.as_str()).copied();
        if !scope.namespaces.is_empty() && diag_ns.is_some_and(|ns| !scope.includes_ns(ns)) {
            continue;
        }
        let eff_viewer = diag_ns.map_or(scope.viewer_ns.as_deref(), |ns| {
            scope.effective_viewer_for(ns, None)
        });
        let (line, col) =
            raw_catalog
                .diagnostic_source_maps
                .get(rel.as_str())
                .map_or((1, 1), |sm| {
                    let lc = sm.line_col(d.span.start);
                    (lc.line, lc.col)
                });
        let sev = match d.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        let message = sanitize_text(&d.message, resolved, diag_ns, eff_viewer);
        out.push(DiagnosticView {
            rel_path: rel.clone(),
            severity: sev.to_owned(),
            code: d.code.to_owned(),
            line,
            col,
            message,
        });
    }
    out.sort_by(|a, b| {
        a.rel_path
            .cmp(&b.rel_path)
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.col.cmp(&b.col))
            .then_with(|| a.code.cmp(&b.code))
    });
    out
}
