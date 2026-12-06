//! Deterministic minimal conflict clause extractor (`core[]`, `<= 5` items) for `v0.2`
//! `faro_what_if` blocking findings (pre-split with `core_extract_checks.rs`).

use std::collections::BTreeMap;

use faro_syntax::fmt::render_expr;
use faro_syntax::syntax::ast::{InvariantBody, InvariantDecl, TopEntryKind};

use crate::catalog::CatalogFile;
use crate::check::e0_resolve::{ResolvedCatalog, SymbolKind};
use crate::check::e2_smt::SmtResult;
use crate::query::sensitivity::{is_fqn_visible_to, sanitize_message_for_viewer};

use super::core_extract_checks::{
    backtick_tokens, catalog_port_lookup, extract_cycle_core, extract_lock_io_core,
    extract_nullability_core, extract_requires_core, extract_unhandled_outcome_core,
    extract_unmapped_input_core, fallback_core, lookup_symbol_by_fqn,
};
use super::eval::VerificationOutput;
use super::{MAX_CORE_ITEMS, WhatIfFinding};

/// Populates `finding.core` (`<= MAX_CORE_ITEMS`) for every `"block"` finding in `findings`,
/// filtering referenced symbols against `default_ns` visibility so cross-namespace `internal`
/// details never leak.
pub fn populate_finding_cores(
    findings: &mut [WhatIfFinding],
    ver: &VerificationOutput,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) {
    let by_rel: BTreeMap<&str, (&str, &CatalogFile)> = ver
        .expanded
        .catalog
        .files
        .iter()
        .map(|(ns, cf)| (cf.rel_path.as_str(), (ns.as_str(), cf)))
        .collect();

    for f in findings {
        if f.severity != "block" {
            continue;
        }
        let mut core = extract_core_for_finding(f, ver, resolved, &by_rel, default_ns);
        core.truncate(MAX_CORE_ITEMS);
        f.core = core;
    }
}

fn extract_core_for_finding(
    f: &WhatIfFinding,
    ver: &VerificationOutput,
    resolved: &ResolvedCatalog,
    by_rel: &BTreeMap<&str, (&str, &CatalogFile)>,
    default_ns: Option<&str>,
) -> Vec<String> {
    match f.code {
        "E_PATTERN_OWNED" => {
            if let Some(cs) = &f.callsite {
                return vec![format!("{} synthesized by {cs}", f.location)];
            }
            return vec![format!("{} is pattern-owned", f.location)];
        }
        "E_OP_PARSE" | "E_UNKNOWN_ID" | "E_DANGLING" | "E_DUPLICATE_TARGET" | "E_OP_APPLY" => {
            let mut out = vec![format!("{} at {}", f.code, f.location)];
            if !f.nearest.is_empty() {
                out.push(format!("nearest=[{}]", f.nearest.join(", ")));
            }
            return out;
        }
        _ => {}
    }

    let file_ctx = by_rel.get(f.location.as_str()).copied();

    match f.code {
        "E_UNMAPPED_INPUT" => extract_unmapped_input_core(f, file_ctx, resolved, default_ns),
        "E_NULLABILITY_LEAK" => extract_nullability_core(f, file_ctx, resolved, default_ns),
        "E_CONTRACT_MISMATCH" => {
            extract_contract_mismatch_core(f, ver, file_ctx, resolved, default_ns)
        }
        "E_REQUIRES_VIOLATED" => extract_requires_core(f, ver, file_ctx, resolved, default_ns),
        "E_UNHANDLED_PORT_OUTCOME" => {
            extract_unhandled_outcome_core(f, file_ctx, resolved, default_ns)
        }
        "E_LOCK_HELD_ACROSS_EXTERNAL_IO" => {
            extract_lock_io_core(f, ver, file_ctx, resolved, default_ns)
        }
        "E_EXTERNAL_WITHOUT_ENV" => extract_external_no_env_core(f, file_ctx, resolved, default_ns),
        "E_INVARIANT_VIOLATED" => extract_invariant_core(f, ver, file_ctx, resolved, default_ns),
        "E_OBLIGATION_LEAK" => extract_obligation_leak_core(f, ver, file_ctx, resolved, default_ns),
        "E_PORT_NON_TOTAL" => extract_port_non_total_core(f, file_ctx, resolved, default_ns),
        "E_LOCK_ORDER_CYCLE"
        | "E_SELF_DEADLOCK"
        | "E_COMPONENT_CYCLE"
        | "E_SCHEMA_FK_CYCLE"
        | "E_NAMESPACE_IMPORT_CYCLE"
        | "E_UNBOUNDED_FLOW_CYCLE" => extract_cycle_core(f, file_ctx, resolved, default_ns),
        _ => fallback_core(f, file_ctx, resolved, default_ns),
    }
}

