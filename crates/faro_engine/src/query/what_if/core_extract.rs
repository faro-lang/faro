//! Deterministic minimal conflict clause extractor (`core[]`, `<= 5` items) for `faro_what_if`
//! blocking findings (`docs/phase1/05-agent-mcp-contract.md` §4.2).

use std::collections::BTreeMap;

use crate::catalog::{Catalog, CatalogFile};
use crate::check::e0_resolve::{ResolvedCatalog, SymbolKind, collect_flow_steps};
use crate::fmt::{render_expr, render_inv_scope_summary, render_path};
use crate::query::is_visible_to;
use crate::query::sensitivity::{is_fqn_visible_to, sanitize_message_for_viewer};
use crate::syntax::ast::{
    AttrItem, AttrKey, AttrVal, CompMemberKind, Effect, Expr, FlowDecl, InvariantBody, Literal,
    PortBodyItem, PortClause, PortDecl, TopEntryKind, Visibility,
};

use super::core_vis::{
    find_port_in_catalog, flow_expr_refs_visible_to, inv_scope_refs_visible_to, is_compensate_step,
    path_alias_visible_to, port_clause_expr_refs_visible_to, port_expr_refs_visible_to,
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

#[allow(clippy::too_many_lines)]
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
        "E_NULLABILITY_LEAK" => extract_nullability_core(f, ver, file_ctx, resolved, default_ns),
        "E_CONTRACT_MISMATCH" => {
            extract_contract_mismatch_core(f, ver, file_ctx, resolved, default_ns)
        }
        "E_UNHANDLED_PORT_OUTCOME" => {
            extract_unhandled_outcome_core(f, file_ctx, resolved, default_ns)
        }
        "E_LOCK_HELD_ACROSS_EXTERNAL_IO" => {
            extract_lock_io_core(f, ver, file_ctx, resolved, default_ns)
        }
        "E_EXTERNAL_WITHOUT_ENV" => extract_external_no_env_core(f, file_ctx, resolved, default_ns),
        "E_INVARIANT_VIOLATED" => extract_invariant_core(f, ver, file_ctx, resolved, default_ns),
        "E_OBLIGATION_LEAK" => extract_obligation_leak_core(f, ver, file_ctx, resolved, default_ns),
        "E_LOCK_ORDER_CYCLE"
        | "E_SELF_DEADLOCK"
        | "E_COMPONENT_CYCLE"
        | "E_SCHEMA_FK_CYCLE"
        | "E_NAMESPACE_IMPORT_CYCLE"
        | "E_UNBOUNDED_FLOW_CYCLE" => extract_cycle_core(f, file_ctx, resolved, default_ns),
        _ => fallback_core(f, file_ctx, resolved, default_ns),
    }
}

fn find_flow<'a>(cf: &'a CatalogFile, name: &str) -> Option<(&'a FlowDecl, Visibility)> {
    cf.file.entries.iter().find_map(|e| match &e.kind {
        TopEntryKind::Flow(fl) if fl.name == name => {
            Some((fl, e.vis.clone().unwrap_or(Visibility::Internal)))
        }
        _ => None,
    })
}

fn backtick_tokens(msg: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = msg;
    while let Some(s) = rest.find('`') {
        let after = &rest[s + 1..];
        let Some(e) = after.find('`') else {
            break;
        };
        out.push(&after[..e]);
        rest = &after[e + 1..];
    }
    out
}

fn extract_unmapped_input_core(
    f: &WhatIfFinding,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let toks = backtick_tokens(&f.message);
    if let Some((ns, cf)) = file_ctx
        && toks.len() >= 3
        && let Some((flow, flow_vis)) = find_flow(cf, toks[0])
        && default_ns.is_none_or(|v| is_visible_to(&flow_vis, ns, v))
    {
        let step_name = toks[1];
        let step_label =
            if default_ns.is_some_and(|v| v != ns) && is_compensate_step(flow, step_name) {
                "<inaccessible>"
            } else {
                step_name
            };
        let param_name = toks[2];
        let mut out = Vec::new();
        if let Some(step) = collect_flow_steps(flow)
            .into_iter()
            .find(|s| s.name == step_name)
            && let Some(callee) = resolved.resolve_port(ns, &step.tail.callee)
        {
            let callee_fqn = format!("{}::{}.{}", callee.ns, callee.comp, callee.name);
            if default_ns.is_none_or(|v| is_visible_to(&callee.vis, &callee.ns, v)) {
                out.push(format!("{callee_fqn}.in.{param_name} required"));
                out.push(format!(
                    "{ns}::{}.{step_label} invokes {}.{}",
                    flow.name, callee.comp, callee.name
                ));
                return out;
            }
        }
        out.push(format!(
            "{ns}::{}.{step_label} missing required input on <inaccessible>",
            flow.name
        ));
        return out;
    }
    fallback_core(f, file_ctx, resolved, default_ns)
}

