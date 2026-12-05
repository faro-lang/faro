//! Honest [`VerdictBanner`] and relaxation-ledger builder for `v0.2` `faro_render`
//! (pre-split from `extract.rs` to stay `<= 800` LOC).

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::{Diagnostic, Severity};
use faro_syntax::syntax::ast::TopEntryKind;

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e2_smt::{SmtReport, SmtResult};
use crate::check::e3::{ProofReport, VerdictStatus};
use crate::expand::ExpandedCatalog;
use crate::query::sensitivity::collect_wired_assumption_sites;

use super::extract_sanitize::sanitize_text;
use super::extract_scope::RenderScope;
use super::model::{RelaxationLedgerEntry, TrustedContractEntry, VerdictBanner};

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn build_verdict_banner(
    raw_catalog: &Catalog,
    expanded: &ExpandedCatalog,
    resolved: &ResolvedCatalog,
    diagnostics: &[(String, Diagnostic)],
    smt: Option<&SmtReport>,
    e3: Option<&ProofReport>,
    base_digest: String,
    digest_after: Option<String>,
    scope: &RenderScope,
    prove: bool,
) -> VerdictBanner {
    let rel_to_ns: BTreeMap<&str, &str> = raw_catalog
        .files
        .iter()
        .chain(expanded.catalog.files.iter())
        .map(|(ns, cf)| (cf.rel_path.as_str(), ns.as_str()))
        .collect();
    let is_scoped = scope.is_scoped();

    let mut error_count = 0usize;
    let mut warn_count = 0usize;
    let mut any_violated = false;
    let mut unknowns: BTreeSet<String> = BTreeSet::new();

    for (rel, d) in diagnostics {
        let diag_ns = rel_to_ns.get(rel.as_str()).copied();
        let in_scope = !is_scoped || diag_ns.is_none_or(|ns| scope.includes_ns(ns));
        if d.severity == Severity::Error {
            any_violated = true;
            if in_scope {
                error_count += 1;
            }
        } else if in_scope {
            warn_count += 1;
        }
        if d.code == "W_UNKNOWN_VERDICT" {
            if in_scope {
                let viewer = diag_ns.map_or(scope.viewer_ns.as_deref(), |ns| {
                    scope.effective_viewer_for(ns, None)
                });
                unknowns.insert(sanitize_text(&d.message, resolved, diag_ns, viewer));
            } else {
                unknowns.insert("UNKNOWN(static_unknown): outside visible scope".to_owned());
            }
        }
    }

    let mut escalated_exits = 0usize;
    let mut terminal_exits = 0usize;
    let mut trusted_set: BTreeSet<TrustedContractEntry> = BTreeSet::new();
    let mut vacuity_checked = false;
    let mut vacuity_passed = 0usize;
    let mut vacuity_total = 0usize;
    let mut first_unknown_reason: Option<String> = None;

    if let Some(proof) = e3 {
        vacuity_checked = !proof.vacuity.is_empty();
        for vac in &proof.vacuity {
            let v_ns = vac.invariant_fqn.rsplit_once("::").map_or("", |(n, _)| n);
            if !is_scoped || scope.includes_node(&vac.invariant_fqn, v_ns) {
                vacuity_total += 1;
                if vac.killed_by.is_some() {
                    vacuity_passed += 1;
                }
            }
        }
        for v in proof.flow_verdicts.values() {
            let flow_ns = v.flow_fqn.rsplit_once("::").map_or("", |(n, _)| n);
            let flow_in_scope = !is_scoped || scope.includes_node(&v.flow_fqn, flow_ns);
            match &v.status {
                VerdictStatus::Proved => {}
                VerdictStatus::Violated => {
                    any_violated = true;
                }
                VerdictStatus::Unknown(reason) => {
                    if first_unknown_reason.is_none() {
                        first_unknown_reason = Some(reason.clone());
                    }
                    if flow_in_scope {
                        unknowns.insert(format!("UNKNOWN({reason}): {}", v.flow_fqn));
                    } else {
                        unknowns.insert(format!("UNKNOWN({reason}): flow outside visible scope"));
                    }
                }
            }
            if !flow_in_scope {
                continue;
            }
            escalated_exits += v.escalated_exits;
            terminal_exits += v.terminal_exits;
            let eff_viewer = scope.effective_viewer_for(flow_ns, Some(&v.flow_fqn));
            for tc in &v.trusted_contracts {
                let port_visible = crate::query::sensitivity::is_fqn_visible_to(
                    resolved,
                    &tc.port_fqn,
                    eff_viewer,
                );
                let machine_visible =
                    crate::query::sensitivity::is_fqn_visible_to(resolved, &tc.machine, eff_viewer);
                if port_visible && machine_visible {
                    trusted_set.insert(TrustedContractEntry {
                        port_fqn: tc.port_fqn.clone(),
                        machine: tc.machine.clone(),
                        outcome: tc.outcome.clone(),
                        omitted_states: tc.omitted_states.clone(),
                    });
                }
            }
        }
    }

    let mut smt_skipped_queries = 0usize;
    let smt_solver = smt.map(|s| s.solver.clone());
    if let Some(smt_rep) = smt {
        for q in &smt_rep.queries {
            let p_ns = q.port_fqn.rsplit_once("::").map_or("", |(n, _)| n);
            let port_in_scope = !is_scoped || scope.includes_node(&q.port_fqn, p_ns);
            if let SmtResult::Unknown(reason) = &q.result {
                if reason == "no_solver" {
                    if port_in_scope {
                        smt_skipped_queries += 1;
                    }
                } else if port_in_scope {
                    unknowns.insert(format!("UNKNOWN({reason}): {}", q.port_fqn));
                } else {
                    unknowns.insert(format!("UNKNOWN({reason}): port outside visible scope"));
                }
            }
        }
    }

    let verdict_label = if !prove {
        if any_violated {
            "VIOLATED".to_owned()
        } else {
            "STATIC_CHECK_ONLY".to_owned()
        }
    } else if any_violated {
        "VIOLATED".to_owned()
    } else if let Some(first_u) = first_unknown_reason {
        format!("UNKNOWN({first_u})")
    } else if !unknowns.is_empty() {
        "UNKNOWN(incomplete)".to_owned()
    } else {
        "BOUNDED_OK(k=2,p=1)".to_owned()
    };

    let wired_sites =
        collect_wired_assumption_sites(raw_catalog, expanded, resolved, scope.viewer_ns.as_deref());
    let mut relaxations = Vec::new();
    for (ns, cf) in &raw_catalog.files {
        if is_scoped && !scope.includes_ns(ns) {
            continue;
        }
        for entry in &cf.file.entries {
            if let TopEntryKind::Relaxations(rel) = &entry.kind {
                for r in &rel.entries {
                    let fqn = format!("{ns}::{}", r.name);
                    if is_scoped && !scope.includes_node(&fqn, ns) {
                        continue;
                    }
                    let eff_viewer = scope.effective_viewer_for(ns, Some(&fqn));
                    if !scope.is_item_visible_to(resolved, ns, &r.name, eff_viewer) {
                        continue;
                    }
                    let sites: Vec<String> = wired_sites
                        .get(&fqn)
                        .map(|list| {
                            list.iter()
                                .filter(|s| {
                                    if !is_scoped {
                                        return true;
                                    }
                                    let s_ns =
                                        s.site_id.rsplit_once("::").map_or(ns.as_str(), |(n, _)| n);
                                    scope.includes_ns(s_ns)
                                })
                                .map(|s| sanitize_text(&s.site_id, resolved, Some(ns), eff_viewer))
                                .collect()
                        })
                        .unwrap_or_default();
                    relaxations.push(RelaxationLedgerEntry {
                        fqn,
                        text: r.text.clone(),
                        wired_sites: sites,
                    });
                }
            }
        }
    }
    relaxations.sort_by(|a, b| a.fqn.cmp(&b.fqn));

    VerdictBanner {
        catalog_name: raw_catalog.manifest.name.clone(),
        base_digest,
        digest_after,
        verdict_label,
        error_count,
        warn_count,
        escalated_exits,
        terminal_exits,
        scope_label: scope.scope_label.clone(),
        smt_solver,
        smt_skipped_queries,
        vacuity_checked,
        vacuity_passed,
        vacuity_total,
        relaxations,
        trusted_contracts: trusted_set.into_iter().collect(),
        unknowns: unknowns.into_iter().collect(),
    }
}
