//! Target namespace/item resolution, foreign visibility checks, and candidate suggestion helpers
//! for `v0.2` `patch`.

use faro_syntax::diag::Span;
use faro_syntax::v02::ast::{
    AttrItem, CompMemberKind, FieldPath, File, ImportTail, MacroAttr, TopEntry, TopEntryKind,
    Visibility,
};

use crate::v02::catalog::Catalog;
use crate::v02::check::e0_resolve::{ResolvedCatalog, SymbolKind, resolve_catalog};
use crate::v02::query::nearest_candidates;
use crate::v02::query::scoped::{
    ScopedLookup, ScopedSymbolHit, all_viewers_visible, is_visible_to, narrower_vis,
    resolve_in_ns_scoped,
};

use super::{PatchError, is_raw_top_macro};

#[allow(clippy::too_many_lines)]
pub(super) fn resolve_patch_item_in_ns(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    start_ns: &str,
    item: &str,
    first_field: Option<&str>,
    default_ns: Option<&str>,
) -> ScopedLookup<(String, String)> {
    let members_ok =
        |dest_ns: &str, dest_name: &str, req_viewers: &[String], via_cross_ns: bool| -> bool {
            req_viewers.iter().all(|h| {
                h == dest_ns
                    || check_foreign_member_visible(
                        catalog,
                        resolved,
                        dest_ns,
                        dest_name,
                        first_field,
                        Some(h),
                    )
            }) && default_ns.map_or_else(
                || {
                    !via_cross_ns
                        || check_foreign_member_visible(
                            catalog,
                            resolved,
                            dest_ns,
                            dest_name,
                            first_field,
                            None,
                        )
                },
                |v| {
                    v == dest_ns
                        || check_foreign_member_visible(
                            catalog,
                            resolved,
                            dest_ns,
                            dest_name,
                            first_field,
                            Some(v),
                        )
                },
            )
        };

    match resolve_in_ns_scoped(resolved, start_ns, item, default_ns) {
        ScopedSymbolHit::Item {
            def_ns,
            def_name,
            req_viewers,
            via_cross_ns,
            ..
        } => {
            if !catalog.files.contains_key(&def_ns)
                || !members_ok(&def_ns, &def_name, &req_viewers, via_cross_ns)
            {
                return ScopedLookup::Denied;
            }
            ScopedLookup::Found((def_ns, def_name))
        }
        ScopedSymbolHit::MacroChild {
            def_ns,
            def_name,
            tail,
            req_viewers,
        } => {
            let child_name = format!("{def_name}::{tail}");
            if catalog.files.contains_key(&def_ns)
                && members_ok(&def_ns, &child_name, &req_viewers, true)
            {
                ScopedLookup::Found((def_ns, child_name))
            } else {
                ScopedLookup::Denied
            }
        }
        ScopedSymbolHit::Namespace { .. } | ScopedSymbolHit::Inaccessible => ScopedLookup::Denied,
        ScopedSymbolHit::PeeledUnbound {
            eff_ns,
            eff_item,
            hops,
        } => {
            if let Some(cf_eff) = catalog.files.get(&eff_ns) {
                let mac_head = eff_item
                    .split_once("::")
                    .map_or(eff_item.as_str(), |(h, _)| h);
                if let Some(mac_vis) = find_top_macro_vis(&cf_eff.file, mac_head) {
                    return if all_viewers_visible(&mac_vis, &eff_ns, &hops, default_ns, true) {
                        ScopedLookup::Found((eff_ns, eff_item))
                    } else {
                        ScopedLookup::Denied
                    };
                }
            }
            ScopedLookup::NotBound
        }
        ScopedSymbolHit::NotBound => {
            if let Some(cf) = catalog.files.get(start_ns) {
                let mac_head = item.split_once("::").map_or(item, |(h, _)| h);
                if let Some(mac_vis) = find_top_macro_vis(&cf.file, mac_head) {
                    return if default_ns.is_none_or(|v| is_visible_to(&mac_vis, start_ns, v)) {
                        ScopedLookup::Found((start_ns.to_owned(), item.to_owned()))
                    } else {
                        ScopedLookup::Denied
                    };
                }
            }
            ScopedLookup::NotBound
        }
    }
}