fn extract_nullability_core(
    f: &WhatIfFinding,
    ver: &VerificationOutput,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let toks = backtick_tokens(&f.message);
    if let Some((ns, cf)) = file_ctx
        && toks.len() >= 2
        && let Some((flow, flow_vis)) = find_flow(cf, toks[0])
        && default_ns.is_none_or(|v| is_visible_to(&flow_vis, ns, v))
    {
        let step_name = toks[1];
        let step_label =
            if default_ns.is_some_and(|v| v != ns) && is_compensate_step(flow, step_name) {
                "<inaccessible>"
            } else {
                step_name
            };
        let mut out = Vec::new();
        if let Some(param_name) = toks.get(2).copied()
            && let Some(step) = collect_flow_steps(flow)
                .into_iter()
                .find(|s| s.name == step_name)
        {
            if let Some(arg) = step
                .tail
                .args
                .iter()
                .find(|a| a.name.as_deref() == Some(param_name))
                && flow_expr_refs_visible_to(
                    &arg.value,
                    ns,
                    flow,
                    &ver.expanded.catalog,
                    resolved,
                    default_ns,
                )
            {
                out.push(format!(
                    "{ns}::{}.{step_label}: `{}` is Option",
                    flow.name,
                    render_expr(&arg.value)
                ));
            }
            if let Some(callee) = resolved.resolve_port(ns, &step.tail.callee)
                && default_ns.is_none_or(|v| is_visible_to(&callee.vis, &callee.ns, v))
            {
                out.push(format!(
                    "{}::{}.{}.in.{param_name} requires non-null",
                    callee.ns, callee.comp, callee.name
                ));
            }
        }
        if out.is_empty() {
            out.push(format!(
                "{ns}::{}.{step_label} leaks un-narrowed Option",
                flow.name
            ));
        }
        return out;
    }
    fallback_core(f, file_ctx, resolved, default_ns)
}

