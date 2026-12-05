//! Per-diagnostic conflict clause extractors for `v0.2` `faro_what_if` blocking findings
//! (pre-split from `core_extract.rs` to stay `<= 800` LOC).

use faro_syntax::fmt::{render_expr, render_field_path};
use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, CompMemberKind, Expr, Literal, PortDecl, TopEntryKind, Visibility,
};
use faro_syntax::syntax::ast_flow::{FlowDecl, FlowStepItem, StepDecl};

use crate::catalog::{Catalog, CatalogFile};
use crate::check::e0_resolve::{ResolvedCatalog, SymbolEntry};
use crate::query::scoped::is_visible_to;
use crate::query::sensitivity::{is_fqn_visible_to, sanitize_message_for_viewer};

use super::core_vis::{core_clause_visible, is_compensate_step};
use super::eval::VerificationOutput;
use super::{MAX_CORE_ITEMS, WhatIfFinding};

pub(super) fn find_flow<'a>(cf: &'a CatalogFile, name: &str) -> Option<(&'a FlowDecl, Visibility)> {
    cf.file.entries.iter().find_map(|e| match &e.kind {
        TopEntryKind::Flow(fl) if fl.name == name => {
            Some((fl.as_ref(), e.vis.clone().unwrap_or(Visibility::Internal)))
        }
        _ => None,
    })
}

pub(super) fn collect_flow_steps_flat(flow: &FlowDecl) -> Vec<&StepDecl> {
    fn walk<'a>(items: &'a [FlowStepItem], out: &mut Vec<&'a StepDecl>) {
        for it in items {
            match it {
                FlowStepItem::Step(s) => out.push(s),
                FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => walk(&b.items, out),
            }
        }
    }
    let mut out = Vec::new();
    if let Some(steps) = &flow.steps {
        walk(&steps.items, &mut out);
    }
    if let Some(faro_syntax::syntax::ast_flow::CompensateSection::Steps(b)) = &flow.compensate {
        walk(&b.items, &mut out);
    }
    out
}

