//! Target namespace/item resolution, foreign visibility checks, and candidate suggestion helpers.

use std::collections::BTreeSet;

use crate::catalog::Catalog;
use crate::check::e0_resolve::{ResolvedCatalog, resolve_catalog};
use crate::diag::Span;
use crate::query::nearest_candidates;
use crate::syntax::ast::{CompMemberKind, File, Ref, TopEntry, TopEntryKind, Visibility};

use super::{PatchError, is_raw_top_macro};

#[allow(clippy::too_many_lines)]
pub(super) fn resolve_patch_item_in_ns(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    start_ns: &str,
    item: &str,
    first_field: Option<&str>,
    default_ns: Option<&str>,
) -> crate::query::ScopedLookup<(String, String)> {
    let members_ok = |dest_ns: &str,
                      dest_name: &str,
                      req_viewers: &[String],
                      via_cross_ns: bool|
     -> bool {
        req_viewers.iter().all(|h| {
            h == dest_ns
                || check_foreign_member_visible(
                    catalog,
                    resolved,
                    dest_ns,
                    dest_name,
                    first_field,
                    h,
                )
        }) && default_ns.map_or_else(
            || {
                !via_cross_ns
                    || check_foreign_member_pub(catalog, resolved, dest_ns, dest_name, first_field)
            },
            |v| {
                v == dest_ns
                    || check_foreign_member_visible(
                        catalog,
                        resolved,
                        dest_ns,
                        dest_name,
                        first_field,
                        v,
                    )
            },
        )
    };

    match crate::query::resolve_in_ns_scoped(resolved, start_ns, item, default_ns) {
        crate::query::ScopedSymbolHit::Item {
            def_ns,
            def_name,
            req_viewers,
            via_cross_ns,
            ..
        } => {
            if !catalog.files.contains_key(&def_ns)
                || !members_ok(&def_ns, &def_name, &req_viewers, via_cross_ns)
            {
                return crate::query::ScopedLookup::Denied;
            }
            crate::query::ScopedLookup::Found((def_ns, def_name))
        }
        crate::query::ScopedSymbolHit::MacroChild {
            def_ns,
            def_name,
            tail,
            req_viewers,
        } => {
            let child_name = format!("{def_name}::{tail}");
            if catalog.files.contains_key(&def_ns)
                && members_ok(&def_ns, &child_name, &req_viewers, true)
            {
                crate::query::ScopedLookup::Found((def_ns, child_name))
            } else {
                crate::query::ScopedLookup::Denied
            }
        }
        crate::query::ScopedSymbolHit::Namespace { .. }
        | crate::query::ScopedSymbolHit::Inaccessible => crate::query::ScopedLookup::Denied,
        crate::query::ScopedSymbolHit::PeeledUnbound {
            eff_ns,
            eff_item,
            hops,
        } => {
            if let Some(cf_eff) = catalog.files.get(&eff_ns) {
                let mac_head = eff_item
                    .split_once("::")
                    .map_or(eff_item.as_str(), |(h, _)| h);
                if let Some(mac_vis) = find_top_macro_vis(&cf_eff.file, mac_head) {
                    return if crate::query::all_viewers_visible(
                        &mac_vis, &eff_ns, &hops, default_ns, true,
                    ) {
                        crate::query::ScopedLookup::Found((eff_ns, eff_item))
                    } else {
                        crate::query::ScopedLookup::Denied
                    };
                }
                match follow_pub_macro_reexport(catalog, &eff_ns, &eff_item, default_ns, false) {
                    crate::query::ScopedLookup::Found((def_ns, def_name)) => {
                        return if hops.iter().all(|h| {
                            matches!(
                                follow_pub_macro_reexport(
                                    catalog,
                                    &eff_ns,
                                    &eff_item,
                                    Some(h),
                                    false,
                                ),
                                crate::query::ScopedLookup::Found(_)
                            )
                        }) {
                            crate::query::ScopedLookup::Found((def_ns, def_name))
                        } else {
                            crate::query::ScopedLookup::Denied
                        };
                    }
                    crate::query::ScopedLookup::Denied => {
                        return crate::query::ScopedLookup::Denied;
                    }
                    crate::query::ScopedLookup::NotBound => {}
                }
            }
            crate::query::ScopedLookup::NotBound
        }
        crate::query::ScopedSymbolHit::NotBound => {
            if let Some(cf) = catalog.files.get(start_ns) {
                let mac_head = item.split_once("::").map_or(item, |(h, _)| h);
                if let Some(mac_vis) = find_top_macro_vis(&cf.file, mac_head) {
                    return if default_ns
                        .is_none_or(|v| crate::query::is_visible_to(&mac_vis, start_ns, v))
                    {
                        crate::query::ScopedLookup::Found((start_ns.to_owned(), item.to_owned()))
                    } else {
                        crate::query::ScopedLookup::Denied
                    };
                }
                return follow_pub_macro_reexport(catalog, start_ns, item, default_ns, true);
            }
            crate::query::ScopedLookup::NotBound
        }
    }
}

