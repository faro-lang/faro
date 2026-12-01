//! Code-mode expression and attribute visibility sanitization for cross-namespace `--ns` and
//! `@boundary` rendering.

use std::collections::BTreeSet;

use crate::check::e0_resolve::ResolvedCatalog;
use crate::fmt::{render_attr_items, render_path};
use crate::query::is_visible_to;
use crate::query::sensitivity::{is_fqn_visible_to, sanitize_message_for_viewer};
use crate::syntax::ast::{AttrItem, AttrKey, AttrVal, Expr};

use super::extract_scope::{BOUNDARY_VIEWER_NS, ScopeFilter, is_item_visible, path_item_visible};

/// Sanitizes a diagnostic/CEX message under `eff_viewer` and chains `sanitize_boundary_mentions`
/// whenever `@boundary` constraints are active (covering mixed `--ns` + `@boundary` and mixed
/// `--target <full> --target <foreign>@boundary`).
#[must_use]
pub(super) fn sanitize_diag_for_scope(
    raw: &str,
    resolved: &ResolvedCatalog,
    diag_ns: Option<&str>,
    eff_viewer: Option<&str>,
    scope: &ScopeFilter,
) -> String {
    let msg = match eff_viewer {
        Some(vns) => {
            let msg = sanitize_message_for_viewer(raw, resolved, diag_ns, Some(vns));
            if vns != BOUNDARY_VIEWER_NS && scope.has_boundary_constraints() {
                sanitize_boundary_mentions(&msg, resolved, diag_ns, scope)
            } else {
                msg
            }
        }
        None if scope.has_boundary_constraints() => {
            sanitize_boundary_mentions(raw, resolved, diag_ns, scope)
        }
        None => raw.to_owned(),
    };
    let cross_view = eff_viewer.is_some_and(|v| diag_ns.is_none_or(|dns| dns != v));
    if cross_view || scope.has_boundary_constraints() {
        redact_deterministic_escalation_tag(msg)
    } else {
        msg
    }
}

/// Redacts bare failure tags inside `E_DETERMINISTIC_ESCALATION` messages
/// (`"step `...` escalates deterministic fail <tag> directly to `...`"`).
fn redact_deterministic_escalation_tag(msg: String) -> String {
    const PREFIX: &str = " escalates deterministic fail ";
    const SUFFIX: &str = " directly to ";
    if let Some(p_idx) = msg.find(PREFIX) {
        let tag_start = p_idx + PREFIX.len();
        if let Some(rel_end) = msg[tag_start..].find(SUFFIX) {
            let tag = &msg[tag_start..tag_start + rel_end];
            if tag != "<inaccessible>" {
                let mut out = String::with_capacity(msg.len() + 16);
                out.push_str(&msg[..tag_start]);
                out.push_str("<inaccessible>");
                out.push_str(&msg[tag_start + rel_end..]);
                return out;
            }
        }
    }
    msg
}

/// Sanitizes a rendered `.faro` expression or attribute snippet from `def_ns` for `viewer_ns`
/// and/or `@boundary` constraints in code mode, redacting any single-word, `comp.port`,
/// `comp.Machine`, `#'Tag'` outcome tag, `[cols]`/`Pick<…, [cols]>`, or `::`-qualified symbol
/// whose declaration is not visible.
#[must_use]
pub(super) fn sanitize_code_expr_for_viewer(
    raw: &str,
    resolved: &ResolvedCatalog,
    def_ns: &str,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
) -> String {
    sanitize_code_expr_for_viewer_ext(
        raw,
        resolved,
        def_ns,
        viewer_ns,
        scope,
        false,
        false,
        &BTreeSet::new(),
    )
}