fn find_top_macro_vis(file: &File, macro_name: &str) -> Option<Visibility> {
    for entry in &file.entries {
        if let TopEntryKind::Macro(m) = &entry.kind
            && m.name == macro_name
        {
            return Some(entry.vis.clone().unwrap_or(Visibility::Internal));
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
            is_visible_to(&ps.vis, dest_ns, v)
        });
    }
    let schema_key = format!("{dest_name}.{field}");
    if let Some(ss) = resolved
        .schemas
        .get(dest_ns)
        .and_then(|s| s.get(&schema_key))
    {
        return viewer_ns.map_or(ss.effective_vis == Visibility::Pub, |v| {
            is_visible_to(&ss.effective_vis, dest_ns, v)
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
                        let eff = narrower_vis(&comp_vis, &mem_vis, dest_ns);
                        return viewer_ns
                            .map_or(eff == Visibility::Pub, |v| is_visible_to(&eff, dest_ns, v));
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
    target: &FieldPath,
    follow_reexports: bool,
) -> Option<(String, String, Vec<String>)> {
    let segs = &target.path.segments;
    if segs.len() > 1 {
        let first_field = target.fields.first().map(String::as_str);
        let resolved_opt = follow_reexports.then(|| resolve_catalog(catalog));
        for split in (1..segs.len()).rev() {
            let candidate_ns = segs[..split].join("::");
            if catalog.files.contains_key(&candidate_ns) {
                let item = segs[split..].join("::");
                let Some(resolved) = resolved_opt.as_ref() else {
                    return Some((candidate_ns, item, target.fields.clone()));
                };
                match resolve_patch_item_in_ns(
                    catalog,
                    resolved,
                    &candidate_ns,
                    &item,
                    first_field,
                    default_ns,
                ) {
                    ScopedLookup::Found((def_ns, def_name)) => {
                        return Some((def_ns, def_name, target.fields.clone()));
                    }
                    ScopedLookup::Denied => return None,
                    ScopedLookup::NotBound => {}
                }
            }
        }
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
                    ScopedLookup::Found((dest_ns, dest_name)) => {
                        Some((dest_ns, dest_name, target.fields.clone()))
                    }
                    ScopedLookup::Denied | ScopedLookup::NotBound => None,
                };
            }
            if is_raw_top_macro(catalog, ns, &segs[0]) {
                return Some((ns.to_owned(), segs.join("::"), target.fields.clone()));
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
                    target.fields.clone(),
                ));
            }
        }
        return None;
    }

    let single = segs.first()?.clone();
    if let Some(ns) = default_ns {
        let cf = catalog.files.get(ns)?;
        if follow_reexports && !file_declares_top_level(&cf.file, &single) {
            let resolved = resolve_catalog(catalog);
            if let Some(sym) = resolved.symbols.get(ns).and_then(|t| t.get(&single))
                && sym.def_ns != ns
            {
                if sym.kind == SymbolKind::NamespaceAlias
                    || !catalog.files.contains_key(&sym.def_ns)
                {
                    return None;
                }
                let def_visible = resolved
                    .item_visibility(&sym.def_ns, &sym.def_name)
                    .is_some_and(|dv| is_visible_to(dv, &sym.def_ns, ns));
                if !def_visible {
                    return None;
                }
                let first_field = target.fields.first().map(String::as_str);
                if !check_foreign_member_visible(
                    catalog,
                    &resolved,
                    &sym.def_ns,
                    &sym.def_name,
                    first_field,
                    Some(ns),
                ) {
                    return None;
                }
                return Some((
                    sym.def_ns.clone(),
                    sym.def_name.clone(),
                    target.fields.clone(),
                ));
            }
        }
        return Some((ns.to_owned(), single, target.fields.clone()));
    }

    let mut hits = Vec::new();
    for (ns, cf) in &catalog.files {
        if file_declares_top_level(&cf.file, &single) {
            hits.push(ns.clone());
        }
    }
    if hits.len() == 1 {
        return Some((hits.remove(0), single, target.fields.clone()));
    }
    if catalog.files.len() == 1
        && let Some(only_ns) = catalog.files.keys().next()
    {
        return Some((only_ns.clone(), single, target.fields.clone()));
    }
    None
}

pub(super) fn file_declares_top_level(file: &File, name: &str) -> bool {
    file.entries.iter().any(|e| match &e.kind {
        TopEntryKind::Datastore(d) => d.name == name,
        TopEntryKind::Struct(s) => s.name == name,
        TopEntryKind::Type(t) => t.name == name,
        TopEntryKind::ExternFn(s) => s.name == name,
        TopEntryKind::Lock(d) | TopEntryKind::Obligation(d) | TopEntryKind::Source(d) => {
            d.name == name
        }
        TopEntryKind::Invariant(i) => i.name == name,
        TopEntryKind::Machine(m) => m.name == name,
        TopEntryKind::Flow(f) => f.name == name,
        TopEntryKind::Macro(m) => m.name == name,
        TopEntryKind::Relaxations(rel) => rel.entries.iter().any(|a| a.name == name),
        TopEntryKind::Component(c) => c.name == name,
        TopEntryKind::Use(_) | TopEntryKind::Import(_) => false,
    })
}