fn extract_contract_mismatch_core(
    f: &WhatIfFinding,
    ver: &VerificationOutput,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let toks = backtick_tokens(&f.message);
    if let Some(port_fqn) = toks.first().copied()
        && port_fqn.contains("::")
    {
        if !is_fqn_visible_to(resolved, port_fqn, default_ns) {
            return vec!["E_CONTRACT_MISMATCH: <inaccessible> contract mismatch".to_owned()];
        }
        let (pns, rest) = port_fqn.rsplit_once("::").unwrap_or(("", port_fqn));
        let same_ns = default_ns.is_none_or(|v| v == pns);
        if same_ns {
            if let Some(e2) = &ver.e2
                && let Some(rf) = e2
                    .realizability_findings
                    .iter()
                    .find(|r| r.port_fqn == port_fqn)
                && !rf.core.is_empty()
            {
                return rf.core.iter().take(MAX_CORE_ITEMS).cloned().collect();
            }
            if let Some(smt) = &ver.smt
                && let Some(smt_core) = smt.queries.iter().find_map(|q| match &q.result {
                    SmtResult::Unsat { core } if q.port_fqn == port_fqn => Some(core),
                    _ => None,
                })
                && !smt_core.is_empty()
            {
                return smt_core.iter().take(MAX_CORE_ITEMS).cloned().collect();
            }
        }
        let mut clauses = Vec::new();
        if let Some(smt) = &ver.smt
            && smt
                .queries
                .iter()
                .any(|q| q.port_fqn == port_fqn && matches!(q.result, SmtResult::Unsat { .. }))
        {
            clauses.push(format!("{port_fqn}: smt_unsat ({})", smt.solver));
        }
        if same_ns
            && let Some((comp, port)) = rest.split_once('.')
            && let Some(pdecl) = catalog_port_lookup(&ver.expanded.catalog, pns, comp, port)
            && let Some(body) = &pdecl.body
        {
            if let Some(req) = &body.requires {
                clauses.push(format!("{port_fqn}.requires: {}", render_expr(req)));
            }
            if let Some(ret) = &body.returns
                && let Some(ok) = &ret.ok
                && let Some(when_e) = &ok.guard
            {
                clauses.push(format!("{port_fqn}.ok.when: {}", render_expr(when_e)));
            }
            if let Some(ens) = &body.ensures {
                clauses.push(format!("{port_fqn}.ensures: {}", render_expr(ens)));
            }
        }
        if !clauses.is_empty() {
            return clauses;
        }
        return vec![format!("{port_fqn}: contract mismatch")];
    }
    let diag_ns = file_ctx.map(|(ns, _)| ns);
    let sanitized = sanitize_message_for_viewer(&f.message, resolved, diag_ns, default_ns);
    vec![format!("{} at {}: {sanitized}", f.code, f.location)]
}

fn extract_port_non_total_core(
    f: &WhatIfFinding,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();
    if let Some((ffqn, _)) = f.message.split_once(": ")
        && ffqn.contains("::")
        && is_fqn_visible_to(resolved, ffqn, default_ns)
    {
        out.push(format!("flow {ffqn}"));
    }
    if let Some(port_fqn) = backtick_tokens(&f.message)
        .into_iter()
        .find(|t| t.contains("::") && is_fqn_visible_to(resolved, t, default_ns))
    {
        out.push(format!(
            "writes port {port_fqn} non-total in reachable state"
        ));
    }
    if let Some(last_step) = f.cex.last()
        && default_ns.is_none()
    {
        out.push(format!("witness: {last_step}"));
    }
    if out.is_empty() {
        fallback_core(f, file_ctx, resolved, default_ns)
    } else {
        out
    }
}

fn extract_external_no_env_core(
    f: &WhatIfFinding,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let toks = backtick_tokens(&f.message);
    if let Some(port_fqn) = toks.first().copied()
        && is_fqn_visible_to(resolved, port_fqn, default_ns)
    {
        return vec![
            format!("{port_fqn}.effects external"),
            format!("{port_fqn}.env_err missing"),
        ];
    }
    fallback_core(f, file_ctx, resolved, default_ns)
}

fn find_invariant<'a>(cf: &'a CatalogFile, name: &str) -> Option<&'a InvariantDecl> {
    cf.file.entries.iter().find_map(|e| match &e.kind {
        TopEntryKind::Invariant(inv) if inv.name == name => Some(inv),
        _ => None,
    })
}