pub(super) fn find_top_macro_vis(file: &File, macro_name: &str) -> Option<Visibility> {
    for entry in &file.entries {
        if let TopEntryKind::Macro(m) = &entry.kind
            && m.name == macro_name
        {
            return Some(entry.vis.clone().unwrap_or(Visibility::Internal));
        }
    }
    None
}

pub(super) fn follow_pub_macro_reexport(
    catalog: &Catalog,
    cand_ns: &str,
    item: &str,
    default_ns: Option<&str>,
    allow_local_private: bool,
) -> crate::query::ScopedLookup<(String, String)> {
    let (initial_head, tail_opt) = item
        .split_once("::")
        .map_or((item, None), |(h, t)| (h, Some(t)));
    let mut cur_ns = cand_ns.to_owned();
    let mut cur_head = initial_head.to_owned();
    let mut visited = BTreeSet::new();
    let mut chain = Vec::new();
    let mut chain_ok = true;
    visited.insert(cur_ns.clone());
    chain.push(cur_ns.clone());

    for _ in 0..catalog.files.len().max(1) {
        let Some(cf) = catalog.files.get(&cur_ns) else {
            return crate::query::ScopedLookup::NotBound;
        };
        let prior_hops = &chain[..chain.len().saturating_sub(1)];
        let mut next_hop: Option<(String, String, bool)> = None;
        for entry in &cf.file.entries {
            let TopEntryKind::Import(imp) = &entry.kind else {
                continue;
            };
            let imp_ns = imp.path.segments.join("::");
            let Some(target_cf) = catalog.files.get(&imp_ns) else {
                continue;
            };
            let reexport_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            let hop_vis_ok = if prior_hops.is_empty()
                && allow_local_private
                && default_ns == Some(cur_ns.as_str())
            {
                true
            } else {
                reexport_vis != Visibility::Internal
                    && crate::query::all_viewers_visible(
                        &reexport_vis,
                        &cur_ns,
                        prior_hops,
                        default_ns,
                        true,
                    )
            };
            if let crate::syntax::ast::ImportTail::Group(items) = &imp.tail {
                for gi in items {
                    let exposed = gi.alias.as_deref().unwrap_or(gi.name.as_str());
                    if exposed != cur_head {
                        continue;
                    }
                    let step_ok = chain_ok && hop_vis_ok;
                    if let Some(m_vis) = find_top_macro_vis(&target_cf.file, &gi.name) {
                        let target_ok = crate::query::all_viewers_visible(
                            &m_vis, &imp_ns, &chain, default_ns, true,
                        );
                        if step_ok && target_ok {
                            let mapped = tail_opt.map_or_else(
                                || gi.name.clone(),
                                |tail| format!("{}::{tail}", gi.name),
                            );
                            return crate::query::ScopedLookup::Found((imp_ns, mapped));
                        }
                        return crate::query::ScopedLookup::Denied;
                    }
                    next_hop = Some((imp_ns.clone(), gi.name.clone(), step_ok));
                    break;
                }
            }
            if next_hop.is_some() {
                break;
            }
        }
        let Some((n_ns, n_head, step_ok)) = next_hop else {
            return crate::query::ScopedLookup::NotBound;
        };
        if !visited.insert(n_ns.clone()) {
            return crate::query::ScopedLookup::Denied;
        }
        chain_ok = step_ok;
        chain.push(n_ns.clone());
        cur_ns = n_ns;
        cur_head = n_head;
    }
    crate::query::ScopedLookup::Denied
}

