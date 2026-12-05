//! Namespace-visibility FQN checks and diagnostic/trace message sanitizers for `.faro` v0.2.

use crate::check::e0_resolve::{ResolvedCatalog, SymbolKind};
use crate::query::scoped::is_visible_to;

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
    let schema_key = format!("{base_item}.{first_member}");
    if let Some(ss) = resolved.schemas.get(ns).and_then(|sm| sm.get(&schema_key)) {
        return Some(is_visible_to(&ss.effective_vis, ns, v_ns));
    }
    let comp_mc_key = format!("{base_item}.{first_member}");
    if let Some(ms) = resolved
        .machines
        .get(ns)
        .and_then(|mm| mm.get(&comp_mc_key))
    {
        return Some(is_visible_to(&ms.effective_vis, ns, v_ns));
    }
    if let Some(ms) = resolved.machines.get(ns).and_then(|mm| mm.get(base_item)) {
        return Some(is_visible_to(&ms.effective_vis, ns, v_ns));
    }
    if let Some(mm) = resolved.machines.get(ns) {
        let mut matched_any = false;
        let mut any_hidden = false;
        for ms in mm.values() {
            if ms.name == base_item {
                matched_any = true;
                if !is_visible_to(&ms.effective_vis, ns, v_ns) {
                    any_hidden = true;
                }
            }
        }
        if matched_any {
            return Some(!any_hidden);
        }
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
#[must_use]
pub fn is_fqn_visible_to(resolved: &ResolvedCatalog, fqn: &str, viewer_ns: Option<&str>) -> bool {
    let Some(v_ns) = viewer_ns else {
        return true;
    };
    let fqn = fqn.strip_prefix("row_lock:").unwrap_or(fqn);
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

/// Redacts FQN tokens, bare cross-namespace backtick symbols, and `E3` state suffixes inside a
/// diagnostic or trace message that are hidden from `viewer_ns`.
#[must_use]
pub fn sanitize_message_for_viewer(
    msg: &str,
    resolved: &ResolvedCatalog,
    diag_ns: Option<&str>,
    viewer_ns: Option<&str>,
) -> String {
    let Some(v_ns) = viewer_ns else {
        return msg.to_owned();
    };
    let is_cross_ns = diag_ns != Some(v_ns);
    let filtered_same_ns: String;
    let base_msg = if is_cross_ns {
        let stripped = msg
            .split_once(": violated at [")
            .map_or(msg, |(head, _)| head);
        let stripped = stripped
            .split_once(": state [")
            .map_or(stripped, |(head, _)| head);
        stripped
            .split_once(" (core: ")
            .map_or(stripped, |(head, _)| head)
    } else if let Some((head, tail)) = msg.split_once(": state [")
        && let Some(inner) = tail.strip_suffix(']')
    {
        filtered_same_ns = filter_same_ns_state_suffix(head, inner, resolved, v_ns);
        filtered_same_ns.as_str()
    } else {
        msg
    };
    let flow_hidden = is_cross_ns
        && base_msg
            .split_once(": ")
            .map(|(head, _)| head)
            .is_some_and(|ffqn| {
                ffqn.contains("::") && !is_fqn_visible_to(resolved, ffqn, Some(v_ns))
            });

    let mut out = String::with_capacity(base_msg.len());
    let bytes = base_msg.as_bytes();
    let mut i = 0;
    let mut in_backtick = false;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            in_backtick = !in_backtick;
            out.push('`');
            i += 1;
            continue;
        }
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'_'
                    || bytes[i] == b':'
                    || bytes[i] == b'.')
            {
                i += 1;
            }
            let tok = &base_msg[start..i];
            let trimmed = tok.trim_end_matches(['.', ':']);
            let suffix = &tok[trimmed.len()..];
            let fqn_check = trimmed.strip_prefix("row_lock:").unwrap_or(trimmed);
            if (fqn_check.contains("::") && !is_fqn_visible_to(resolved, fqn_check, Some(v_ns)))
                || (flow_hidden && in_backtick && out.ends_with("at step `"))
            {
                out.push_str("<inaccessible>");
                out.push_str(suffix);
            } else if let Some(dns) = diag_ns
                && dns != v_ns
                && !trimmed.contains("::")
            {
                let hidden = if let Some((base, rest)) = trimmed.split_once('.') {
                    check_member_chain_visible(resolved, dns, base, rest, v_ns) == Some(false)
                } else if in_backtick {
                    resolved
                        .item_visibility(dns, trimmed)
                        .is_some_and(|vis| !is_visible_to(vis, dns, v_ns))
                } else {
                    false
                };
                if hidden {
                    out.push_str("<inaccessible>");
                    out.push_str(suffix);
                } else {
                    out.push_str(tok);
                }
            } else {
                out.push_str(tok);
            }
        } else {
            let ch = base_msg[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn filter_same_ns_state_suffix(
    head: &str,
    inner: &str,
    resolved: &ResolvedCatalog,
    v_ns: &str,
) -> String {
    let kept: Vec<&str> = inner
        .split(", ")
        .filter(|entry| {
            let m_name = entry.split('=').next().unwrap_or("").trim();
            let mut found_any = false;
            for (m_ns, tbl) in &resolved.machines {
                for ms in tbl.values() {
                    if ms.name == m_name {
                        found_any = true;
                        if !is_visible_to(&ms.effective_vis, m_ns, v_ns) {
                            return false;
                        }
                    }
                }
            }
            found_any
        })
        .collect();
    if kept.is_empty() {
        head.to_owned()
    } else {
        format!("{head}: state [{}]", kept.join(", "))
    }
}
