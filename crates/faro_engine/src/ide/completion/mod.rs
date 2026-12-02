//! Context-aware, visibility-enforced completion engine for `.faro` documents.

mod scan;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::catalog::Catalog;
use crate::check::CheckReport;
use crate::check::e0_resolve::SymbolKind;
use crate::diag::{Span, Utf16Position, Utf16Range};
use crate::expand::{LibraryAttrKind, library_signature};
use crate::fmt::{render_params, render_type_expr};
use crate::query::{ScopedSymbolHit, is_visible_to, resolve_in_ns_scoped};
use crate::syntax::ast::{
    CompMemberKind, ComponentDecl, MachineKind, MachineMember, Param, SchemaMember, TopEntryKind,
};

use super::workspace::OpenDocument;
use super::{CompletionItem, CompletionKind, TextEdit};
use scan::{
    BUILTIN_ATTRS, BUILTIN_TYPE_LIST, BlockContext, COMP_KEYWORDS, FLOW_KEYWORDS, MACHINE_KEYWORDS,
    PORT_KEYWORDS, STD_LIB_ITEMS, STD_LIBRARIES, TOP_KEYWORDS, detect_block_context,
    detect_current_namespace, finalize_items, insert_item, is_type_position, scan_at_prefix,
    scan_colon_chain, scan_dot_chain, scan_ident_prefix, scan_import_line,
    scan_macro_attr_value_key, scan_tag_trigger, simple_item, symbol_to_completion_kind,
};