pub(super) fn resolve_group_imported_macro(
    catalog: &Catalog,
    from_ns: &str,
    local_head: &str,
    tail_opt: Option<&str>,
) -> Option<(String, String)> {
    let cf = catalog.files.get(from_ns)?;
    let with_tail =
        |base: &str| tail_opt.map_or_else(|| base.to_owned(), |tail| format!("{base}::{tail}"));
    for entry in &cf.file.entries {
        let TopEntryKind::Import(imp) = &entry.kind else {
            continue;
        };
        let crate::syntax::ast::ImportTail::Group(items) = &imp.tail else {
            continue;
        };
        let imp_ns = imp.path.segments.join("::");
        for gi in items {
            let local = gi.alias.as_deref().unwrap_or(gi.name.as_str());
            if local != local_head {
                continue;
            }
            let Some(tcf) = catalog.files.get(&imp_ns) else {
                continue;
            };
            if let Some(m_vis) = find_top_macro_vis(&tcf.file, &gi.name) {
                return crate::query::is_visible_to(&m_vis, &imp_ns, from_ns)
                    .then(|| (imp_ns, with_tail(&gi.name)));
            }
            if let crate::query::ScopedLookup::Found((def_ns, def_name)) =
                follow_pub_macro_reexport(catalog, &imp_ns, &gi.name, Some(from_ns), false)
            {
                return Some((def_ns, with_tail(&def_name)));
            }
        }
    }
    None
}

pub(super) fn check_foreign_member_visible(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    dest_ns: &str,
    dest_name: &str,
    first_field: Option<&str>,
    viewer_ns: &str,
) -> bool {
    check_foreign_member_vis_opt(
        catalog,
        resolved,
        dest_ns,
        dest_name,
        first_field,
        Some(viewer_ns),
    )
}

pub(super) fn check_foreign_member_pub(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    dest_ns: &str,
    dest_name: &str,
    first_field: Option<&str>,
) -> bool {
    check_foreign_member_vis_opt(catalog, resolved, dest_ns, dest_name, first_field, None)
}

pub(super) fn check_foreign_member_vis_opt(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    dest_ns: &str,
    dest_name: &str,
    first_field: Option<&str>,
    viewer_ns: Option<&str>,
) -> bool {
    let Some(field) = first_field else {
        return true;
    };
    if let Some(ps) = resolved
        .ports
        .get(dest_ns)
        .and_then(|c| c.get(dest_name))
        .and_then(|p| p.get(field))
    {
        return viewer_ns.map_or(ps.vis == Visibility::Pub, |v| {
            crate::query::is_visible_to(&ps.vis, dest_ns, v)
        });
    }
    if let Some(cf) = catalog.files.get(dest_ns) {
        for entry in &cf.file.entries {
            if let TopEntryKind::Component(comp) = &entry.kind
                && comp.name == dest_name
            {
                let comp_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
                for m in &comp.members {
                    let matches_member = match &m.kind {
                        CompMemberKind::Machine(mc) => mc.name == field,
                        CompMemberKind::Macro(mac) => mac.name == field,
                        CompMemberKind::Port(_) => false,
                    };
                    if matches_member {
                        let mem_vis = m.vis.clone().unwrap_or(Visibility::Internal);
                        let eff = crate::query::narrower_vis(&comp_vis, &mem_vis, dest_ns);
                        return viewer_ns.map_or(eff == Visibility::Pub, |v| {
                            crate::query::is_visible_to(&eff, dest_ns, v)
                        });
                    }
                }
            }
        }
    }
    true
}