#[allow(clippy::too_many_lines)]
fn extract_contract_mismatch_core(
    f: &WhatIfFinding,
    ver: &VerificationOutput,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let toks = backtick_tokens(&f.message);
    if f.message.starts_with("on invoke contract mismatch on `") && toks.len() >= 2 {
        let port_fqn = toks[0];
        let inv_fqn = toks[1];
        if !is_fqn_visible_to(resolved, port_fqn, default_ns)
            || !is_fqn_visible_to(resolved, inv_fqn, default_ns)
        {
            return vec!["E_CONTRACT_MISMATCH: <inaccessible> contract mismatch".to_owned()];
        }
        let (pns, rest) = port_fqn.rsplit_once("::").unwrap_or(("", port_fqn));
        let (inv_ns, inv_name) = inv_fqn.rsplit_once("::").unwrap_or(("", inv_fqn));
        let same_ns_or_all = default_ns.is_none_or(|v| v == pns && v == inv_ns);
        let finding_core = ver.e2.as_ref().and_then(|e2| {
            e2.on_invoke_findings
                .iter()
                .find(|r| r.port_fqn == port_fqn && r.invariant_fqn == inv_fqn)
                .filter(|r| !r.core.is_empty())
                .map(|r| {
                    r.core
                        .iter()
                        .take(MAX_CORE_ITEMS)
                        .cloned()
                        .collect::<Vec<_>>()
                })
        });
        if same_ns_or_all && let Some(core) = finding_core {
            return core;
        }
        // Cross-namespace viewer: emit witness core only if both invariant expr (in `inv_ns`)
        // and all port `requires` clauses (in `pns`) reference only visible items/params.
        if let Some(core) = finding_core
            && let Some((comp_name, port_name)) = rest.split_once('.')
            && let Some(port_decl) = ver.expanded.catalog.files.get(pns).and_then(|cf| {
                cf.file.entries.iter().find_map(|e| match &e.kind {
                    TopEntryKind::Component(c) if c.name == comp_name => {
                        c.members.iter().find_map(|m| match &m.kind {
                            CompMemberKind::Port(p) if p.name == port_name => Some(p),
                            _ => None,
                        })
                    }
                    _ => None,
                })
            })
            && let Some(inv_expr) = ver.expanded.catalog.files.get(inv_ns).and_then(|cf| {
                cf.file.entries.iter().find_map(|e| match &e.kind {
                    TopEntryKind::Invariant(inv) if inv.name == inv_name => match &inv.body {
                        crate::syntax::ast::InvariantBody::Expr(ex) => Some(ex),
                        crate::syntax::ast::InvariantBody::Pattern(_) => None,
                    },
                    _ => None,
                })
            })
        {
            let inv_vis = port_expr_refs_visible_to(
                inv_expr,
                inv_ns,
                &ver.expanded.catalog,
                Some((pns, port_decl)),
                resolved,
                default_ns,
            );
            let reqs_vis =
                port_decl
                    .tail
                    .body
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .all(|it| match it {
                        PortBodyItem::Requires(re) => port_clause_expr_refs_visible_to(
                            re,
                            pns,
                            &ver.expanded.catalog,
                            Some((pns, port_decl)),
                            resolved,
                            default_ns,
                        ),
                        _ => true,
                    });
            if inv_vis && reqs_vis {
                return core;
            }
        }
        return vec![format!(
            "{port_fqn}: on invoke invariant `{inv_fqn}` mismatch"
        )];
    }
    if let Some(port_fqn) = toks.first().copied()
        && port_fqn.contains("::")
        && is_fqn_visible_to(resolved, port_fqn, default_ns)
    {
        let (pns, rest) = port_fqn.rsplit_once("::").unwrap_or(("", port_fqn));
        let same_ns_or_all = default_ns.is_none_or(|v| v == pns);
        if same_ns_or_all {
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
                    crate::check::e2_smt::SmtResult::Unsat { core } if q.port_fqn == port_fqn => {
                        Some(core)
                    }
                    _ => None,
                })
                && !smt_core.is_empty()
            {
                return smt_core.iter().take(MAX_CORE_ITEMS).cloned().collect();
            }
        }
        let smt_unsat_tag = ver.smt.as_ref().and_then(|smt| {
            smt.queries.iter().find_map(|q| {
                (q.port_fqn == port_fqn
                    && matches!(q.result, crate::check::e2_smt::SmtResult::Unsat { .. }))
                .then(|| format!("{port_fqn}: smt_unsat ({})", smt.solver))
            })
        });
        if let Some((comp_name, port_name)) = rest.split_once('.')
            && let Some(cf) = ver.expanded.catalog.files.get(pns)
        {
            for entry in &cf.file.entries {
                if let TopEntryKind::Component(c) = &entry.kind
                    && c.name == comp_name
                {
                    for m in &c.members {
                        if let CompMemberKind::Port(p) = &m.kind
                            && p.name == port_name
                            && let Some(body) = &p.tail.body
                        {
                            let mut clauses = Vec::new();
                            if let Some(tag) = &smt_unsat_tag {
                                clauses.push(tag.clone());
                            }
                            for item in body {
                                match item {
                                    PortBodyItem::Requires(e)
                                        if port_clause_expr_refs_visible_to(
                                            e,
                                            pns,
                                            &ver.expanded.catalog,
                                            Some((pns, p)),
                                            resolved,
                                            default_ns,
                                        ) =>
                                    {
                                        clauses.push(format!(
                                            "{port_fqn}.requires: {}",
                                            render_expr(e)
                                        ));
                                    }
                                    PortBodyItem::OkWhen(e)
                                        if port_clause_expr_refs_visible_to(
                                            e,
                                            pns,
                                            &ver.expanded.catalog,
                                            Some((pns, p)),
                                            resolved,
                                            default_ns,
                                        ) =>
                                    {
                                        clauses.push(format!(
                                            "{port_fqn}.ok_when: {}",
                                            render_expr(e)
                                        ));
                                    }
                                    PortBodyItem::EnsuresOk(e)
                                        if port_clause_expr_refs_visible_to(
                                            e,
                                            pns,
                                            &ver.expanded.catalog,
                                            Some((pns, p)),
                                            resolved,
                                            default_ns,
                                        ) =>
                                    {
                                        clauses.push(format!(
                                            "{port_fqn}.ensures_ok: {}",
                                            render_expr(e)
                                        ));
                                    }
                                    _ => {}
                                }
                            }
                            if !clauses.is_empty() {
                                return clauses;
                            }
                            return vec![format!("{port_fqn}: contract mismatch")];
                        }
                    }
                }
            }
        }
    }
    if let Some(port_fqn) = toks.first().copied()
        && port_fqn.contains("::")
        && !is_fqn_visible_to(resolved, port_fqn, default_ns)
    {
        return vec!["E_CONTRACT_MISMATCH: <inaccessible> contract mismatch".to_owned()];
    }
    if let Some((ns, cf)) = file_ctx
        && toks.len() >= 2
        && let Some((flow, flow_vis)) = find_flow(cf, toks[0])
        && default_ns.is_none_or(|v| is_visible_to(&flow_vis, ns, v))
    {
        if let Some(step) = collect_flow_steps(flow)
            .into_iter()
            .find(|s| s.name == toks[1])
            && let Some(callee) = resolved.resolve_port(ns, &step.tail.callee)
            && default_ns.is_some_and(|v| !is_visible_to(&callee.vis, &callee.ns, v))
        {
            let step_label =
                if default_ns.is_some_and(|v| v != ns) && is_compensate_step(flow, toks[1]) {
                    "<inaccessible>"
                } else {
                    toks[1]
                };
            return vec![format!(
                "{ns}::{}.{step_label} contract mismatch on <inaccessible>",
                flow.name
            )];
        }
        let base_msg = strip_contract_core_suffix(&f.message, ns, default_ns);
        return vec![sanitize_message_for_viewer(
            base_msg,
            resolved,
            Some(ns),
            default_ns,
        )];
    }
    let diag_ns = file_ctx.map(|(ns, _)| ns);
    let base_msg = diag_ns.map_or(f.message.as_str(), |ns| {
        strip_contract_core_suffix(&f.message, ns, default_ns)
    });
    let sanitized = sanitize_message_for_viewer(base_msg, resolved, diag_ns, default_ns);
    vec![format!("{} at {}: {sanitized}", f.code, f.location)]
}