/// Computes deterministic, visibility-enforced completion items at `pos`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub(super) fn compute_completions(
    _norm_path: &Path,
    doc: &OpenDocument,
    pos: Utf16Position,
    ctx: Option<(&Catalog, &CheckReport)>,
) -> Vec<CompletionItem> {
    let cursor = doc.source_map.utf16_to_byte(&doc.text, pos);
    let prefix_src = &doc.text[..cursor];
    let current_ns = detect_current_namespace(doc, prefix_src);
    let mut items: BTreeMap<String, CompletionItem> = BTreeMap::new();

    // 1. Triggered `@attr` completion (with explicit `TextEdit` replacing `@<prefix>`).
    if let Some((start_byte, typed)) = scan_at_prefix(prefix_src) {
        let replace_range = doc
            .source_map
            .span_to_utf16(&doc.text, Span::new(start_byte, cursor));
        for &(label, detail) in BUILTIN_ATTRS {
            if label.starts_with(typed) {
                insert_item(
                    &mut items,
                    CompletionItem {
                        label: label.to_owned(),
                        kind: CompletionKind::Property,
                        detail: Some(detail.to_owned()),
                        documentation: None,
                        insert_text: None,
                        text_edit: Some(TextEdit {
                            range: replace_range,
                            new_text: label.to_owned(),
                        }),
                        sort_priority: 4,
                    },
                );
            }
        }
        return finalize_items(items);
    }

    // 2. Triggered tag literal completion (`'Tag'` or `comp.port#'Tag'`) with explicit `TextEdit`.
    if let Some((start_byte, typed, callee_ref)) = scan_tag_trigger(prefix_src) {
        let replace_range = doc
            .source_map
            .span_to_utf16(&doc.text, Span::new(start_byte, cursor));
        collect_tag_completions(
            &mut items,
            typed,
            callee_ref.as_deref(),
            replace_range,
            current_ns.as_deref(),
            ctx,
            doc,
            cursor,
        );
        return finalize_items(items);
    }

    // 3. `import` / `use` / `namespace` line completion.
    if let Some((mode, path_prefix, partial)) = scan_import_line(prefix_src) {
        collect_import_completions(
            &mut items,
            mode,
            &path_prefix,
            &partial,
            current_ns.as_deref(),
            ctx,
        );
        return finalize_items(items);
    }

    // 4. Member dot completion (`ident.partial` or `Path::ident.partial`).
    if let Some((lhs_chain, partial)) = scan_dot_chain(prefix_src) {
        collect_member_completions(
            &mut items,
            &lhs_chain,
            &partial,
            current_ns.as_deref(),
            ctx,
            doc,
            cursor,
        );
        return finalize_items(items);
    }

    // 5. Namespace qualifier completion (`Path::partial`).
    if let Some((qual_path, partial)) = scan_colon_chain(prefix_src) {
        collect_qualified_completions(&mut items, &qual_path, &partial, current_ns.as_deref(), ctx);
        return finalize_items(items);
    }

    let partial = scan_ident_prefix(prefix_src);
    let block = detect_block_context(prefix_src);

    // 6. Macro header key / keyword-value completions driven directly by `LibrarySignature`.
    if let BlockContext::MacroHeader(rule) = block
        && let Some(sig) = library_signature(rule)
    {
        if let Some(attr_key) = scan_macro_attr_value_key(prefix_src) {
            if let Some(param) = sig.params.iter().find(|p| p.name == attr_key)
                && let LibraryAttrKind::Keyword(vals) = param.kind
            {
                for &val in vals {
                    if val.starts_with(partial) {
                        insert_item(
                            &mut items,
                            simple_item(
                                val,
                                CompletionKind::EnumMember,
                                Some(format!("{rule} {attr_key}")),
                                0,
                            ),
                        );
                    }
                }
            }
            if !items.is_empty() {
                return finalize_items(items);
            }
        } else {
            for param in sig.params {
                if param.name.starts_with(partial) {
                    insert_item(
                        &mut items,
                        simple_item(
                            param.name,
                            CompletionKind::Property,
                            Some(format!("{rule} attribute")),
                            0,
                        ),
                    );
                }
            }
            return finalize_items(items);
        }
    }

    // 7. Type position vs block-scoped keywords + visible in-scope symbols.
    let in_type_pos = is_type_position(prefix_src);
    if in_type_pos {
        for &(ty, desc) in BUILTIN_TYPE_LIST {
            if ty.starts_with(partial) {
                insert_item(
                    &mut items,
                    simple_item(ty, CompletionKind::TypeParameter, Some(desc.to_owned()), 4),
                );
            }
        }
    }

    let kws: &[&str] = match block {
        BlockContext::TopLevel => TOP_KEYWORDS,
        BlockContext::Component => COMP_KEYWORDS,
        BlockContext::Port => PORT_KEYWORDS,
        BlockContext::Flow => FLOW_KEYWORDS,
        BlockContext::Machine => MACHINE_KEYWORDS,
        BlockContext::MacroHeader(_) | BlockContext::Other => {
            &["true", "false", "Some", "None", "implies"]
        }
    };
    let kw_prio = if block == BlockContext::TopLevel {
        6
    } else {
        5
    };
    for &kw in kws {
        if kw.starts_with(partial) {
            insert_item(
                &mut items,
                simple_item(kw, CompletionKind::Keyword, None, kw_prio),
            );
        }
    }

    if let (Some(ns), Some((_, check))) = (current_ns.as_deref(), ctx) {
        if let Some(table) = check.resolved.symbols.get(ns) {
            for (name, sym) in table {
                if !name.starts_with(partial) {
                    continue;
                }
                if in_type_pos
                    && !matches!(
                        sym.kind,
                        SymbolKind::Type | SymbolKind::Schema | SymbolKind::NamespaceAlias
                    )
                {
                    continue;
                }
                let kind = symbol_to_completion_kind(sym.kind);
                let prio = if sym.kind == SymbolKind::NamespaceAlias {
                    3
                } else {
                    2
                };
                insert_item(
                    &mut items,
                    simple_item(
                        name,
                        kind,
                        Some(format!("{}::{}", sym.def_ns, sym.def_name)),
                        prio,
                    ),
                );
            }
        }
        if let Some(aliases) = check.resolved.ns_aliases.get(ns) {
            for (alias, target) in aliases {
                if alias.starts_with(partial) {
                    insert_item(
                        &mut items,
                        simple_item(alias, CompletionKind::Module, Some(target.clone()), 3),
                    );
                }
            }
        }
    }

    finalize_items(items)
}