fn extract_invariant_core(
    f: &WhatIfFinding,
    ver: &VerificationOutput,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();
    let flow_fqn = f
        .message
        .split_once(": ")
        .map(|(p, _)| p)
        .filter(|p| p.contains("::") && is_fqn_visible_to(resolved, p, default_ns));
    let inv_fqn = backtick_tokens(&f.message)
        .into_iter()
        .find(|t| t.contains("::") && is_fqn_visible_to(resolved, t, default_ns));

    if let Some(ifqn) = inv_fqn {
        if let Some((ins, iname, _)) = lookup_symbol_by_fqn(resolved, ifqn)
            && let Some(cf) = ver.expanded.catalog.files.get(&ins)
            && let Some(inv) = find_invariant(cf, &iname)
        {
            match &inv.body {
                InvariantBody::Expr(ex) if default_ns.is_none_or(|v| v == ins) => {
                    out.push(format!("{ifqn}: {}", render_expr(ex)));
                }
                _ => {
                    out.push(format!("invariant {ifqn}"));
                }
            }
        } else {
            out.push(format!("invariant {ifqn}"));
        }
    }
    if let Some(ffqn) = flow_fqn {
        out.push(format!("flow {ffqn}"));
    }
    if let Some(last_step) = f.cex.last()
        && default_ns.is_none()
    {
        out.push(format!("witness: {last_step}"));
    }
    if out.is_empty() {
        fallback_core(f, file_ctx, resolved, default_ns)
    } else {
        out
    }
}

