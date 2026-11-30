//! Namespace-visibility FQN checks and diagnostic/trace message sanitizers.

use crate::check::e0_resolve::{ResolvedCatalog, SymbolKind};
use crate::query::is_visible_to;

fn check_member_chain_visible(
    resolved: &ResolvedCatalog,
    ns: &str,
    base_item: &str,
    member_chain: &str,
    v_ns: &str,
) -> Option<bool> {
    let first_member = member_chain.split('.').next().unwrap_or(member_chain);
    if let Some(ps) = resolved
        .ports
        .get(ns)
        .and_then(|cm| cm.get(base_item))
        .and_then(|pm| pm.get(first_member))
    {
        return Some(is_visible_to(&ps.vis, ns, v_ns));
    }
    if let Some((_, mc_vis)) = resolved.machines.get(ns).and_then(|mm| mm.get(base_item)) {
        return Some(is_visible_to(mc_vis, ns, v_ns));
    }
    if let Some((owning_comp, mc_vis)) = resolved
        .machines
        .get(ns)
        .and_then(|mm| mm.get(first_member))
        && owning_comp == base_item
    {
        return Some(is_visible_to(mc_vis, ns, v_ns));
    }
    if resolved
        .symbols
        .get(ns)
        .and_then(|sm| sm.get(base_item))
        .is_some_and(|s| s.kind == SymbolKind::Component)
    {
        return Some(ns == v_ns);
    }
    resolved
        .item_visibility(ns, base_item)
        .map(|vis| is_visible_to(vis, ns, v_ns))
}

/// Returns `true` when `fqn` (and any member chain on it) is visible to `viewer_ns`.
pub fn is_fqn_visible_to(resolved: &ResolvedCatalog, fqn: &str, viewer_ns: Option<&str>) -> bool {
    let Some(v_ns) = viewer_ns else {
        return true;
    };
    if fqn.starts_with("std::") || resolved.symbols.contains_key(fqn) {
        return true;
    }
    let Some((def_ns, rest)) = fqn.rsplit_once("::") else {
        return true;
    };
    if let Some((base_item, member_chain)) = rest.split_once('.') {
        if let Some(vis_ok) =
            check_member_chain_visible(resolved, def_ns, base_item, member_chain, v_ns)
        {
            return vis_ok;
        }
    } else if let Some(vis) = resolved.item_visibility(def_ns, rest) {
        return is_visible_to(vis, def_ns, v_ns);
    }

    let segs: Vec<&str> = fqn.split("::").collect();
    for split in (1..segs.len()).rev() {
        let cand_ns = segs[..split].join("::");
        let cand_item = segs[split..].join("::");
        if let Some((base_item, member_chain)) = cand_item.split_once('.') {
            if let Some(vis_ok) =
                check_member_chain_visible(resolved, &cand_ns, base_item, member_chain, v_ns)
            {
                return vis_ok;
            }
        } else if let Some(vis) = resolved.item_visibility(&cand_ns, &cand_item) {
            return is_visible_to(vis, &cand_ns, v_ns);
        }
    }
    def_ns == v_ns
}