#[allow(clippy::too_many_lines)]
fn collect_qualified_completions(
    items: &mut BTreeMap<String, CompletionItem>,
    qual_path: &str,
    partial: &str,
    current_ns: Option<&str>,
    ctx: Option<(&Catalog, &CheckReport)>,
) {
    for &(lib, entries) in STD_LIB_ITEMS {
        if qual_path == lib {
            for &(name, desc) in entries {
                if name.starts_with(partial) {
                    insert_item(
                        items,
                        simple_item(name, CompletionKind::Method, Some(desc.to_owned()), 0),
                    );
                }
            }
        }
    }
    if qual_path == "std" {
        for &(lib, desc) in STD_LIBRARIES {
            if let Some(seg) = lib.strip_prefix("std::")
                && seg.starts_with(partial)
            {
                insert_item(
                    items,
                    simple_item(seg, CompletionKind::Module, Some(desc.to_owned()), 3),
                );
            }
        }
        return;
    }

    let Some((catalog, check)) = ctx else {
        return;
    };
    let resolved = &check.resolved;

    let target_ns = current_ns.map_or_else(
        || {
            resolved
                .symbols
                .contains_key(qual_path)
                .then(|| qual_path.to_owned())
        },
        |from_ns| match resolve_in_ns_scoped(resolved, from_ns, qual_path, Some(from_ns)) {
            ScopedSymbolHit::Namespace { target_ns, .. } => Some(target_ns),
            _ if resolved.symbols.contains_key(qual_path) => Some(qual_path.to_owned()),
            _ => None,
        },
    );

    if let Some(tns) = target_ns
        && let Some(table) = resolved.symbols.get(&tns)
    {
        for local_name in table.keys() {
            if !local_name.starts_with(partial) {
                continue;
            }
            let hit = current_ns.map_or_else(
                || resolve_in_ns_scoped(resolved, &tns, local_name, None),
                |from_ns| {
                    if qual_path == tns {
                        resolve_in_ns_scoped(resolved, &tns, local_name, Some(from_ns))
                    } else {
                        resolve_in_ns_scoped(
                            resolved,
                            from_ns,
                            &format!("{qual_path}::{local_name}"),
                            Some(from_ns),
                        )
                    }
                },
            );
            match hit {
                ScopedSymbolHit::Item {
                    def_ns,
                    def_name,
                    kind,
                    ..
                } => {
                    insert_item(
                        items,
                        simple_item(
                            local_name,
                            symbol_to_completion_kind(kind),
                            Some(format!("{def_ns}::{def_name}")),
                            2,
                        ),
                    );
                }
                ScopedSymbolHit::Namespace { target_ns, .. } => {
                    insert_item(
                        items,
                        simple_item(local_name, CompletionKind::Module, Some(target_ns), 3),
                    );
                }
                _ => {}
            }
        }
    }

    let ns_prefix = format!("{qual_path}::");
    for ns in catalog.files.keys() {
        if let Some(rest) = ns.strip_prefix(&ns_prefix)
            && let Some(seg) = rest.split("::").next()
            && seg.starts_with(partial)
        {
            insert_item(
                items,
                simple_item(seg, CompletionKind::Module, Some(ns.clone()), 3),
            );
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn collect_member_completions(
    items: &mut BTreeMap<String, CompletionItem>,
    lhs_chain: &str,
    partial: &str,
    current_ns: Option<&str>,
    ctx: Option<(&Catalog, &CheckReport)>,
    doc: &OpenDocument,
    cursor: usize,
) {
    if lhs_chain == "in"
        && let Some((_, _, file)) = &doc.last_good
        && let Some(params) = enclosing_port_params(file, cursor)
    {
        for p in params {
            if let Param::Named { name, ty } = p
                && name.starts_with(partial)
            {
                let detail = ty.as_ref().map(render_type_expr);
                insert_item(items, simple_item(name, CompletionKind::Field, detail, 0));
            }
        }
        return;
    }

    let Some((catalog, check)) = ctx else {
        return;
    };
    let resolved = &check.resolved;
    let Some(from_ns) = current_ns else {
        return;
    };

    let hit = resolve_in_ns_scoped(resolved, from_ns, lhs_chain, Some(from_ns));
    let ScopedSymbolHit::Item {
        def_ns,
        def_name,
        kind,
        ..
    } = hit
    else {
        return;
    };

    match kind {
        SymbolKind::Component => {
            if let Some(ports) = resolved.ports.get(&def_ns).and_then(|c| c.get(&def_name)) {
                for (port_name, ps) in ports {
                    if port_name.starts_with(partial) && is_visible_to(&ps.vis, &def_ns, from_ns) {
                        let detail = format_port_detail(catalog, &def_ns, &def_name, port_name);
                        insert_item(
                            items,
                            simple_item(port_name, CompletionKind::Method, detail, 0),
                        );
                    }
                }
            }
            if let Some(machines) = resolved.machines.get(&def_ns) {
                for (m_name, (owner, vis)) in machines {
                    if owner == &def_name
                        && m_name.starts_with(partial)
                        && is_visible_to(vis, &def_ns, from_ns)
                    {
                        insert_item(
                            items,
                            simple_item(
                                m_name,
                                CompletionKind::Enum,
                                Some(format!("machine {def_ns}::{m_name}")),
                                1,
                            ),
                        );
                    }
                }
            }
        }
        SymbolKind::Schema => {
            if let Some(cf) = catalog.files.get(&def_ns) {
                for entry in &cf.file.entries {
                    if let TopEntryKind::Schema(s) = &entry.kind
                        && s.name == def_name
                    {
                        for m in &s.members {
                            if let SchemaMember::Column(col) = m
                                && col.name.starts_with(partial)
                            {
                                insert_item(
                                    items,
                                    simple_item(
                                        &col.name,
                                        CompletionKind::Field,
                                        Some(render_type_expr(&col.ty)),
                                        0,
                                    ),
                                );
                            }
                        }
                    }
                }
            }
        }
        SymbolKind::Machine => {
            if "state".starts_with(partial) {
                insert_item(
                    items,
                    simple_item(
                        "state",
                        CompletionKind::Property,
                        Some("Current machine state".to_owned()),
                        0,
                    ),
                );
            }
            if let Some(cf) = catalog.files.get(&def_ns) {
                for entry in &cf.file.entries {
                    if let TopEntryKind::Component(comp) = &entry.kind {
                        for cm in &comp.members {
                            if let CompMemberKind::Machine(mc) = &cm.kind
                                && mc.name == def_name
                                && let MachineKind::Inline { members, .. } = &mc.kind
                            {
                                for mm in members {
                                    if let MachineMember::GhostCounter { name, ty, .. } = mm
                                        && name.starts_with(partial)
                                    {
                                        insert_item(
                                            items,
                                            simple_item(
                                                name,
                                                CompletionKind::Variable,
                                                Some(render_type_expr(ty)),
                                                0,
                                            ),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_tag_completions(
    items: &mut BTreeMap<String, CompletionItem>,
    typed: &str,
    callee_ref: Option<&str>,
    replace_range: Utf16Range,
    current_ns: Option<&str>,
    ctx: Option<(&Catalog, &CheckReport)>,
    doc: &OpenDocument,
    cursor: usize,
) {
    let mut tags: BTreeSet<String> = BTreeSet::new();
    let has_hash = typed.starts_with('#');
    let raw_prefix = typed.trim_start_matches('#').trim_start_matches('\'');

    if let (Some(callee), Some(from_ns), Some((_, check))) = (callee_ref, current_ns, ctx)
        && let Some((comp_part, port_part)) = callee.rsplit_once('.')
        && let ScopedSymbolHit::Item {
            def_ns,
            def_name,
            kind: SymbolKind::Component,
            ..
        } = resolve_in_ns_scoped(&check.resolved, from_ns, comp_part, Some(from_ns))
        && let Some(ps) = check
            .resolved
            .ports
            .get(&def_ns)
            .and_then(|c| c.get(&def_name))
            .and_then(|p| p.get(port_part))
        && is_visible_to(&ps.vis, &def_ns, from_ns)
    {
        for t in &ps.fails {
            tags.insert(t.clone());
        }
        for t in &ps.env {
            tags.insert(t.clone());
        }
    }

    if tags.is_empty()
        && let Some((_, _, file)) = &doc.last_good
    {
        collect_file_tags(file, cursor, &mut tags);
    }
    if tags.is_empty()
        && let (Some(from_ns), Some((_, check))) = (current_ns, ctx)
        && let Some(comps) = check.resolved.ports.get(from_ns)
    {
        for ports in comps.values() {
            for ps in ports.values() {
                for t in &ps.fails {
                    tags.insert(t.clone());
                }
                for t in &ps.env {
                    tags.insert(t.clone());
                }
            }
        }
    }

    for tag in tags {
        let bare = tag.trim_matches('\'');
        if !bare.starts_with(raw_prefix) {
            continue;
        }
        let quoted = if tag.starts_with('\'') {
            tag.clone()
        } else {
            format!("'{tag}'")
        };
        let new_text = if has_hash {
            format!("#{quoted}")
        } else {
            quoted.clone()
        };
        insert_item(
            items,
            CompletionItem {
                label: quoted,
                kind: CompletionKind::EnumMember,
                detail: Some("Tag literal".to_owned()),
                documentation: None,
                insert_text: None,
                text_edit: Some(TextEdit {
                    range: replace_range,
                    new_text,
                }),
                sort_priority: 0,
            },
        );
    }
}

fn collect_import_completions(
    items: &mut BTreeMap<String, CompletionItem>,
    mode: &str,
    path_prefix: &str,
    partial: &str,
    current_ns: Option<&str>,
    ctx: Option<(&Catalog, &CheckReport)>,
) {
    if mode == "use" || path_prefix.starts_with("std") {
        if path_prefix.is_empty() {
            for &(lib, desc) in STD_LIBRARIES {
                if lib.starts_with(partial) {
                    insert_item(
                        items,
                        simple_item(lib, CompletionKind::Module, Some(desc.to_owned()), 3),
                    );
                }
            }
        } else {
            collect_qualified_completions(items, path_prefix, partial, current_ns, ctx);
        }
    }
    if let Some((catalog, _)) = ctx {
        if path_prefix.is_empty() {
            for ns in catalog.files.keys() {
                if ns.starts_with(partial) {
                    insert_item(
                        items,
                        simple_item(
                            ns,
                            CompletionKind::Module,
                            Some("Catalog namespace".to_owned()),
                            3,
                        ),
                    );
                }
            }
        } else {
            collect_qualified_completions(items, path_prefix, partial, current_ns, ctx);
        }
    }
}

fn collect_file_tags(file: &crate::syntax::ast::File, _cursor: usize, out: &mut BTreeSet<String>) {
    for entry in &file.entries {
        if let TopEntryKind::Component(comp) = &entry.kind {
            for cm in &comp.members {
                match &cm.kind {
                    CompMemberKind::Port(p) => {
                        for clause in &p.tail.clauses {
                            match clause {
                                crate::syntax::ast::PortClause::Fails(specs) => {
                                    for s in specs {
                                        out.insert(s.tag.clone());
                                    }
                                }
                                crate::syntax::ast::PortClause::Env(env_tags) => {
                                    for t in env_tags {
                                        out.insert(t.clone());
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    CompMemberKind::Machine(mc) => {
                        if let MachineKind::Inline { members, .. } = &mc.kind {
                            for mm in members {
                                if let MachineMember::Transition(tr) = mm {
                                    for s in &tr.from {
                                        out.insert(s.clone());
                                    }
                                    if let crate::syntax::ast::TransitionKind::Normal {
                                        to: crate::syntax::ast::TransitionTarget::Tag(t),
                                        ..
                                    } = &tr.kind
                                    {
                                        out.insert(t.clone());
                                    }
                                }
                            }
                        }
                    }
                    CompMemberKind::Macro(_) => {}
                }
            }
        }
    }
}

fn enclosing_port_params(file: &crate::syntax::ast::File, cursor: usize) -> Option<&[Param]> {
    for entry in &file.entries {
        if entry.span.start <= cursor
            && cursor <= entry.span.end
            && let TopEntryKind::Component(comp) = &entry.kind
        {
            for cm in &comp.members {
                if cm.span.start <= cursor
                    && cursor <= cm.span.end
                    && let CompMemberKind::Port(p) = &cm.kind
                {
                    return Some(&p.tail.params);
                }
            }
        }
    }
    None
}

fn format_port_detail(
    catalog: &Catalog,
    def_ns: &str,
    comp_name: &str,
    port_name: &str,
) -> Option<String> {
    let cf = catalog.files.get(def_ns)?;
    for entry in &cf.file.entries {
        if let TopEntryKind::Component(ComponentDecl { name, members, .. }) = &entry.kind
            && name == comp_name
        {
            for cm in members {
                if let CompMemberKind::Port(p) = &cm.kind
                    && p.name == port_name
                {
                    let ret = p
                        .tail
                        .ret
                        .as_ref()
                        .map_or_else(|| "Unit".to_owned(), render_type_expr);
                    return Some(format!("({}) -> {ret}", render_params(&p.tail.params)));
                }
            }
        }
    }
    None
}