fn extract_obligation_leak_core(
    f: &WhatIfFinding,
    ver: &VerificationOutput,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();
    let diag_ns = file_ctx.map(|(ns, _)| ns);
    let flow_fqn = f
        .message
        .split_once(": ")
        .map(|(p, _)| p)
        .filter(|p| p.contains("::") && is_fqn_visible_to(resolved, p, default_ns));

    for tok in backtick_tokens(&f.message) {
        if out.len() >= MAX_CORE_ITEMS {
            break;
        }
        let cand_fqn = if tok.contains("::") {
            tok.to_owned()
        } else if let Some(dns) = diag_ns {
            format!("{dns}::{tok}")
        } else {
            continue;
        };
        if !is_fqn_visible_to(resolved, &cand_fqn, default_ns) {
            continue;
        }
        if let Some((_, _, sym)) = lookup_symbol_by_fqn(resolved, &cand_fqn) {
            match sym.kind {
                SymbolKind::Obligation => {
                    let item = format!("obligation {cand_fqn} active at exit");
                    if !out.contains(&item) {
                        out.push(item);
                    }
                }
                SymbolKind::Invariant => {
                    for inv_item in extract_invariant_core(f, ver, file_ctx, resolved, default_ns) {
                        if out.len() < MAX_CORE_ITEMS && !out.contains(&inv_item) {
                            out.push(inv_item);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(ffqn) = flow_fqn {
        let flow_item = format!("flow {ffqn}");
        if out.len() < MAX_CORE_ITEMS && !out.contains(&flow_item) {
            out.push(flow_item);
        }
    }
    if let Some(last_step) = f.cex.last()
        && default_ns.is_none()
        && out.len() < MAX_CORE_ITEMS
    {
        out.push(format!("witness: {last_step}"));
    }
    if out.is_empty() {
        fallback_core(f, file_ctx, resolved, default_ns)
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::check::e0_resolve::resolve_catalog;
    use crate::check::e2_interval::{E2Report, RealizabilityFinding};
    use crate::check::e2_smt::{SmtQueryOutcome, SmtReport};
    use crate::expand_catalog;
    use crate::query::what_if::core_extract_checks::lookup_lock_reentrant;

    const SRC_A: &str = "\
faro 0.2
namespace App::A
[per: db.t.id, rank: 1, reentrant: true]
pub lock lk_r
pub obligation obl_x
pub datastore db: relational {
  pub schema t { [pk] id: Uuid }
}
pub invariant inv_expr { 1 == 1 }
pub invariant inv_cnt { bounded_counter(c.M.k, 0..1) }
pub component c {
  pub machine M { counter k: Int(0..2) = 0  t1: 'A' -> 'B' on p { k += 1 } }
  pub port p(x: Int(1..10)) {
    requires: x >= 1
    returns { ok: Int(1..10) when x > 0 }
    ensures: ok >= 1
  }
}
pub flow f for c.p {
  steps {
    s1: c.p(x: input.x) return ok(1)
  }
}
";
    const SRC_B: &str = "faro 0.2\nnamespace App::B\npub component b { pub port q() }\n";

    fn mk_finding(code: &'static str, msg: &str) -> WhatIfFinding {
        WhatIfFinding {
            id: "F1".to_owned(),
            severity: "block",
            code,
            location: "app/a.faro".to_owned(),
            message: msg.to_owned(),
            is_new: true,
            core: Vec::new(),
            repairs: Vec::new(),
            cex: vec!["step s1".to_owned()],
            callsite: None,
            nearest: Vec::new(),
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn populate_finding_cores_covers_all_diagnostic_extractors_and_visibility() {
        let cat = Catalog::from_sources("core_t", &[("app/a.faro", SRC_A), ("app/b.faro", SRC_B)]);
        let expanded = expand_catalog(&cat);
        let resolved = resolve_catalog(&expanded.catalog);
        assert!(lookup_lock_reentrant(&expanded.catalog, "App::A", "lk_r"));
        assert!(!lookup_lock_reentrant(
            &expanded.catalog,
            "App::A",
            "missing"
        ));

        let mut ver = VerificationOutput {
            expanded,
            e2: Some(E2Report {
                diagnostics: Vec::new(),
                realizability_findings: vec![RealizabilityFinding {
                    port_fqn: "App::A::c.p".to_owned(),
                    rel_path: "app/a.faro".to_owned(),
                    core: vec!["e2_core_clause".to_owned()],
                }],
            }),
            smt: Some(SmtReport {
                solver: "z3".to_owned(),
                queries: vec![SmtQueryOutcome {
                    port_fqn: "App::A::c.p".to_owned(),
                    rel_path: "app/a.faro".to_owned(),
                    span: faro_syntax::diag::Span::default(),
                    script: String::new(),
                    result: SmtResult::Unsat {
                        core: vec!["smt_core_clause".to_owned()],
                    },
                }],
            }),
            e3: None,
            diagnostics: Vec::new(),
            verdict: "VIOLATED".to_owned(),
            states_explored: 0,
            escalated_exits: 0,
            terminal_exits: 0,
            esc_share: 0.0,
            cex_map: BTreeMap::new(),
            cex_step_ns: BTreeMap::new(),
            flow_verdicts: BTreeMap::new(),
            flow_exercised_sites: BTreeMap::new(),
        };

        let f_pat = mk_finding("E_PATTERN_OWNED", "owned");
        let mut f_pat_cs = mk_finding("E_PATTERN_OWNED", "owned");
        f_pat_cs.callsite = Some("App::A::Hook".to_owned());
        let mut f_op = mk_finding("E_UNKNOWN_ID", "bad id");
        f_op.nearest = vec!["App::A::c.p".to_owned()];

        let mut findings = vec![
            f_pat,
            f_pat_cs,
            f_op,
            mk_finding("E_CONTRACT_MISMATCH", "port `App::A::c.p` unsat"),
            mk_finding("E_CONTRACT_MISMATCH", "non-fqn contract mismatch"),
            mk_finding(
                "E_REQUIRES_VIOLATED",
                "flow `f` step `s1` violates `App::A::c.p` requires",
            ),
            mk_finding("E_EXTERNAL_WITHOUT_ENV", "port `App::A::c.p` external"),
            mk_finding(
                "E_INVARIANT_VIOLATED",
                "App::A::f: violates `App::A::inv_expr`",
            ),
            mk_finding(
                "E_INVARIANT_VIOLATED",
                "App::A::f: violates `App::A::inv_cnt`",
            ),
            mk_finding(
                "E_OBLIGATION_LEAK",
                "App::A::f: leaks `obl_x` and `App::A::inv_expr`",
            ),
            mk_finding("E_OBLIGATION_LEAK", "no tokens fallback"),
        ];
        populate_finding_cores(&mut findings, &ver, &resolved, None);
        assert!(findings.iter().all(|f| !f.core.is_empty()));

        // Exercise SMT core branch (when E2 realizability core empty), then port-body clause branch.
        ver.e2 = None;
        let mut f_smt = vec![mk_finding(
            "E_CONTRACT_MISMATCH",
            "port `App::A::c.p` unsat",
        )];
        populate_finding_cores(&mut f_smt, &ver, &resolved, Some("App::A"));
        assert_eq!(f_smt[0].core, vec!["smt_core_clause"]);

        ver.smt.as_mut().unwrap().queries[0].result = SmtResult::Unsat { core: Vec::new() };
        let mut f_body = vec![mk_finding(
            "E_CONTRACT_MISMATCH",
            "port `App::A::c.p` unsat",
        )];
        populate_finding_cores(&mut f_body, &ver, &resolved, Some("App::A"));
        assert!(f_body[0].core.iter().any(|c| c.contains(".requires:")));
        assert!(f_body[0].core.iter().any(|c| c.contains(".ok.when:")));
        assert!(f_body[0].core.iter().any(|c| c.contains(".ensures:")));

        // Cross-namespace viewer sees sanitized/non-expr invariant & port contract.
        let mut f_cross = vec![
            mk_finding(
                "E_INVARIANT_VIOLATED",
                "App::A::f: violates `App::A::inv_expr`",
            ),
            mk_finding("E_CONTRACT_MISMATCH", "port `App::A::c.p` unsat"),
        ];
        populate_finding_cores(&mut f_cross, &ver, &resolved, Some("App::B"));
        assert!(!f_cross[0].core.is_empty());
        assert!(!f_cross[1].core.is_empty());
    }
}