fn strip_contract_core_suffix<'a>(msg: &'a str, diag_ns: &str, viewer_ns: Option<&str>) -> &'a str {
    if viewer_ns.is_some_and(|v| v != diag_ns)
        && let Some((head, _)) = msg.split_once(" (core: ")
    {
        return head;
    }
    msg
}

fn extract_unhandled_outcome_core(
    f: &WhatIfFinding,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let toks = backtick_tokens(&f.message);
    if let Some((ns, cf)) = file_ctx
        && toks.len() >= 3
        && let Some((flow, flow_vis)) = find_flow(cf, toks[0])
        && default_ns.is_none_or(|v| is_visible_to(&flow_vis, ns, v))
    {
        let step_name = toks[1];
        let step_label =
            if default_ns.is_some_and(|v| v != ns) && is_compensate_step(flow, step_name) {
                "<inaccessible>"
            } else {
                step_name
            };
        let kind = if f.message.contains("does not handle env ") {
            "env"
        } else {
            "fail"
        };
        let tag = f
            .message
            .split_whitespace()
            .find(|w| w.starts_with('\'') && w.ends_with('\''))
            .unwrap_or("'<outcome>'");
        let mut out = Vec::new();
        if let Some(step) = collect_flow_steps(flow)
            .into_iter()
            .find(|s| s.name == step_name)
            && let Some(callee) = resolved.resolve_port(ns, &step.tail.callee)
            && default_ns.is_none_or(|v| is_visible_to(&callee.vis, &callee.ns, v))
        {
            out.push(format!(
                "{}::{}.{} declares {kind} {tag}",
                callee.ns, callee.comp, callee.name
            ));
            out.push(format!(
                "{ns}::{}.{step_label} omits {kind} {tag} handler",
                flow.name
            ));
        } else {
            out.push(format!(
                "{ns}::{}.{step_label} omits {kind} handler on <inaccessible>",
                flow.name
            ));
        }
        return out;
    }
    fallback_core(f, file_ctx, resolved, default_ns)
}