#[allow(clippy::too_many_lines)]
pub(super) fn resolve_target_ns_and_local(
    catalog: &Catalog,
    default_ns: Option<&str>,
    target: &Ref,
    follow_reexports: bool,
) -> Option<(String, String, Vec<String>)> {
    let segs = &target.field_path.path.segments;
    if segs.len() > 1 {
        // 1. Try longest matching namespace prefix (`App::Commerce::Checkout` + `payment`).
        let first_field = target.field_path.fields.first().map(String::as_str);
        let resolved_opt = follow_reexports.then(|| resolve_catalog(catalog));
        for split in (1..segs.len()).rev() {
            let candidate_ns = segs[..split].join("::");
            if catalog.files.contains_key(&candidate_ns) {
                let item = segs[split..].join("::");
                let Some(resolved) = resolved_opt.as_ref() else {
                    return Some((candidate_ns, item, target.field_path.fields.clone()));
                };
                match resolve_patch_item_in_ns(
                    catalog,
                    resolved,
                    &candidate_ns,
                    &item,
                    first_field,
                    default_ns,
                ) {
                    crate::query::ScopedLookup::Found((def_ns, def_name)) => {
                        return Some((def_ns, def_name, target.field_path.fields.clone()));
                    }
                    crate::query::ScopedLookup::Denied => return None,
                    crate::query::ScopedLookup::NotBound => {}
                }
            }
        }
        // 2. Try imported namespace aliases or namespace-relative macro children in `default_ns`
        //    (e.g. `Auth::oauth_service` in `Checkout`, or `RawTelemetry::Lifecycle` in `Events`).
        if let Some(ns) = default_ns
            && catalog.files.contains_key(ns)
        {
            let resolved = resolved_opt.unwrap_or_else(|| resolve_catalog(catalog));
            if resolved
                .ns_aliases
                .get(ns)
                .and_then(|m| m.get(&segs[0]))
                .is_some_and(|target_ns| catalog.files.contains_key(target_ns))
            {
                // Disallow `add` of new top-level items into a foreign namespace via an alias.
                if !follow_reexports {
                    return None;
                }
                let full_item = segs.join("::");
                return match resolve_patch_item_in_ns(
                    catalog,
                    &resolved,
                    ns,
                    &full_item,
                    first_field,
                    Some(ns),
                ) {
                    crate::query::ScopedLookup::Found((dest_ns, dest_name)) => {
                        Some((dest_ns, dest_name, target.field_path.fields.clone()))
                    }
                    crate::query::ScopedLookup::Denied | crate::query::ScopedLookup::NotBound => {
                        None
                    }
                };
            }
            if is_raw_top_macro(catalog, ns, &segs[0]) {
                return Some((
                    ns.to_owned(),
                    segs.join("::"),
                    target.field_path.fields.clone(),
                ));
            }
            if follow_reexports {
                let tail = segs[1..].join("::");
                if let Some((def_ns, def_name)) =
                    resolve_group_imported_macro(catalog, ns, &segs[0], Some(&tail))
                {
                    return Some((def_ns, def_name, target.field_path.fields.clone()));
                }
            }
        }
        if default_ns.is_none() {
            let macro_matches: Vec<&String> = catalog
                .files
                .keys()
                .filter(|ns| is_raw_top_macro(catalog, ns, &segs[0]))
                .collect();
            if macro_matches.len() == 1 {
                return Some((
                    macro_matches[0].clone(),
                    segs.join("::"),
                    target.field_path.fields.clone(),
                ));
            }
        }
        // Multi-segment `::` target whose prefix is neither a catalog namespace nor an imported alias.
        return None;
    }
    let single = segs.first()?.clone();
    if let Some(ns) = default_ns {
        let cf = catalog.files.get(ns)?;
        if follow_reexports && !file_declares_item_locally(&cf.file, &single) {
            let resolved = resolve_catalog(catalog);
            if let Some(sym) = resolved.symbols.get(ns).and_then(|t| t.get(&single))
                && sym.def_ns != ns
            {
                if sym.kind == crate::check::e0_resolve::SymbolKind::NamespaceAlias
                    || !catalog.files.contains_key(&sym.def_ns)
                {
                    return None;
                }
                let def_visible = resolved
                    .item_visibility(&sym.def_ns, &sym.def_name)
                    .is_some_and(|dv| crate::query::is_visible_to(dv, &sym.def_ns, ns));
                if !def_visible {
                    return None;
                }
                let first_field = target.field_path.fields.first().map(String::as_str);
                if !check_foreign_member_visible(
                    catalog,
                    &resolved,
                    &sym.def_ns,
                    &sym.def_name,
                    first_field,
                    ns,
                ) {
                    return None;
                }
                return Some((
                    sym.def_ns.clone(),
                    sym.def_name.clone(),
                    target.field_path.fields.clone(),
                ));
            }
            // Also resolve group-imported raw top-level `Macro` callsites (including pub re-export facades).
            if let Some((def_ns, def_name)) =
                resolve_group_imported_macro(catalog, ns, &single, None)
            {
                return Some((def_ns, def_name, target.field_path.fields.clone()));
            }
        }
        return Some((ns.to_owned(), single, target.field_path.fields.clone()));
    }
    // Search all namespaces for an unambiguous match on the locally declared item name.
    let mut hits = Vec::new();
    for (ns, cf) in &catalog.files {
        if file_declares_item_locally(&cf.file, &single) {
            hits.push(ns.clone());
        }
    }
    if hits.len() == 1 {
        return Some((hits.remove(0), single, target.field_path.fields.clone()));
    }
    // Fallback to the sole namespace in single-file catalogs.
    if catalog.files.len() == 1
        && let Some(only_ns) = catalog.files.keys().next()
    {
        return Some((only_ns.clone(), single, target.field_path.fields.clone()));
    }
    None
}