pub(super) fn file_has_top_level_name(file: &File, name: &str) -> bool {
    file_declares_top_level(file, name)
        || file.entries.iter().any(|e| match &e.kind {
            TopEntryKind::Import(imp) => match &imp.tail {
                ImportTail::Plain => imp.path.segments.last().map(String::as_str) == Some(name),
                ImportTail::Alias(alias) => alias == name,
                ImportTail::Group(items) => items
                    .iter()
                    .any(|it| it.alias.as_deref().unwrap_or(it.name.as_str()) == name),
            },
            _ => false,
        })
}

pub(super) fn collect_all_ids(catalog: &Catalog, default_ns: Option<&str>) -> Vec<String> {
    let mut ids = Vec::new();
    for (ns, cf) in &catalog.files {
        let vis_ok =
            |vis: &Visibility| default_ns.is_none_or(|from_ns| is_visible_to(vis, ns, from_ns));
        for e in &cf.file.entries {
            let entry_vis = e.vis.clone().unwrap_or(Visibility::Internal);
            match &e.kind {
                TopEntryKind::Component(c) => {
                    if vis_ok(&entry_vis) {
                        ids.push(format!("{ns}::{}", c.name));
                    }
                    for m in &c.members {
                        let mem_vis = narrower_vis(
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
                            CompMemberKind::Machine(mc) => {
                                ids.push(format!("{ns}::{}.{}", c.name, mc.name));
                            }
                            CompMemberKind::Macro(mac) => {
                                ids.push(format!("{ns}::{}.{}", c.name, mac.name));
                            }
                        }
                    }
                }
                TopEntryKind::Datastore(ds) => {
                    if vis_ok(&entry_vis) {
                        ids.push(format!("{ns}::{}", ds.name));
                    }
                    for s in &ds.schemas {
                        let s_vis = narrower_vis(
                            &entry_vis,
                            &s.vis.clone().unwrap_or(Visibility::Internal),
                            ns,
                        );
                        if vis_ok(&s_vis) {
                            ids.push(format!("{ns}::{}.{}", ds.name, s.name));
                        }
                    }
                }
                TopEntryKind::Relaxations(rel) => {
                    for a in &rel.entries {
                        let a_vis = a.vis.clone().unwrap_or(Visibility::Internal);
                        if vis_ok(&a_vis) {
                            ids.push(format!("{ns}::{}", a.name));
                        }
                    }
                }
                _ if !vis_ok(&entry_vis) => {}
                TopEntryKind::Flow(f) => ids.push(format!("{ns}::{}", f.name)),
                TopEntryKind::Struct(s) => ids.push(format!("{ns}::{}", s.name)),
                TopEntryKind::Type(t) => ids.push(format!("{ns}::{}", t.name)),
                TopEntryKind::ExternFn(s) => ids.push(format!("{ns}::{}", s.name)),
                TopEntryKind::Invariant(i) => ids.push(format!("{ns}::{}", i.name)),
                TopEntryKind::Machine(m) => ids.push(format!("{ns}::{}", m.name)),
                TopEntryKind::Lock(d) | TopEntryKind::Obligation(d) | TopEntryKind::Source(d) => {
                    ids.push(format!("{ns}::{}", d.name));
                }
                TopEntryKind::Macro(m) => ids.push(format!("{ns}::{}", m.name)),
                TopEntryKind::Import(_) | TopEntryKind::Use(_) => {}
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

pub(super) fn format_fp(fp: &FieldPath) -> String {
    let mut out = fp.path.segments.join("::");
    for f in &fp.fields {
        out.push('.');
        out.push_str(f);
    }
    out
}

pub(super) const fn make_top_entry(
    macro_attrs: Vec<MacroAttr>,
    bracket_attrs: Vec<AttrItem>,
    vis: Option<Visibility>,
    kind: TopEntryKind,
) -> TopEntry {
    TopEntry {
        comments: Vec::new(),
        description: None,
        macro_attrs,
        bracket_attrs,
        vis,
        kind,
        span: Span::new(0, 0),
    }
}