fn extract_lock_io_core(
    f: &WhatIfFinding,
    ver: &VerificationOutput,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let toks = backtick_tokens(&f.message);
    if let Some((ns, cf)) = file_ctx
        && toks.len() >= 4
        && let Some((flow, flow_vis)) = find_flow(cf, toks[0])
        && default_ns.is_none_or(|v| is_visible_to(&flow_vis, ns, v))
    {
        let lock_raw = toks[1];
        let step_name = toks[3];
        let mut out = Vec::new();
        if let Some(ls) = flow
            .hold_locks
            .iter()
            .find(|l| render_path(&l.lock) == lock_raw)
        {
            if let Some((lns, lname)) = resolved.resolve_item(ns, &ls.lock)
                && is_fqn_visible_to(resolved, &format!("{lns}::{lname}"), default_ns)
            {
                let reentrant = lookup_lock_reentrant(&ver.expanded.catalog, &lns, &lname);
                out.push(format!("{lns}::{lname}.reentrant={reentrant}"));
            }
            let from_label =
                if default_ns.is_some_and(|v| v != ns) && is_compensate_step(flow, &ls.from_step) {
                    "<inaccessible>"
                } else {
                    ls.from_step.as_str()
                };
            let to_label =
                if default_ns.is_some_and(|v| v != ns) && is_compensate_step(flow, &ls.to_step) {
                    "<inaccessible>"
                } else {
                    ls.to_step.as_str()
                };
            out.push(format!(
                "{ns}::{}.hold_locks {from_label}..{to_label}",
                flow.name
            ));
        }
        if let Some(step) = collect_flow_steps(flow)
            .into_iter()
            .find(|s| s.name == step_name)
            && let Some(callee) = resolved.resolve_port(ns, &step.tail.callee)
            && default_ns.is_none_or(|v| is_visible_to(&callee.vis, &callee.ns, v))
        {
            let ext_target = find_port_external_target(
                catalog_port_lookup(
                    &ver.expanded.catalog,
                    &callee.ns,
                    &callee.comp,
                    &callee.name,
                ),
                &callee.ns,
                resolved,
                default_ns,
            )
            .unwrap_or_else(|| "external".to_owned());
            out.push(format!(
                "{}::{}.{}.effects external({ext_target})",
                callee.ns, callee.comp, callee.name
            ));
        }
        if !out.is_empty() {
            return out;
        }
    }
    fallback_core(f, file_ctx, resolved, default_ns)
}

