//! Honest [`VerdictBanner`] and relaxation-ledger builder for `v0.2` `faro_render`
//! (pre-split from `extract.rs` to stay `<= 800` LOC).

use std::collections::BTreeSet;

use faro_syntax::diag::{Diagnostic, Severity};
use faro_syntax::v02::ast::TopEntryKind;

use crate::v02::catalog::Catalog;
use crate::v02::check::e0_resolve::ResolvedCatalog;
use crate::v02::check::e2_smt::{SmtReport, SmtResult};
use crate::v02::check::e3::{ProofReport, VerdictStatus};
use crate::v02::expand::ExpandedCatalog;
use crate::v02::query::sensitivity::collect_wired_assumption_sites;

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
    scope_label: String,
    viewer_ns: Option<&str>,
    prove: bool,
) -> VerdictBanner {
    let error_count = diagnostics
        .iter()
        .filter(|(_, d)| d.severity == Severity::Error)
        .count();
    let warn_count = diagnostics
        .iter()
        .filter(|(_, d)| d.severity == Severity::Warning)
        .count();

    let mut escalated_exits = 0usize;
    let mut terminal_exits = 0usize;
    let mut unknowns: BTreeSet<String> = BTreeSet::new();
    let mut trusted_set: BTreeSet<TrustedContractEntry> = BTreeSet::new();
    let mut vacuity_checked = false;
    let mut vacuity_passed = 0usize;
    let mut vacuity_total = 0usize;
    let mut any_violated = error_count > 0;

    if let Some(proof) = e3 {
        vacuity_checked = !proof.vacuity.is_empty();
        for vac in &proof.vacuity {
            vacuity_total += 1;
            if vac.killed_by.is_some() {
                vacuity_passed += 1;
            }
        }
        for v in proof.flow_verdicts.values() {
            escalated_exits += v.escalated_exits;
            terminal_exits += v.terminal_exits;
            match &v.status {
                VerdictStatus::Proved => {}
                VerdictStatus::Violated => any_violated = true,
                VerdictStatus::Unknown(reason) => {
                    unknowns.insert(format!("UNKNOWN({reason}): {}", v.flow_fqn));
                }
            }
            for tc in &v.trusted_contracts {
                trusted_set.insert(TrustedContractEntry {
                    port_fqn: tc.port_fqn.clone(),
                    machine: tc.machine.clone(),
                    outcome: tc.outcome.clone(),
                    omitted_states: tc.omitted_states.clone(),
                });
            }
        }
    }

    let mut smt_skipped_queries = 0usize;
    let smt_solver = smt.map(|s| s.solver.clone());
    if let Some(smt_rep) = smt {
        for q in &smt_rep.queries {
            if let SmtResult::Unknown(reason) = &q.result {
                if reason == "no_solver" {
                    smt_skipped_queries += 1;
                } else {
                    unknowns.insert(format!("UNKNOWN({reason}): {}", q.port_fqn));
                }
            }
        }
    }

    for (_, d) in diagnostics {
        if d.code == "W_UNKNOWN_VERDICT" {
            unknowns.insert(d.message.clone());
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
    } else if let Some(first_u) = e3.and_then(|p| {
        p.flow_verdicts.values().find_map(|v| match &v.status {
            VerdictStatus::Unknown(r) => Some(r.clone()),
            _ => None,
        })
    }) {
        format!("UNKNOWN({first_u})")
    } else if !unknowns.is_empty() {
        "UNKNOWN(incomplete)".to_owned()
    } else {
        "BOUNDED_OK(k=2,p=1)".to_owned()
    };

    let wired_sites = collect_wired_assumption_sites(raw_catalog, expanded, resolved, viewer_ns);
    let mut relaxations = Vec::new();
    for (ns, cf) in &raw_catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Relaxations(rel) = &entry.kind {
                for r in &rel.entries {
                    let fqn = format!("{ns}::{}", r.name);
                    let sites: Vec<String> = wired_sites
                        .get(&fqn)
                        .map(|list| list.iter().map(|s| s.site_id.clone()).collect())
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
        scope_label,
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