pub(super) fn file_declares_top_level(file: &File, name: &str) -> bool {
    file.entries.iter().any(|e| match &e.kind {
        TopEntryKind::Datastore(d) => d.name == name,
        TopEntryKind::Schema(s) => s.name == name,
        TopEntryKind::Type(t) => t.name == name,
        TopEntryKind::SpecFn(s) => s.name == name,
        TopEntryKind::Lock(d) | TopEntryKind::Obligation(d) | TopEntryKind::Source(d) => {
            d.name == name
        }
        TopEntryKind::Invariant(i) => i.name == name,
        TopEntryKind::Flow(f) => f.name == name,
        TopEntryKind::Macro(m) => m.name == name,
        TopEntryKind::Assumption(a) => a.name == name,
        TopEntryKind::Assumptions(list) => list.iter().any(|a| a.name == name),
        TopEntryKind::Component(c) => c.name == name,
        TopEntryKind::Use(_) | TopEntryKind::Import(_) => false,
    })
}

pub(super) fn file_has_top_level_name(file: &File, name: &str) -> bool {
    file_declares_item_locally(file, name)
        || file.entries.iter().any(|e| match &e.kind {
            TopEntryKind::Import(imp) => match &imp.tail {
                crate::syntax::ast::ImportTail::Plain => {
                    imp.path.segments.last().map(String::as_str) == Some(name)
                }
                crate::syntax::ast::ImportTail::Alias(alias) => alias == name,
                crate::syntax::ast::ImportTail::Group(items) => items
                    .iter()
                    .any(|it| it.alias.as_deref().unwrap_or(it.name.as_str()) == name),
            },
            _ => false,
        })
}

pub(super) fn file_declares_item_locally(file: &File, name: &str) -> bool {
    file_declares_top_level(file, name)
        || file.entries.iter().any(|e| {
            matches!(&e.kind, TopEntryKind::Component(c) if c.members.iter().any(|m| match &m.kind {
                CompMemberKind::Machine(mc) => mc.name == name,
                CompMemberKind::Port(_) => false,
                CompMemberKind::Macro(mac) => mac.name == name,
            }))
        })
}