fn catalog_port_lookup<'a>(
    catalog: &'a Catalog,
    callee_ns: &str,
    comp: &str,
    port: &str,
) -> Option<&'a PortDecl> {
    let cf = catalog.files.get(callee_ns)?;
    for e in &cf.file.entries {
        if let TopEntryKind::Component(c) = &e.kind
            && c.name == comp
        {
            for m in &c.members {
                if let CompMemberKind::Port(p) = &m.kind
                    && p.name == port
                {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn find_port_external_target(
    port: Option<&PortDecl>,
    port_ns: &str,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Option<String> {
    let p = port?;
    for clause in &p.tail.clauses {
        if let PortClause::Effects(effs) = clause {
            for eff in effs {
                if let Effect::External(path) = eff {
                    if let Some((ens, ename)) = resolved.resolve_item(port_ns, path) {
                        if !is_fqn_visible_to(resolved, &format!("{ens}::{ename}"), default_ns) {
                            return None;
                        }
                        if default_ns
                            .is_some_and(|v| !path_alias_visible_to(path, port_ns, resolved, v))
                        {
                            return Some(if default_ns == Some(&ens) {
                                ename
                            } else {
                                format!("{ens}::{ename}")
                            });
                        }
                        return Some(render_path(path));
                    }
                    if default_ns.is_some_and(|v| v != port_ns) {
                        return None;
                    }
                    return Some(render_path(path));
                }
            }
        }
    }
    None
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
            format!("{port_fqn}.env missing"),
        ];
    }
    fallback_core(f, file_ctx, resolved, default_ns)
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
        {
            for e in &cf.file.entries {
                if let TopEntryKind::Invariant(inv) = &e.kind
                    && inv.name == iname
                {
                    let scope_ok =
                        inv_scope_refs_visible_to(&inv.scope, &ins, resolved, default_ns);
                    let inv_port_ctx = match (&inv.scope, scope_ok) {
                        (crate::syntax::ast::InvScope::OnInvoke(r), true) => {
                            resolved.resolve_port(&ins, r).and_then(|ps| {
                                find_port_in_catalog(
                                    &ver.expanded.catalog,
                                    &ps.ns,
                                    &ps.comp,
                                    &ps.name,
                                )
                                .and_then(|pd| {
                                    ver.expanded
                                        .catalog
                                        .files
                                        .get_key_value(&ps.ns)
                                        .map(|(k, _)| (k.as_str(), pd))
                                })
                            })
                        }
                        _ => None,
                    };
                    let scope_label = if scope_ok {
                        render_inv_scope_summary(&inv.scope)
                    } else {
                        "on invoke".to_owned()
                    };
                    match &inv.body {
                        InvariantBody::Expr(ex)
                            if port_expr_refs_visible_to(
                                ex,
                                &ins,
                                &ver.expanded.catalog,
                                inv_port_ctx,
                                resolved,
                                default_ns,
                            ) =>
                        {
                            out.push(format!("{ifqn} ({scope_label}): {}", render_expr(ex)));
                        }
                        _ => {
                            out.push(format!("invariant {ifqn} ({scope_label})"));
                        }
                    }
                    break;
                }
            }
        }
        if out.is_empty() {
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

fn lookup_lock_reentrant(catalog: &Catalog, lns: &str, lname: &str) -> bool {
    let Some(cf) = catalog.files.get(lns) else {
        return false;
    };
    for e in &cf.file.entries {
        if let TopEntryKind::Lock(ld) = &e.kind
            && ld.name == lname
        {
            for attr in &ld.attrs {
                if let AttrItem::Named {
                    key: AttrKey::Word(k),
                    value: AttrVal::Expr(Expr::Literal(Literal::Bool(b))),
                } = attr
                    && k == "reentrant"
                {
                    return *b;
                }
            }
        }
    }
    false
}

fn lookup_symbol_by_fqn<'a>(
    resolved: &'a ResolvedCatalog,
    fqn: &str,
) -> Option<(String, String, &'a crate::check::e0_resolve::SymbolEntry)> {
    let segs: Vec<&str> = fqn.split("::").collect();
    for split in (1..segs.len()).rev() {
        let cand_ns = segs[..split].join("::");
        let cand_item = segs[split..].join("::");
        if let Some(sym) = resolved
            .symbols
            .get(&cand_ns)
            .and_then(|m| m.get(&cand_item))
        {
            return Some((cand_ns, cand_item, sym));
        }
    }
    None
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

fn extract_cycle_core(
    f: &WhatIfFinding,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let diag_ns = file_ctx.map(|(ns, _)| ns);
    let sanitized = sanitize_message_for_viewer(&f.message, resolved, diag_ns, default_ns);
    let chain = sanitized
        .split_once(": ")
        .map_or(sanitized.as_str(), |(_, rhs)| rhs);
    if chain.contains(" -> ") {
        let parts: Vec<&str> = chain.split(" -> ").collect();
        if parts.len() >= 2 {
            let mut edges = Vec::new();
            for pair in parts.windows(2).take(MAX_CORE_ITEMS) {
                edges.push(format!("{} -> {}", pair[0].trim(), pair[1].trim()));
            }
            return edges;
        }
    }
    vec![format!("{}: {sanitized}", f.code)]
}

fn fallback_core(
    f: &WhatIfFinding,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let diag_ns = file_ctx.map(|(ns, _)| ns);
    let sanitized = sanitize_message_for_viewer(&f.message, resolved, diag_ns, default_ns);
    vec![format!("{} at {}: {sanitized}", f.code, f.location)]
}