fn is_unqualified_token_visible(
    resolved: &ResolvedCatalog,
    diag_ns: &str,
    tok: &str,
    viewer_ns: &str,
) -> bool {
    if diag_ns == viewer_ns {
        if let Some((comp_or_alias, member)) = tok.split_once('.') {
            if let Some(aliased_ns) = resolved
                .ns_aliases
                .get(viewer_ns)
                .and_then(|m| m.get(comp_or_alias))
            {
                return is_fqn_visible_to(
                    resolved,
                    &format!("{aliased_ns}::{member}"),
                    Some(viewer_ns),
                );
            }
            if let Some(vis_ok) =
                check_member_chain_visible(resolved, viewer_ns, comp_or_alias, member, viewer_ns)
            {
                return vis_ok;
            }
            let mut any_foreign_hidden = false;
            for fns in resolved.symbols.keys() {
                if fns == viewer_ns {
                    continue;
                }
                if check_member_chain_visible(resolved, fns, comp_or_alias, member, viewer_ns)
                    == Some(false)
                {
                    any_foreign_hidden = true;
                }
            }
            return !any_foreign_hidden;
        }
        if resolved.item_visibility(viewer_ns, tok).is_some()
            || resolved
                .machines
                .get(viewer_ns)
                .is_some_and(|m| m.contains_key(tok))
        {
            return true;
        }
        let mut any_foreign_hidden = false;
        for fns in resolved.symbols.keys() {
            if fns == viewer_ns {
                continue;
            }
            if resolved
                .item_visibility(fns, tok)
                .is_some_and(|vis| !is_visible_to(vis, fns, viewer_ns))
                || resolved
                    .machines
                    .get(fns)
                    .and_then(|m| m.get(tok))
                    .is_some_and(|(_, mc_vis)| !is_visible_to(mc_vis, fns, viewer_ns))
            {
                any_foreign_hidden = true;
            }
        }
        return !any_foreign_hidden;
    }
    if let Some((comp_or_alias, member)) = tok.split_once('.') {
        if let Some(aliased_ns) = resolved
            .ns_aliases
            .get(diag_ns)
            .and_then(|m| m.get(comp_or_alias))
        {
            let alias_vis_ok = resolved
                .symbols
                .get(diag_ns)
                .and_then(|m| m.get(comp_or_alias))
                .is_some_and(|sym| is_visible_to(&sym.vis, diag_ns, viewer_ns));
            return alias_vis_ok
                && is_fqn_visible_to(
                    resolved,
                    &format!("{aliased_ns}::{member}"),
                    Some(viewer_ns),
                );
        }
        return check_member_chain_visible(resolved, diag_ns, comp_or_alias, member, viewer_ns)
            .unwrap_or(false);
    }
    resolved
        .item_visibility(diag_ns, tok)
        .is_some_and(|vis| is_visible_to(vis, diag_ns, viewer_ns))
}

fn is_faro_expr_keyword(tok: &str) -> bool {
    matches!(
        tok,
        "and"
            | "or"
            | "not"
            | "true"
            | "false"
            | "in"
            | "Some"
            | "None"
            | "req"
            | "out"
            | "self"
            | "always"
            | "eventually"
            | "never"
            | "Unit"
            | "Bool"
            | "Int"
            | "Text"
            | "Bytes"
            | "assumes"
    )
}

#[allow(clippy::too_many_arguments)]
fn sanitize_plain_segment(
    seg: &str,
    resolved: &ResolvedCatalog,
    diag_ns: Option<&str>,
    v_ns: &str,
    in_backticks: bool,
    subject_redacted: bool,
    after_backtick: bool,
) -> String {
    let mut out = String::with_capacity(seg.len());
    let mut idx = 0usize;
    let bytes = seg.as_bytes();
    let cross_ns = diag_ns != Some(v_ns);
    while idx < bytes.len() {
        let ch = seg[idx..].chars().next().unwrap_or('\0');
        if cross_ns
            && ch == '.'
            && (subject_redacted || (idx == 0 && after_backtick))
            && seg[idx + 1..]
                .chars()
                .next()
                .is_some_and(|nx| nx.is_ascii_alphabetic() || nx == '_')
        {
            idx += 1;
            while idx < bytes.len() {
                let c = seg[idx..].chars().next().unwrap_or('\0');
                if c.is_ascii_alphanumeric() || matches!(c, '_' | '.') {
                    idx += c.len_utf8();
                } else {
                    break;
                }
            }
            out.push_str(".<inaccessible>");
            continue;
        }
        if cross_ns
            && ch == '\''
            && (idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric())
            && let Some(rel_end) = seg[idx + 1..].find('\'')
        {
            let tag_inner = &seg[idx + 1..idx + 1 + rel_end];
            if !tag_inner.is_empty()
                && tag_inner
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':'))
            {
                out.push_str("'<inaccessible>'");
                idx += rel_end + 2;
                continue;
            }
        }
        let is_tok_start = ch.is_ascii_alphabetic() || ch == '_';
        if !is_tok_start {
            out.push(ch);
            idx += ch.len_utf8();
            continue;
        }
        let start = idx;
        while idx < bytes.len() {
            let c = seg[idx..].chars().next().unwrap_or('\0');
            if c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.' | '#') {
                idx += c.len_utf8();
            } else {
                break;
            }
        }
        let raw_tok = &seg[start..idx];
        let trimmed = raw_tok.trim_end_matches([':', '.', '#']);
        let trailing = &raw_tok[trimmed.len()..];
        let visible = if trimmed.contains("::") {
            is_fqn_visible_to(resolved, trimmed, Some(v_ns))
        } else if let Some((first_seg, rest_member)) = trimmed.split_once('.') {
            if first_seg == "obligation" {
                diag_ns.is_some_and(|d_ns| {
                    is_unqualified_token_visible(resolved, d_ns, rest_member, v_ns)
                })
            } else if matches!(first_seg, "req" | "in" | "out") {
                !(cross_ns && (in_backticks || subject_redacted))
            } else {
                diag_ns
                    .is_some_and(|d_ns| is_unqualified_token_visible(resolved, d_ns, trimmed, v_ns))
            }
        } else if in_backticks && cross_ns && !is_faro_expr_keyword(trimmed) {
            diag_ns.is_some_and(|d_ns| is_unqualified_token_visible(resolved, d_ns, trimmed, v_ns))
        } else {
            true
        };
        if visible {
            out.push_str(trimmed);
        } else {
            out.push_str("<inaccessible>");
        }
        out.push_str(trailing);
    }
    out
}