/// Extended code-mode expression sanitizer for foreign/boundary flows and invariants that can
/// additionally redact `req.*`, `in.*`/`out.*`, and step `bind` variables.
#[must_use]
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn sanitize_code_expr_for_viewer_ext(
    raw: &str,
    resolved: &ResolvedCatalog,
    def_ns: &str,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
    redact_req: bool,
    redact_in_out: bool,
    bound_vars: &BTreeSet<&str>,
) -> String {
    let cross_viewer = viewer_ns.is_some_and(|v| v != def_ns);
    if !cross_viewer && !scope.has_boundary_constraints() && !redact_req && !redact_in_out {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut idx = 0usize;
    while idx < bytes.len() {
        let ch = raw[idx..].chars().next().unwrap_or('\0');
        // Preserve single- and double-quoted string/tag literals verbatim.
        if ch == '\'' || ch == '"' {
            let quote = ch;
            let start = idx;
            idx += 1;
            while idx < bytes.len() {
                let c = raw[idx..].chars().next().unwrap_or('\0');
                idx += c.len_utf8();
                if c == '\\' && idx < bytes.len() {
                    let esc = raw[idx..].chars().next().unwrap_or('\0');
                    idx += esc.len_utf8();
                } else if c == quote {
                    break;
                }
            }
            out.push_str(&raw[start..idx]);
            continue;
        }
        if !(ch.is_ascii_alphabetic() || ch == '_') {
            out.push(ch);
            idx += ch.len_utf8();
            continue;
        }
        let start = idx;
        while idx < bytes.len() {
            let c = raw[idx..].chars().next().unwrap_or('\0');
            if c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.') {
                idx += c.len_utf8();
            } else {
                break;
            }
        }
        let raw_tok = &raw[start..idx];
        let trimmed = raw_tok.trim_end_matches([':', '.']);
        let trailing = &raw_tok[trimmed.len()..];
        let has_tag_suffix = trailing.is_empty() && raw[idx..].starts_with("#'");
        if is_code_token_visible(
            resolved,
            def_ns,
            trimmed,
            viewer_ns,
            scope,
            redact_req,
            redact_in_out,
            bound_vars,
            has_tag_suffix,
        ) {
            out.push_str(trimmed);
            out.push_str(trailing);
        } else {
            out.push_str("<inaccessible>");
            out.push_str(trailing);
            if trailing.is_empty() {
                // Also redact an outcome tag suffix (`#'SecretTag'`) attached to a redacted ref.
                if has_tag_suffix {
                    idx += 2;
                    while idx < bytes.len() {
                        let c = raw[idx..].chars().next().unwrap_or('\0');
                        idx += c.len_utf8();
                        if c == '\\' && idx < bytes.len() {
                            let esc = raw[idx..].chars().next().unwrap_or('\0');
                            idx += esc.len_utf8();
                        } else if c == '\'' {
                            break;
                        }
                    }
                } else if raw[idx..].starts_with('[')
                    && let Some(rel_end) = raw[idx..].find(']')
                {
                    // Redact projected column names in `secret_schema[col1, col2]`.
                    idx += rel_end + 1;
                    out.push_str("[<inaccessible>]");
                } else if raw[idx..].starts_with(", [")
                    && let Some(rel_end) = raw[idx + 2..].find(']')
                {
                    // Redact projected column names in `Pick<secret_schema, [col1, col2]>`.
                    idx += 2 + rel_end + 1;
                    out.push_str(", [<inaccessible>]");
                }
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn is_code_token_visible(
    resolved: &ResolvedCatalog,
    def_ns: &str,
    tok: &str,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
    redact_req: bool,
    redact_in_out: bool,
    bound_vars: &BTreeSet<&str>,
    has_tag_suffix: bool,
) -> bool {
    let item_vis_ok = |tns: &str, tname: &str| {
        let tfqn = format!("{tns}::{tname}");
        let v_ok = viewer_ns.is_none_or(|vns| is_item_visible(resolved, tns, tname, vns));
        let b_ok = !scope.is_boundary_constrained(tns, Some(&tfqn))
            || is_item_visible(resolved, tns, tname, BOUNDARY_VIEWER_NS);
        v_ok && b_ok
    };
    let vis_ok = |vis: &crate::syntax::ast::Visibility, tns: &str, tfqn: &str| {
        scope.is_vis_allowed_for(vis, tns, Some(tfqn), viewer_ns)
    };
    let fqn_vis_ok = |fqn: &str| {
        let fqn_ns = fqn.rsplit_once("::").map_or("", |(n, _)| n);
        let v_ok = viewer_ns.is_none_or(|vns| is_fqn_visible_to(resolved, fqn, Some(vns)));
        let b_ok = !scope.is_boundary_constrained(fqn_ns, Some(fqn))
            || is_fqn_visible_to(resolved, fqn, Some(BOUNDARY_VIEWER_NS));
        v_ok && b_ok
    };

    if let Some((first, rest)) = tok.split_once('.') {
        if matches!(first, "in" | "out") {
            return !redact_in_out;
        }
        if first == "req" {
            return !redact_req;
        }
        if bound_vars.contains(first) {
            return false;
        }
        if first == "obligation" {
            return matches!(rest, "active" | "none")
                || is_code_token_visible(
                    resolved,
                    def_ns,
                    rest,
                    viewer_ns,
                    scope,
                    redact_req,
                    redact_in_out,
                    bound_vars,
                    has_tag_suffix,
                );
        }
        let pth = crate::syntax::ast::Path {
            segments: if first.contains("::") {
                first.split("::").map(str::to_owned).collect()
            } else {
                vec![first.to_owned()]
            },
        };
        if let Some((tns, tname)) = resolved.resolve_item(def_ns, &pth) {
            if !item_vis_ok(&tns, &tname) {
                return false;
            }
            let member = rest.split('.').next().unwrap_or(rest);
            if let Some(ps) = resolved
                .ports
                .get(&tns)
                .and_then(|c| c.get(&tname))
                .and_then(|p| p.get(member))
            {
                return vis_ok(&ps.vis, &tns, &format!("{tns}::{tname}.{member}"));
            }
            if let Some((owner_comp, m_vis)) =
                resolved.machines.get(&tns).and_then(|m| m.get(member))
                && owner_comp == &tname
            {
                return vis_ok(m_vis, &tns, &format!("{tns}::{member}"));
            }
            return true;
        }
        if first.contains("::") {
            return fqn_vis_ok(tok);
        }
        if let Some((_, m_vis)) = resolved.machines.get(def_ns).and_then(|m| m.get(first)) {
            return vis_ok(m_vis, def_ns, &format!("{def_ns}::{first}"));
        }
        return true;
    }

    if bound_vars.contains(tok)
        || (redact_req && tok == "req")
        || (redact_in_out && matches!(tok, "in" | "out"))
    {
        return false;
    }

    if tok.contains("::") {
        let pth = crate::syntax::ast::Path {
            segments: tok.split("::").map(str::to_owned).collect(),
        };
        if let Some((tns, tname)) = resolved.resolve_item(def_ns, &pth) {
            return item_vis_ok(&tns, &tname);
        }
        return fqn_vis_ok(tok);
    }

    // Single-word identifier: redact if it resolves to a non-visible item or machine in `def_ns`.
    let pth = crate::syntax::ast::Path {
        segments: vec![tok.to_owned()],
    };
    if let Some((tns, tname)) = resolved.resolve_item(def_ns, &pth) {
        return item_vis_ok(&tns, &tname);
    }
    if let Some((_, m_vis)) = resolved.machines.get(def_ns).and_then(|m| m.get(tok)) {
        return vis_ok(m_vis, def_ns, &format!("{def_ns}::{tok}"));
    }
    // Same-component unqualified port outcome references (e.g. `int_port#'Tag'`).
    // Gated on `has_tag_suffix` so common field/attribute words (`id`, `status`, `snapshot`)
    // are never corrupted by a homonym internal port in `def_ns`.
    if has_tag_suffix
        && let Some(comps) = resolved.ports.get(def_ns)
        && comps.iter().any(|(comp, ps)| {
            ps.get(tok)
                .is_some_and(|p| !vis_ok(&p.vis, def_ns, &format!("{def_ns}::{comp}.{tok}")))
        })
    {
        return false;
    }
    true
}

/// Renders an attribute list (`idempotent(...)`, `concurrency(...)`, datastore attrs) while
/// filtering out non-visible `assumes` and `conflicts` entries for a foreign or `@boundary` viewer.
#[must_use]
pub(super) fn render_attrs_for_viewer(
    attrs: &[AttrItem],
    def_ns: &str,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
) -> String {
    let cross_viewer = viewer_ns.is_some_and(|v| v != def_ns);
    if !cross_viewer && !scope.has_boundary_constraints() {
        return render_attr_items(attrs);
    }
    let mut parts = Vec::new();
    for item in attrs {
        match item {
            AttrItem::Named {
                key: AttrKey::Word(k),
                value,
            } if k == "assumes" || k == "conflicts" => {
                if let Some(filtered) =
                    filter_path_attr_val(value, def_ns, resolved, viewer_ns, scope)
                {
                    parts.push(format!("{k}: {filtered}"));
                }
            }
            _ => {
                let single = render_attr_items(std::slice::from_ref(item));
                parts.push(sanitize_code_expr_for_viewer(
                    &single, resolved, def_ns, viewer_ns, scope,
                ));
            }
        }
    }
    parts.join(", ")
}

fn filter_path_attr_val(
    val: &AttrVal,
    def_ns: &str,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
) -> Option<String> {
    match val {
        AttrVal::List { items, .. } => {
            let kept: Vec<String> = items
                .iter()
                .filter_map(|it| filter_path_attr_val(it, def_ns, resolved, viewer_ns, scope))
                .collect();
            if kept.is_empty() {
                None
            } else {
                Some(format!("[{}]", kept.join(", ")))
            }
        }
        AttrVal::Expr(Expr::Ref(r)) => {
            if path_item_visible(resolved, def_ns, &r.field_path.path, viewer_ns, scope) {
                Some(render_path(&r.field_path.path))
            } else {
                None
            }
        }
        AttrVal::Wildcard(_) => Some("*".to_owned()),
        _ => None,
    }
}

/// Redacts references inside diagnostic/CEX text `raw` that target a `@boundary`-constrained
/// namespace or node and are not `Visibility::Pub`, while leaving unconstrained full targets
/// intact (used for mixed `--target <full> --target <foreign>@boundary` renders with no `--ns`).
#[must_use]
pub(super) fn sanitize_boundary_mentions(
    raw: &str,
    resolved: &ResolvedCatalog,
    diag_ns: Option<&str>,
    scope: &ScopeFilter,
) -> String {
    if !scope.has_boundary_constraints() {
        return raw.to_owned();
    }
    let mut raw = raw;
    if let Some(port_fqn) = raw
        .strip_prefix("on invoke contract mismatch on `")
        .and_then(|tail| tail.split_once('`'))
        .map(|(fqn, _)| fqn.trim())
    {
        let pns = port_fqn.rsplit_once("::").map(|(n, _)| n);
        let comp_fqn = port_fqn.rsplit_once('.').map(|(c, _)| c);
        let port_restricted = pns.is_some_and(|ns| {
            scope.is_boundary_constrained(ns, Some(port_fqn))
                || comp_fqn.is_some_and(|c| scope.is_boundary_constrained(ns, Some(c)))
                || (scope.active && !scope.includes_namespace(ns))
        });
        if port_restricted {
            if let Some((head, _)) = raw.split_once(" (core: ") {
                raw = head;
            }
            if let Some((head, _)) = raw.split_once(": violated at [") {
                raw = head;
            }
        }
    }
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut idx = 0usize;
    while idx < bytes.len() {
        let ch = raw[idx..].chars().next().unwrap_or('\0');
        // Backticked token: check whether it resolves to a boundary-constrained non-pub item.
        if ch == '`'
            && let Some(rel_end) = raw[idx + 1..].find('`')
        {
            let inner = &raw[idx + 1..idx + 1 + rel_end];
            if boundary_token_hidden(resolved, diag_ns, inner.trim(), scope) {
                out.push_str("`<inaccessible>`");
            } else {
                out.push('`');
                out.push_str(inner);
                out.push('`');
            }
            idx += rel_end + 2;
            continue;
        }
        if !(ch.is_ascii_alphabetic() || ch == '_') {
            out.push(ch);
            idx += ch.len_utf8();
            continue;
        }
        let start = idx;
        while idx < bytes.len() {
            let c = raw[idx..].chars().next().unwrap_or('\0');
            if c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.') {
                idx += c.len_utf8();
            } else {
                break;
            }
        }
        let raw_tok = &raw[start..idx];
        let trimmed = raw_tok.trim_end_matches([':', '.']);
        let trailing = &raw_tok[trimmed.len()..];
        if (trimmed.contains("::") || trimmed.contains('.'))
            && boundary_token_hidden(resolved, diag_ns, trimmed, scope)
        {
            out.push_str("<inaccessible>");
            out.push_str(trailing);
        } else {
            out.push_str(raw_tok);
        }
    }
    out
}

#[allow(clippy::too_many_lines)]
fn boundary_token_hidden(
    resolved: &ResolvedCatalog,
    diag_ns: Option<&str>,
    tok: &str,
    scope: &ScopeFilter,
) -> bool {
    if tok.is_empty() {
        return false;
    }
    if tok.contains("::") {
        let mut cur = tok;
        while let Some((ns_part, _)) = cur.rsplit_once("::") {
            let rest = &tok[ns_part.len() + 2..];
            if resolved.symbols.contains_key(ns_part)
                || resolved.machines.contains_key(ns_part)
                || resolved.ports.contains_key(ns_part)
            {
                let item_fqn = format!("{ns_part}::{rest}");
                if scope.is_boundary_constrained(ns_part, Some(&item_fqn)) {
                    return !is_fqn_visible_to(resolved, &item_fqn, Some(BOUNDARY_VIEWER_NS));
                }
                // Check port/machine under `ns_part::comp.member`.
                if let Some((comp, member_rest)) = rest.split_once('.') {
                    let member = member_rest.split('.').next().unwrap_or(member_rest);
                    let comp_fqn = format!("{ns_part}::{comp}");
                    let port_fqn = format!("{ns_part}::{comp}.{member}");
                    let mach_fqn = format!("{ns_part}::{member}");
                    if scope.is_boundary_constrained(ns_part, Some(&comp_fqn))
                        || scope.is_boundary_constrained(ns_part, Some(&port_fqn))
                        || scope.is_boundary_constrained(ns_part, Some(&mach_fqn))
                    {
                        if resolved
                            .symbols
                            .get(ns_part)
                            .and_then(|s| s.get(comp))
                            .is_some_and(|sym| {
                                !is_visible_to(&sym.vis, ns_part, BOUNDARY_VIEWER_NS)
                            })
                        {
                            return true;
                        }
                        return !is_fqn_visible_to(resolved, &port_fqn, Some(BOUNDARY_VIEWER_NS))
                            && !is_fqn_visible_to(resolved, &mach_fqn, Some(BOUNDARY_VIEWER_NS));
                    }
                }
                return false;
            }
            cur = ns_part;
        }
        // Handle namespace-aliased paths (e.g., `Alias::b_svc.parent_port` or `Alias::parent_inv`).
        if let Some(ns) = diag_ns
            && let Some((alias, rest)) = tok.split_once("::")
            && let Some(target_ns) = resolved.ns_aliases.get(ns).and_then(|m| m.get(alias))
        {
            return boundary_token_hidden(
                resolved,
                diag_ns,
                &format!("{target_ns}::{rest}"),
                scope,
            );
        }
        return false;
    }
    // Unqualified `comp.port` / `comp.Machine` / `Machine.counter` / `schema.field`.
    if let Some((first, rest)) = tok.split_once('.') {
        let member = rest.split('.').next().unwrap_or(rest);
        if let Some(ns) = diag_ns {
            let pth = crate::syntax::ast::Path {
                segments: vec![first.to_owned()],
            };
            if let Some((tns, tname)) = resolved.resolve_item(ns, &pth) {
                let comp_fqn = format!("{tns}::{tname}");
                let port_fqn = format!("{tns}::{tname}.{member}");
                let mach_fqn = format!("{tns}::{member}");
                if scope.is_boundary_constrained(&tns, Some(&comp_fqn))
                    || scope.is_boundary_constrained(&tns, Some(&port_fqn))
                    || scope.is_boundary_constrained(&tns, Some(&mach_fqn))
                {
                    if !is_item_visible(resolved, &tns, &tname, BOUNDARY_VIEWER_NS) {
                        return true;
                    }
                    if let Some(ps) = resolved
                        .ports
                        .get(&tns)
                        .and_then(|c| c.get(&tname))
                        .and_then(|p| p.get(member))
                    {
                        return !is_visible_to(&ps.vis, &tns, BOUNDARY_VIEWER_NS);
                    }
                    if let Some((owner_comp, m_vis)) =
                        resolved.machines.get(&tns).and_then(|m| m.get(member))
                        && owner_comp == &tname
                    {
                        return !is_visible_to(m_vis, &tns, BOUNDARY_VIEWER_NS);
                    }
                    return false;
                }
                return false;
            }
            if let Some((owner_comp, m_vis)) = resolved.machines.get(ns).and_then(|m| m.get(first))
            {
                let comp_fqn = format!("{ns}::{owner_comp}");
                let mach_fqn = format!("{ns}::{first}");
                if scope.is_boundary_constrained(ns, Some(&comp_fqn))
                    || scope.is_boundary_constrained(ns, Some(&mach_fqn))
                {
                    return !is_visible_to(m_vis, ns, BOUNDARY_VIEWER_NS)
                        || !is_item_visible(resolved, ns, owner_comp, BOUNDARY_VIEWER_NS);
                }
                return false;
            }
        }
        // Fallback for unqualified foreign E3 `TraceStep.action` references (e.g., `b_svc.parent_port`).
        for (p_ns, comps) in &resolved.ports {
            if let Some(ps) = comps.get(first).and_then(|pm| pm.get(member)) {
                let comp_fqn = format!("{p_ns}::{first}");
                let port_fqn = format!("{p_ns}::{first}.{member}");
                if (scope.is_boundary_constrained(p_ns, Some(&comp_fqn))
                    || scope.is_boundary_constrained(p_ns, Some(&port_fqn)))
                    && (!is_visible_to(&ps.vis, p_ns, BOUNDARY_VIEWER_NS)
                        || !is_item_visible(resolved, p_ns, first, BOUNDARY_VIEWER_NS))
                {
                    return true;
                }
            }
        }
        for (m_ns, machs) in &resolved.machines {
            if let Some((owner_comp, m_vis)) = machs.get(first) {
                let comp_fqn = format!("{m_ns}::{owner_comp}");
                let m_fqn = format!("{m_ns}::{first}");
                if (scope.is_boundary_constrained(m_ns, Some(&comp_fqn))
                    || scope.is_boundary_constrained(m_ns, Some(&m_fqn)))
                    && (!is_visible_to(m_vis, m_ns, BOUNDARY_VIEWER_NS)
                        || !is_item_visible(resolved, m_ns, owner_comp, BOUNDARY_VIEWER_NS))
                {
                    return true;
                }
            }
            if let Some((owner_comp, m_vis)) = machs.get(member)
                && owner_comp == first
            {
                let comp_fqn = format!("{m_ns}::{first}");
                let m_fqn = format!("{m_ns}::{member}");
                if (scope.is_boundary_constrained(m_ns, Some(&comp_fqn))
                    || scope.is_boundary_constrained(m_ns, Some(&m_fqn)))
                    && (!is_visible_to(m_vis, m_ns, BOUNDARY_VIEWER_NS)
                        || !is_item_visible(resolved, m_ns, first, BOUNDARY_VIEWER_NS))
                {
                    return true;
                }
            }
        }
        for (s_ns, syms) in &resolved.symbols {
            if let Some(sym) = syms.get(first) {
                let s_fqn = format!("{s_ns}::{first}");
                if scope.is_boundary_constrained(s_ns, Some(&s_fqn))
                    && !is_visible_to(&sym.vis, s_ns, BOUNDARY_VIEWER_NS)
                {
                    return true;
                }
            }
        }
        return false;
    }

    // Bare identifier (e.g., backticked `invariant`, `obligation`, `lock`, or `Machine`).
    if let Some(ns) = diag_ns {
        let pth = crate::syntax::ast::Path {
            segments: vec![tok.to_owned()],
        };
        if let Some((tns, tname)) = resolved.resolve_item(ns, &pth) {
            let fqn = format!("{tns}::{tname}");
            return scope.is_boundary_constrained(&tns, Some(&fqn))
                && !is_item_visible(resolved, &tns, &tname, BOUNDARY_VIEWER_NS);
        }
        if let Some((owner_comp, m_vis)) = resolved.machines.get(ns).and_then(|m| m.get(tok)) {
            let comp_fqn = format!("{ns}::{owner_comp}");
            let m_fqn = format!("{ns}::{tok}");
            return (scope.is_boundary_constrained(ns, Some(&comp_fqn))
                || scope.is_boundary_constrained(ns, Some(&m_fqn)))
                && (!is_visible_to(m_vis, ns, BOUNDARY_VIEWER_NS)
                    || !is_item_visible(resolved, ns, owner_comp, BOUNDARY_VIEWER_NS));
        }
    }
    for (s_ns, syms) in &resolved.symbols {
        if let Some(sym) = syms.get(tok) {
            let s_fqn = format!("{s_ns}::{tok}");
            if scope.is_boundary_constrained(s_ns, Some(&s_fqn))
                && !is_visible_to(&sym.vis, s_ns, BOUNDARY_VIEWER_NS)
            {
                return true;
            }
        }
    }
    for (m_ns, machs) in &resolved.machines {
        if let Some((owner_comp, m_vis)) = machs.get(tok) {
            let comp_fqn = format!("{m_ns}::{owner_comp}");
            let m_fqn = format!("{m_ns}::{tok}");
            if (scope.is_boundary_constrained(m_ns, Some(&comp_fqn))
                || scope.is_boundary_constrained(m_ns, Some(&m_fqn)))
                && (!is_visible_to(m_vis, m_ns, BOUNDARY_VIEWER_NS)
                    || !is_item_visible(resolved, m_ns, owner_comp, BOUNDARY_VIEWER_NS))
            {
                return true;
            }
        }
    }
    false
}

pub(super) fn extract_diagnostics(
    diag_catalog: &crate::catalog::Catalog,
    resolved: &ResolvedCatalog,
    diagnostics: &[(String, crate::diag::Diagnostic)],
    rel_to_ns: &std::collections::BTreeMap<String, String>,
    scope: &ScopeFilter,
) -> Vec<super::model::DiagnosticView> {
    let mut out = Vec::new();
    for (rel, d) in diagnostics {
        if !super::extract_scope::diag_in_scope(rel, d, rel_to_ns, diag_catalog, resolved, scope) {
            continue;
        }
        let diag_ns = rel_to_ns.get(rel).map(String::as_str);
        let eff_v = diag_ns.map_or(scope.viewer_ns.as_deref(), |dns| {
            scope.effective_viewer_for(dns, None)
        });
        let lc = diag_ns
            .and_then(|ns| diag_catalog.files.get(ns))
            .map_or(crate::diag::LineCol { line: 1, col: 1 }, |cf| {
                cf.source_map.line_col(d.span.start)
            });
        out.push(super::model::DiagnosticView {
            rel_path: rel.clone(),
            severity: d.severity.to_string(),
            code: d.code.to_owned(),
            line: lc.line,
            col: lc.col,
            message: sanitize_diag_for_scope(&d.message, resolved, diag_ns, eff_v, scope),
        });
    }
    out
}