pub(super) fn backtick_tokens(msg: &str) -> Vec<&str> {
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

pub(super) fn lookup_symbol_by_fqn<'a>(
    resolved: &'a ResolvedCatalog,
    fqn: &str,
) -> Option<(String, String, &'a SymbolEntry)> {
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

pub(super) fn catalog_port_lookup<'a>(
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

pub(super) fn lookup_lock_reentrant(catalog: &Catalog, lns: &str, lname: &str) -> bool {
    let Some(cf) = catalog.files.get(lns) else {
        return false;
    };
    for e in &cf.file.entries {
        if let TopEntryKind::Lock(ld) = &e.kind
            && ld.name == lname
        {
            for attr in &e.bracket_attrs {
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

pub(super) fn find_enclosing_lock_target(
    flow: &FlowDecl,
    step_name: &str,
) -> Option<(Option<String>, String)> {
    fn walk(
        items: &[FlowStepItem],
        step_name: &str,
        cur_lock: Option<&(Option<String>, String)>,
    ) -> Option<(Option<String>, String)> {
        for it in items {
            match it {
                FlowStepItem::Step(s) if s.name == step_name => {
                    return cur_lock.cloned();
                }
                FlowStepItem::Step(_) => {}
                FlowStepItem::Lock(b) => {
                    let next_lock = (b.label.clone(), render_field_path(&b.target));
                    if let Some(found) = walk(&b.items, step_name, Some(&next_lock)) {
                        return Some(found);
                    }
                }
                FlowStepItem::Transaction(b) => {
                    if let Some(found) = walk(&b.items, step_name, cur_lock) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }
    flow.steps
        .as_ref()
        .and_then(|s| walk(&s.items, step_name, None))
        .or_else(|| {
            if let Some(faro_syntax::syntax::ast_flow::CompensateSection::Steps(b)) =
                &flow.compensate
            {
                walk(&b.items, step_name, None)
            } else {
                None
            }
        })
}

pub(super) fn extract_unmapped_input_core(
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
        if let Some(step) = collect_flow_steps_flat(flow)
            .into_iter()
            .find(|s| s.name == step_name)
            && let Some(callee) = resolved.resolve_port(ns, &step.callee)
        {
            let callee_fqn = format!("{}::{}.{}", callee.ns, callee.comp, callee.name);
            if default_ns.is_none_or(|v| is_visible_to(&callee.vis, &callee.ns, v)) {
                return vec![
                    format!("{callee_fqn}.in.{param_name} required"),
                    format!(
                        "{ns}::{}.{step_label} invokes {}.{}",
                        flow.name, callee.comp, callee.name
                    ),
                ];
            }
        }
        return vec![format!(
            "{ns}::{}.{step_label} missing required input on <inaccessible>",
            flow.name
        )];
    }
    fallback_core(f, file_ctx, resolved, default_ns)
}

pub(super) fn extract_nullability_core(
    f: &WhatIfFinding,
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
            && let Some(step) = collect_flow_steps_flat(flow)
                .into_iter()
                .find(|s| s.name == step_name)
        {
            if default_ns.is_none_or(|v| v == ns)
                && let Some(arg) = step
                    .args
                    .iter()
                    .find(|a| a.name.as_deref() == Some(param_name))
            {
                out.push(format!(
                    "{ns}::{}.{step_label}: `{}` is Option",
                    flow.name,
                    render_expr(&arg.value)
                ));
            }
            if let Some(callee) = resolved.resolve_port(ns, &step.callee)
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

pub(super) fn extract_unhandled_outcome_core(
    f: &WhatIfFinding,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let toks = backtick_tokens(&f.message);
    if let Some((ns, cf)) = file_ctx
        && toks.len() >= 2
        && let Some((flow_name, step_name)) =
            toks[0].split_once('.').or_else(|| Some((toks[0], toks[1])))
        && let Some((flow, flow_vis)) = find_flow(cf, flow_name)
        && default_ns.is_none_or(|v| is_visible_to(&flow_vis, ns, v))
    {
        let tag = toks
            .iter()
            .copied()
            .find(|t| t.starts_with('\'') && t.ends_with('\''))
            .or_else(|| {
                f.message
                    .split_whitespace()
                    .find(|w| w.starts_with('\'') && w.ends_with('\''))
            })
            .unwrap_or("'<outcome>'");

        // Transaction `'SerializationConflict'` unhandled outcome (`e0_resolve/flows.rs`).
        if step_name.starts_with("transaction(") && toks.len() >= 3 {
            let ds_fqn = toks[2];
            let ds_visible = is_fqn_visible_to(resolved, ds_fqn, default_ns);
            let target_lbl = if ds_visible {
                step_name
            } else {
                "transaction(<inaccessible>)"
            };
            let mut clauses = Vec::new();
            if ds_visible {
                clauses.push(format!("{ds_fqn} may emit env_err {tag}"));
            }
            clauses.push(format!(
                "{ns}::{}.{target_lbl} omits env_err {tag} handler",
                flow.name
            ));
            return clauses;
        }

        // Flow `rethrows` undeclared outcome on entry target port (`e0_resolve/flows.rs`).
        if f.message.contains("rethrows") {
            let kind = if tag == "'SerializationConflict'" || f.message.contains("env_err") {
                "env_err"
            } else {
                "logic_err"
            };
            let entry_label = resolved
                .resolve_port(ns, &flow.target)
                .filter(|p| default_ns.is_none_or(|v| is_visible_to(&p.vis, &p.ns, v)))
                .map_or_else(
                    || "<inaccessible>".to_owned(),
                    |p| format!("{}::{}.{}", p.ns, p.comp, p.name),
                );
            return vec![format!(
                "{ns}::{} rethrows {kind} {tag} undeclared on {entry_label}",
                flow.name
            )];
        }

        let step_label =
            if default_ns.is_some_and(|v| v != ns) && is_compensate_step(flow, step_name) {
                "<inaccessible>"
            } else {
                step_name
            };
        let kind = if f.message.contains("env_err") {
            "env_err"
        } else {
            "logic_err"
        };
        if let Some(step) = collect_flow_steps_flat(flow)
            .into_iter()
            .find(|s| s.name == step_name)
            && let Some(callee) = resolved.resolve_port(ns, &step.callee)
            && default_ns.is_none_or(|v| is_visible_to(&callee.vis, &callee.ns, v))
        {
            return vec![
                format!(
                    "{}::{}.{} declares {kind} {tag}",
                    callee.ns, callee.comp, callee.name
                ),
                format!(
                    "{ns}::{}.{step_label} omits {kind} {tag} handler",
                    flow.name
                ),
            ];
        }
        return vec![format!(
            "{ns}::{}.{step_label} omits {kind} handler on <inaccessible>",
            flow.name
        )];
    }
    fallback_core(f, file_ctx, resolved, default_ns)
}

pub(super) fn extract_lock_io_core(
    f: &WhatIfFinding,
    ver: &VerificationOutput,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let toks = backtick_tokens(&f.message);
    if let Some((ns, cf)) = file_ctx
        && toks.len() >= 2
        && let Some((flow_name, step_name)) = toks[0].split_once('.').or_else(|| {
            Some((
                toks[0],
                toks.get(3).or_else(|| toks.get(2)).copied().unwrap_or(""),
            ))
        })
        && let Some((flow, flow_vis)) = find_flow(cf, flow_name)
        && default_ns.is_none_or(|v| is_visible_to(&flow_vis, ns, v))
    {
        let mut out = Vec::new();
        if let Some((label, lock_target)) = find_enclosing_lock_target(flow, step_name) {
            if let Some((lns, lname)) = resolved.resolve_item(
                ns,
                &faro_syntax::syntax::ast::Path {
                    segments: lock_target.split("::").map(str::to_owned).collect(),
                },
            ) && is_fqn_visible_to(resolved, &format!("{lns}::{lname}"), default_ns)
            {
                let reentrant = lookup_lock_reentrant(&ver.expanded.catalog, &lns, &lname);
                out.push(format!("{lns}::{lname}.reentrant={reentrant}"));
            }
            let scope_label = label.as_deref().unwrap_or(lock_target.as_str());
            out.push(format!("{ns}::{}.lock({scope_label})", flow.name));
        }
        if let Some(step) = collect_flow_steps_flat(flow)
            .into_iter()
            .find(|s| s.name == step_name)
            && let Some(callee) = resolved.resolve_port(ns, &step.callee)
            && default_ns.is_none_or(|v| is_visible_to(&callee.vis, &callee.ns, v))
        {
            out.push(format!(
                "{}::{}.{}.effects external",
                callee.ns, callee.comp, callee.name
            ));
        }
        if !out.is_empty() {
            return out;
        }
    }
    fallback_core(f, file_ctx, resolved, default_ns)
}

pub(super) fn extract_requires_core(
    f: &WhatIfFinding,
    ver: &VerificationOutput,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();
    let toks = backtick_tokens(&f.message);
    for tok in &toks {
        if tok.contains("::") && is_fqn_visible_to(resolved, tok, default_ns) {
            let (pns, rest) = tok.rsplit_once("::").unwrap_or(("", tok));
            if let Some((comp, port)) = rest.split_once('.')
                && let Some(pdecl) = catalog_port_lookup(&ver.expanded.catalog, pns, comp, port)
                && default_ns.is_none_or(|v| v == pns)
                && let Some(req) = pdecl.body.as_ref().and_then(|b| b.requires.as_ref())
            {
                let clause = format!("{tok}.requires: {}", render_expr(req));
                if core_clause_visible(resolved, &clause, default_ns) && out.len() < MAX_CORE_ITEMS
                {
                    out.push(clause);
                }
            }
        }
    }
    if let Some(last) = f.cex.last()
        && default_ns.is_none()
        && out.len() < MAX_CORE_ITEMS
    {
        out.push(format!("witness: {last}"));
    }
    if out.is_empty() {
        fallback_core(f, file_ctx, resolved, default_ns)
    } else {
        out
    }
}

pub(super) fn extract_cycle_core(
    f: &WhatIfFinding,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let diag_ns = file_ctx.map(|(ns, _)| ns);
    let sanitized = sanitize_message_for_viewer(&f.message, resolved, diag_ns, default_ns);
    vec![format!("{}: {sanitized}", f.code)]
}

pub(super) fn fallback_core(
    f: &WhatIfFinding,
    file_ctx: Option<(&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<String> {
    let diag_ns = file_ctx.map(|(ns, _)| ns);
    let sanitized = sanitize_message_for_viewer(&f.message, resolved, diag_ns, default_ns);
    vec![format!("{} at {}: {sanitized}", f.code, f.location)]
}