/// Redacts any symbol, member, parameter, or tag in `msg` not visible to `viewer_ns`.
pub fn sanitize_message_for_viewer(
    msg: &str,
    resolved: &ResolvedCatalog,
    diag_ns: Option<&str>,
    viewer_ns: Option<&str>,
) -> String {
    let Some(v_ns) = viewer_ns else {
        return msg.to_owned();
    };
    let mut rest = msg;
    let cross_on_invoke_port = rest
        .strip_prefix("on invoke contract mismatch on `")
        .and_then(|tail| tail.split_once('`'))
        .and_then(|(fqn, _)| fqn.rsplit_once("::"))
        .is_some_and(|(pns, _)| pns != v_ns);
    if diag_ns != Some(v_ns) || cross_on_invoke_port {
        if let Some((head, _)) = rest.split_once(" (core: ") {
            rest = head;
        }
        if let Some((head, _)) = rest.split_once(": violated at [") {
            rest = head;
        }
    }
    let mut out = String::with_capacity(rest.len());
    if let Some((prefix, tail)) = rest.split_once(": ")
        && prefix.contains("::")
        && !prefix.contains(' ')
    {
        if is_fqn_visible_to(resolved, prefix, viewer_ns) {
            out.push_str(prefix);
        } else {
            out.push_str("<inaccessible>");
        }
        out.push_str(": ");
        rest = tail;
    }
    let mut had_closing_backtick = false;
    while let Some(start) = rest.find('`') {
        let before = &rest[..start];
        let is_attr_key = before.ends_with("attribute ");
        let subj_red = out.contains("<inaccessible>");
        out.push_str(&sanitize_plain_segment(
            before,
            resolved,
            diag_ns,
            v_ns,
            false,
            subj_red,
            had_closing_backtick,
        ));
        out.push('`');
        let after = &rest[start + 1..];
        let Some(end) = after.find('`') else {
            let subj_red = out.contains("<inaccessible>");
            out.push_str(&sanitize_plain_segment(
                after, resolved, diag_ns, v_ns, false, subj_red, false,
            ));
            return out;
        };
        let tok = &after[..end];
        if is_attr_key && !tok.contains("::") && !tok.contains('.') && !tok.contains(' ') {
            out.push_str(tok);
        } else if tok.contains(' ') {
            let subj_red = out.contains("<inaccessible>");
            out.push_str(&sanitize_plain_segment(
                tok, resolved, diag_ns, v_ns, true, subj_red, false,
            ));
        } else if tok.starts_with('.') {
            if diag_ns == Some(v_ns) {
                out.push_str(tok);
            } else {
                out.push_str("<inaccessible>");
            }
        } else {
            let visible = if tok.contains("::") {
                is_fqn_visible_to(resolved, tok, viewer_ns)
            } else {
                diag_ns.is_some_and(|d_ns| is_unqualified_token_visible(resolved, d_ns, tok, v_ns))
            };
            if visible {
                out.push_str(tok);
            } else {
                out.push_str("<inaccessible>");
            }
        }
        out.push('`');
        had_closing_backtick = true;
        rest = &after[end + 1..];
    }
    let subj_red = out.contains("<inaccessible>");
    out.push_str(&sanitize_plain_segment(
        rest,
        resolved,
        diag_ns,
        v_ns,
        false,
        subj_red,
        had_closing_backtick,
    ));
    out
}
