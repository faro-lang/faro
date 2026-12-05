//! Namespace-visibility FQN checks and diagnostic/trace message sanitizers for `.faro` v0.2.

use crate::v02::check::e0_resolve::{ResolvedCatalog, SymbolKind};
use crate::v02::query::scoped::is_visible_to;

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

/// Redacts FQN tokens inside a diagnostic or trace message that are hidden from `viewer_ns`.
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
    let mut out = String::with_capacity(msg.len());
    let bytes = msg.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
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
            let tok = &msg[start..i];
            let trimmed = tok.trim_end_matches(['.', ':']);
            let suffix = &tok[trimmed.len()..];
            if trimmed.contains("::") && !is_fqn_visible_to(resolved, trimmed, Some(v_ns)) {
                out.push_str("<inaccessible>");
                out.push_str(suffix);
            } else if let Some(dns) = diag_ns
                && dns != v_ns
                && !trimmed.contains("::")
                && let Some((base, rest)) = trimmed.split_once('.')
                && check_member_chain_visible(resolved, dns, base, rest, v_ns) == Some(false)
            {
                out.push_str("<inaccessible>");
                out.push_str(suffix);
            } else {
                out.push_str(tok);
            }
        } else {
            let ch = msg[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}