pub(super) fn encode_faro_str_lit(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(super) fn collect_all_ids(catalog: &Catalog, default_ns: Option<&str>) -> Vec<String> {
    let mut ids = Vec::new();
    for (ns, cf) in &catalog.files {
        let vis_ok = |vis: &Visibility| {
            default_ns.is_none_or(|from_ns| crate::query::is_visible_to(vis, ns, from_ns))
        };
        for e in &cf.file.entries {
            let entry_vis = e.vis.clone().unwrap_or(Visibility::Internal);
            match &e.kind {
                TopEntryKind::Component(c) => {
                    if vis_ok(&entry_vis) {
                        ids.push(format!("{ns}::{}", c.name));
                    }
                    for m in &c.members {
                        let mem_vis = crate::query::narrower_vis(
                            &entry_vis,
                            &m.vis.clone().unwrap_or(Visibility::Internal),
                            ns,
                        );
                        if !vis_ok(&mem_vis) {
                            continue;
                        }
                        match &m.kind {
                            CompMemberKind::Port(p) => {
                                ids.push(format!("{ns}::{}.{}", c.name, p.name));
                            }
                            CompMemberKind::Machine(mc) => ids.push(format!("{ns}::{}", mc.name)),
                            CompMemberKind::Macro(mac) => ids.push(format!("{ns}::{}", mac.name)),
                        }
                    }
                }
                TopEntryKind::Assumptions(list) => {
                    for a in list {
                        let a_vis = a.vis.clone().unwrap_or_else(|| entry_vis.clone());
                        if vis_ok(&a_vis) {
                            ids.push(format!("{ns}::{}", a.name));
                        }
                    }
                }
                _ if !vis_ok(&entry_vis) => {}
                TopEntryKind::Flow(f) => ids.push(format!("{ns}::{}", f.name)),
                TopEntryKind::Schema(s) => ids.push(format!("{ns}::{}", s.name)),
                TopEntryKind::Type(t) => ids.push(format!("{ns}::{}", t.name)),
                TopEntryKind::SpecFn(s) => ids.push(format!("{ns}::{}", s.name)),
                TopEntryKind::Invariant(i) => ids.push(format!("{ns}::{}", i.name)),
                TopEntryKind::Lock(d) | TopEntryKind::Obligation(d) | TopEntryKind::Source(d) => {
                    ids.push(format!("{ns}::{}", d.name));
                }
                TopEntryKind::Datastore(d) => ids.push(format!("{ns}::{}", d.name)),
                TopEntryKind::Macro(m) => ids.push(format!("{ns}::{}", m.name)),
                TopEntryKind::Assumption(a) => ids.push(format!("{ns}::{}", a.name)),
                _ => {}
            }
        }
    }
    ids
}

pub(super) fn unknown_id_err(
    catalog: &Catalog,
    default_ns: Option<&str>,
    op_index: usize,
    target: &str,
) -> PatchError {
    let all = collect_all_ids(catalog, default_ns);
    let nearest = nearest_candidates(target, all.iter().map(String::as_str), 3);
    PatchError {
        code: "E_UNKNOWN_ID",
        op_index,
        target: target.to_owned(),
        message: format!("unknown patch target `{target}`"),
        callsite: None,
        nearest,
    }
}

pub(super) fn format_ref(r: &Ref) -> String {
    let mut out = r.field_path.path.segments.join("::");
    for f in &r.field_path.fields {
        out.push('.');
        out.push_str(f);
    }
    out
}

pub(super) const fn make_top_entry(vis: Visibility, kind: TopEntryKind) -> TopEntry {
    TopEntry {
        comments: Vec::new(),
        attrs: Vec::new(),
        vis: Some(vis),
        kind,
        span: Span::new(0, 0),
    }
}
