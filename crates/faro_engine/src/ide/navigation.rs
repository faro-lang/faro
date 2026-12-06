//! Go-to-Definition (including `OriginSpan` macro provenance, nested `db.schema[.col]`,
//! `comp.port`, `comp.Machine`, and `relaxations` entries) and hierarchical Document Symbols for
//! `.faro` v0.2 files (pre-split from `hover.rs` per `R3`).

use std::path::Path;

use faro_syntax::diag::{SourceMap, Span, Utf16Position, Utf16Range};
use faro_syntax::fmt::{render_field_path, render_type_expr};
use faro_syntax::syntax::ast::{
    CompMemberKind, Param, SchemaMemberKind, TopEntry, TopEntryKind, TypeRhs,
};
use faro_syntax::syntax::lexer::lex;
use faro_syntax::syntax::token::TokenKind;

use crate::catalog::overlay::normalize_existing_ancestor;
use crate::catalog::{Catalog, CatalogFile};
use crate::check::CheckReport;
use crate::check::e0_resolve::SymbolKind;
use crate::query::scoped::{
    ScopedSymbolHit, all_viewers_visible, narrower_vis, resolve_in_ns_scoped,
};

use super::workspace::OpenDocument;
use super::{DocumentSymbol, IdeLocation, SymbolTagKind};

/// Active identifier or dot-member chain under the editor cursor.
#[derive(Debug, Clone)]
pub(super) struct CursorTarget {
    /// Qualified symbol path before any `.member` (e.g. `"Auth::oauth_service"`, `"db"`).
    pub(super) path: String,
    /// Trailing dot-separated member chain after `path` (e.g. `["port"]`, `["schema", "col"]`).
    pub(super) members: Vec<String>,
    /// Byte span of the active hovered/clicked identifier or chain.
    pub(super) span: Span,
}

/// Resolves Go-to-Definition at `pos` using exact AST spans from `CatalogFile.file` and
/// `OriginSpan` provenance for macro-synthesized targets.
#[must_use]
pub(super) fn compute_definition(
    _norm_path: &Path,
    doc: &OpenDocument,
    pos: Utf16Position,
    ctx: Option<(&Catalog, &CheckReport)>,
) -> Option<IdeLocation> {
    let cursor = doc.source_map.utf16_to_byte(&doc.text, pos);
    let target = extract_cursor_target(&doc.text, cursor)?;
    let (catalog, check) = ctx?;
    let from_ns = doc
        .last_good
        .as_ref()
        .map(|(_, _, f)| f.namespace.segments.join("::"))?;

    if !target.members.is_empty() {
        let ScopedSymbolHit::Item {
            def_ns,
            def_name,
            kind,
            req_viewers,
            ..
        } = resolve_in_ns_scoped(&check.resolved, &from_ns, &target.path, Some(&from_ns))
        else {
            return None;
        };
        if !member_is_visible(
            catalog,
            check,
            &from_ns,
            &def_ns,
            &def_name,
            kind,
            &target.members,
            &req_viewers,
        ) {
            return None;
        }
        if let Some(loc) =
            locate_member_definition(catalog, &def_ns, &def_name, kind, &target.members)
        {
            return Some(loc);
        }
        if let Some(first) = target.members.first()
            && let Some(loc) =
                locate_origin_definition(catalog, check, &def_ns, &format!("{def_name}.{first}"))
        {
            return Some(loc);
        }
        return locate_origin_definition(catalog, check, &def_ns, &def_name);
    }

    match resolve_in_ns_scoped(&check.resolved, &from_ns, &target.path, Some(&from_ns)) {
        ScopedSymbolHit::Item {
            def_ns, def_name, ..
        } => {
            if let Some(loc) = locate_item_definition(catalog, &def_ns, &def_name) {
                return Some(loc);
            }
            locate_origin_definition(catalog, check, &def_ns, &def_name)
        }
        ScopedSymbolHit::Namespace { target_ns, .. } => {
            let cf = catalog.files.get(&target_ns)?;
            let span = find_namespace_name_span(&cf.source).unwrap_or_else(|| Span::new(0, 0));
            let range = cf.source_map.span_to_utf16(&cf.source, span);
            Some(IdeLocation {
                path: normalize_existing_ancestor(&cf.abs_path),
                range,
            })
        }
        ScopedSymbolHit::MacroChild {
            def_ns, def_name, ..
        } => locate_origin_definition(catalog, check, &def_ns, &def_name),
        _ => locate_local_component_member(catalog, &from_ns, cursor, &target.path),
    }
}

#[allow(clippy::too_many_arguments)]
fn member_is_visible(
    catalog: &Catalog,
    check: &CheckReport,
    from_ns: &str,
    def_ns: &str,
    def_name: &str,
    kind: SymbolKind,
    members: &[String],
    required_viewers: &[String],
) -> bool {
    let Some(first) = members.first() else {
        return false;
    };
    match kind {
        SymbolKind::Component => {
            if let Some(ps) = check
                .resolved
                .ports
                .get(def_ns)
                .and_then(|c| c.get(def_name))
                .and_then(|p| p.get(first))
            {
                return all_viewers_visible(
                    &ps.vis,
                    def_ns,
                    required_viewers,
                    Some(from_ns),
                    false,
                );
            }
            let mkey = format!("{def_name}.{first}");
            if let Some(ms) = check
                .resolved
                .machines
                .get(def_ns)
                .and_then(|m| m.get(&mkey))
            {
                return all_viewers_visible(
                    &ms.effective_vis,
                    def_ns,
                    required_viewers,
                    Some(from_ns),
                    false,
                );
            }
            if let Some(cf) = catalog.files.get(def_ns) {
                for entry in &cf.file.entries {
                    if let TopEntryKind::Component(c) = &entry.kind
                        && c.name == def_name
                    {
                        let comp_vis = entry
                            .vis
                            .clone()
                            .unwrap_or(faro_syntax::syntax::ast::Visibility::Internal);
                        for cm in &c.members {
                            let hit = match &cm.kind {
                                CompMemberKind::Port(p) => p.name == *first,
                                CompMemberKind::Machine(m) => m.name == *first,
                                CompMemberKind::Macro(mac) => mac.name == *first,
                            };
                            if hit {
                                let m_vis = cm
                                    .vis
                                    .clone()
                                    .unwrap_or(faro_syntax::syntax::ast::Visibility::Internal);
                                let eff_vis = narrower_vis(&comp_vis, &m_vis, def_ns);
                                return all_viewers_visible(
                                    &eff_vis,
                                    def_ns,
                                    required_viewers,
                                    Some(from_ns),
                                    false,
                                );
                            }
                        }
                    }
                }
            }
            true
        }
        SymbolKind::Datastore => {
            let skey = format!("{def_name}.{first}");
            if let Some(ss) = check
                .resolved
                .schemas
                .get(def_ns)
                .and_then(|m| m.get(&skey))
            {
                return all_viewers_visible(
                    &ss.effective_vis,
                    def_ns,
                    required_viewers,
                    Some(from_ns),
                    false,
                );
            }
            true
        }
        _ => true,
    }
}

fn locate_local_component_member(
    catalog: &Catalog,
    ns: &str,
    cursor: usize,
    member_name: &str,
) -> Option<IdeLocation> {
    let cf = catalog.files.get(ns)?;
    for entry in &cf.file.entries {
        if entry.span.start <= cursor
            && cursor <= entry.span.end
            && let TopEntryKind::Component(c) = &entry.kind
        {
            for cm in &c.members {
                let hit = match &cm.kind {
                    CompMemberKind::Port(p) => p.name == member_name,
                    CompMemberKind::Machine(m) => m.name == member_name,
                    CompMemberKind::Macro(mac) => mac.name == member_name,
                };
                if hit {
                    return Some(make_loc(cf, cm.span, member_name));
                }
            }
        }
    }
    None
}

/// Builds hierarchical [`DocumentSymbol`] nodes using paired `(source, source_map, file)` so
/// parse-broken buffers fall back cleanly to `last_good` without span corruption.
#[must_use]
pub(super) fn compute_document_symbols(doc: &OpenDocument) -> Vec<DocumentSymbol> {
    let Some((src, sm, file)) = &doc.last_good else {
        return Vec::new();
    };
    let mut symbols = Vec::new();
    for entry in &file.entries {
        if let Some(sym) = entry_to_symbol(src, sm, entry) {
            symbols.push(sym);
        }
    }
    symbols
}

#[allow(clippy::too_many_lines)]
fn entry_to_symbol(src: &str, sm: &SourceMap, entry: &TopEntry) -> Option<DocumentSymbol> {
    let range = sm.span_to_utf16(src, entry.span);
    match &entry.kind {
        TopEntryKind::Use(_) | TopEntryKind::Import(_) => None,
        TopEntryKind::Datastore(d) => {
            let children = d
                .schemas
                .iter()
                .map(|s| {
                    let s_range = sm.span_to_utf16(src, s.span);
                    let col_children = s
                        .members
                        .iter()
                        .filter_map(|m| match &m.kind {
                            SchemaMemberKind::Column(col) => {
                                let c_range = sm.span_to_utf16(src, m.span);
                                Some(leaf_sym(
                                    &col.name,
                                    Some(render_type_expr(&col.ty)),
                                    SymbolTagKind::Column,
                                    src,
                                    sm,
                                    m.span,
                                    c_range,
                                ))
                            }
                            _ => None,
                        })
                        .collect();
                    let sel = clamped_selection_range(src, sm, s.span, &s.name, s_range);
                    DocumentSymbol {
                        name: s.name.clone(),
                        detail: Some(format!("{}.{}", d.name, s.name)),
                        kind: SymbolTagKind::Schema,
                        range: s_range,
                        selection_range: sel,
                        children: col_children,
                    }
                })
                .collect();
            let sel = clamped_selection_range(src, sm, entry.span, &d.name, range);
            Some(DocumentSymbol {
                name: d.name.clone(),
                detail: Some(d.kind.clone()),
                kind: SymbolTagKind::Datastore,
                range,
                selection_range: sel,
                children,
            })
        }
        TopEntryKind::Relaxations(rel) => {
            let children = rel
                .entries
                .iter()
                .map(|r| {
                    let c_range = sm.span_to_utf16(src, r.span);
                    leaf_sym(
                        &r.name,
                        None,
                        SymbolTagKind::Relaxation,
                        src,
                        sm,
                        r.span,
                        c_range,
                    )
                })
                .collect();
            let sel = clamped_selection_range(src, sm, entry.span, "relaxations", range);
            Some(DocumentSymbol {
                name: "relaxations".to_owned(),
                detail: None,
                kind: SymbolTagKind::Relaxations,
                range,
                selection_range: sel,
                children,
            })
        }
        TopEntryKind::Struct(st) => {
            let children = st
                .fields
                .iter()
                .map(|f| {
                    let f_range = sm.span_to_utf16(src, f.span);
                    leaf_sym(
                        &f.name,
                        Some(render_type_expr(&f.ty)),
                        SymbolTagKind::Column,
                        src,
                        sm,
                        f.span,
                        f_range,
                    )
                })
                .collect();
            let sel = clamped_selection_range(src, sm, entry.span, &st.name, range);
            Some(DocumentSymbol {
                name: st.name.clone(),
                detail: None,
                kind: SymbolTagKind::Struct,
                range,
                selection_range: sel,
                children,
            })
        }
        TopEntryKind::Type(t) => Some(leaf_sym(
            &t.name,
            Some(render_type_rhs(&t.rhs)),
            SymbolTagKind::Type,
            src,
            sm,
            entry.span,
            range,
        )),
        TopEntryKind::ExternFn(ef) => Some(leaf_sym(
            &ef.name,
            Some(format!(
                "({}) -> {}",
                render_param_list(&ef.params),
                render_type_expr(&ef.ret)
            )),
            SymbolTagKind::ExternFn,
            src,
            sm,
            entry.span,
            range,
        )),
        TopEntryKind::Lock(d) => Some(leaf_sym(
            &d.name,
            None,
            SymbolTagKind::Lock,
            src,
            sm,
            entry.span,
            range,
        )),
        TopEntryKind::Obligation(d) => Some(leaf_sym(
            &d.name,
            None,
            SymbolTagKind::Obligation,
            src,
            sm,
            entry.span,
            range,
        )),
        TopEntryKind::Source(d) => Some(leaf_sym(
            &d.name,
            None,
            SymbolTagKind::Source,
            src,
            sm,
            entry.span,
            range,
        )),
        TopEntryKind::Invariant(inv) => Some(leaf_sym(
            &inv.name,
            None,
            SymbolTagKind::Invariant,
            src,
            sm,
            entry.span,
            range,
        )),
        TopEntryKind::Machine(m) => Some(leaf_sym(
            &m.name,
            None,
            SymbolTagKind::Machine,
            src,
            sm,
            entry.span,
            range,
        )),
        TopEntryKind::Component(comp) => {
            let children = comp
                .members
                .iter()
                .map(|cm| {
                    let c_range = sm.span_to_utf16(src, cm.span);
                    match &cm.kind {
                        CompMemberKind::Port(p) => {
                            let ret = p
                                .body
                                .as_ref()
                                .and_then(|b| b.returns.as_ref())
                                .and_then(|r| r.ok.as_ref())
                                .map_or_else(|| "void".to_owned(), |ok| render_type_expr(&ok.ty));
                            leaf_sym(
                                &p.name,
                                Some(format!("({}) -> {ret}", render_param_list(&p.params))),
                                SymbolTagKind::Port,
                                src,
                                sm,
                                cm.span,
                                c_range,
                            )
                        }
                        CompMemberKind::Machine(m) => leaf_sym(
                            &m.name,
                            None,
                            SymbolTagKind::Machine,
                            src,
                            sm,
                            cm.span,
                            c_range,
                        ),
                        CompMemberKind::Macro(mac) => leaf_sym(
                            &mac.name,
                            Some(format!("@{}", mac.path.join("::"))),
                            SymbolTagKind::Macro,
                            src,
                            sm,
                            cm.span,
                            c_range,
                        ),
                    }
                })
                .collect();
            let sel = clamped_selection_range(src, sm, entry.span, &comp.name, range);
            Some(DocumentSymbol {
                name: comp.name.clone(),
                detail: None,
                kind: SymbolTagKind::Component,
                range,
                selection_range: sel,
                children,
            })
        }
        TopEntryKind::Flow(flow) => Some(leaf_sym(
            &flow.name,
            Some(render_field_path(&flow.target)),
            SymbolTagKind::Flow,
            src,
            sm,
            entry.span,
            range,
        )),
        TopEntryKind::Macro(mac) => Some(leaf_sym(
            &mac.name,
            Some(format!("@{}", mac.path.join("::"))),
            SymbolTagKind::Macro,
            src,
            sm,
            entry.span,
            range,
        )),
    }
}

fn leaf_sym(
    name: &str,
    detail: Option<String>,
    kind: SymbolTagKind,
    src: &str,
    sm: &SourceMap,
    span: Span,
    range: Utf16Range,
) -> DocumentSymbol {
    let selection_range = clamped_selection_range(src, sm, span, name, range);
    DocumentSymbol {
        name: name.to_owned(),
        detail,
        kind,
        range,
        selection_range,
        children: Vec::new(),
    }
}

fn clamped_selection_range(
    src: &str,
    sm: &SourceMap,
    enclosing_span: Span,
    name: &str,
    enclosing_range: Utf16Range,
) -> Utf16Range {
    if let Some(id_span) = find_ident_span(src, enclosing_span, name) {
        let sel = sm.span_to_utf16(src, id_span);
        if sel.start >= enclosing_range.start && sel.end <= enclosing_range.end {
            return sel;
        }
    }
    enclosing_range
}

fn locate_item_definition(catalog: &Catalog, def_ns: &str, def_name: &str) -> Option<IdeLocation> {
    let cf = catalog.files.get(def_ns)?;
    for entry in &cf.file.entries {
        match &entry.kind {
            TopEntryKind::Datastore(d) if d.name == def_name => {
                return Some(make_loc(cf, entry.span, def_name));
            }
            TopEntryKind::Relaxations(rel) => {
                for r in &rel.entries {
                    if r.name == def_name {
                        return Some(make_loc(cf, r.span, def_name));
                    }
                }
            }
            TopEntryKind::Struct(st) if st.name == def_name => {
                return Some(make_loc(cf, entry.span, def_name));
            }
            TopEntryKind::Type(t) if t.name == def_name => {
                return Some(make_loc(cf, entry.span, def_name));
            }
            TopEntryKind::ExternFn(ef) if ef.name == def_name => {
                return Some(make_loc(cf, entry.span, def_name));
            }
            TopEntryKind::Lock(d) | TopEntryKind::Obligation(d) | TopEntryKind::Source(d)
                if d.name == def_name =>
            {
                return Some(make_loc(cf, entry.span, def_name));
            }
            TopEntryKind::Invariant(inv) if inv.name == def_name => {
                return Some(make_loc(cf, entry.span, def_name));
            }
            TopEntryKind::Machine(m) if m.name == def_name => {
                return Some(make_loc(cf, entry.span, def_name));
            }
            TopEntryKind::Component(c) if c.name == def_name => {
                return Some(make_loc(cf, entry.span, def_name));
            }
            TopEntryKind::Flow(f) if f.name == def_name => {
                return Some(make_loc(cf, entry.span, def_name));
            }
            TopEntryKind::Macro(m) if m.name == def_name => {
                return Some(make_loc(cf, entry.span, def_name));
            }
            _ => {}
        }
    }
    None
}

fn locate_member_definition(
    catalog: &Catalog,
    def_ns: &str,
    def_name: &str,
    kind: SymbolKind,
    members: &[String],
) -> Option<IdeLocation> {
    let cf = catalog.files.get(def_ns)?;
    let first = members.first()?;
    for entry in &cf.file.entries {
        match (kind, &entry.kind) {
            (SymbolKind::Component, TopEntryKind::Component(c)) if c.name == def_name => {
                for cm in &c.members {
                    let hit = match &cm.kind {
                        CompMemberKind::Port(p) => p.name == *first,
                        CompMemberKind::Machine(m) => m.name == *first,
                        CompMemberKind::Macro(mac) => mac.name == *first,
                    };
                    if hit {
                        return Some(make_loc(cf, cm.span, first));
                    }
                }
            }
            (SymbolKind::Datastore, TopEntryKind::Datastore(d)) if d.name == def_name => {
                for schema in &d.schemas {
                    if schema.name != *first {
                        continue;
                    }
                    if let Some(col_name) = members.get(1) {
                        for sm in &schema.members {
                            if let SchemaMemberKind::Column(col) = &sm.kind
                                && col.name == *col_name
                            {
                                return Some(make_loc(cf, sm.span, col_name));
                            }
                        }
                    }
                    return Some(make_loc(cf, schema.span, first));
                }
            }
            (SymbolKind::Struct, TopEntryKind::Struct(st)) if st.name == def_name => {
                for f in &st.fields {
                    if f.name == *first {
                        return Some(make_loc(cf, f.span, first));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn locate_origin_definition(
    catalog: &Catalog,
    check: &CheckReport,
    def_ns: &str,
    def_name: &str,
) -> Option<IdeLocation> {
    let fqn = format!("{def_ns}::{def_name}");
    let origin = check.expanded.origins.get(&fqn)?;
    let abs = catalog.file_abs_path(&origin.rel_path)?;
    let range = catalog
        .diagnostic_utf16_range(&origin.rel_path, origin.callsite_span)
        .unwrap_or_default();
    Some(IdeLocation {
        path: normalize_existing_ancestor(&abs),
        range,
    })
}

fn make_loc(cf: &CatalogFile, container_span: Span, name: &str) -> IdeLocation {
    let id_span = find_ident_span(&cf.source, container_span, name).unwrap_or(container_span);
    IdeLocation {
        path: normalize_existing_ancestor(&cf.abs_path),
        range: cf.source_map.span_to_utf16(&cf.source, id_span),
    }
}

pub(super) fn render_type_rhs(rhs: &TypeRhs) -> String {
    match rhs {
        TypeRhs::Opaque => "opaque".to_owned(),
        TypeRhs::Distinct(ty) => format!("distinct {}", render_type_expr(ty)),
        TypeRhs::Alias(ty) => render_type_expr(ty),
    }
}

pub(super) fn render_param_list(params: &[Param]) -> String {
    params
        .iter()
        .map(|p| {
            p.ty.as_ref().map_or_else(
                || p.name.clone(),
                |t| format!("{}: {}", p.name, render_type_expr(t)),
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Extracts the active qualified identifier or `.member` chain (up to 3 parts like `db.schema.col`)
/// at byte offset `cursor`.
pub(super) fn extract_cursor_target(source: &str, cursor: usize) -> Option<CursorTarget> {
    let bytes = source.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let pos = cursor.min(bytes.len().saturating_sub(1));
    let mut probe = pos;
    if !is_ident_byte(bytes[probe]) {
        if cursor > 0 && is_ident_byte(bytes[cursor - 1]) {
            probe = cursor - 1;
        } else {
            return None;
        }
    }

    let mut word_start = probe;
    while word_start > 0 && is_ident_byte(bytes[word_start - 1]) {
        word_start -= 1;
    }
    let mut word_end = probe + 1;
    while word_end < bytes.len() && is_ident_byte(bytes[word_end]) {
        word_end += 1;
    }
    let word = &source[word_start..word_end];

    // Check if preceded by `.` (supports `comp.port`, `db.schema`, and `db.schema.col`).
    if word_start > 0
        && bytes[word_start - 1] == b'.'
        && !(word_start >= 2 && bytes[word_start - 2] == b'.')
    {
        let mut chain_start = word_start - 1;
        while chain_start > 0
            && (is_ident_byte(bytes[chain_start - 1])
                || bytes[chain_start - 1] == b':'
                || bytes[chain_start - 1] == b'.')
        {
            if bytes[chain_start - 1] == b'.' && chain_start >= 2 && bytes[chain_start - 2] == b'.'
            {
                break;
            }
            chain_start -= 1;
        }
        let raw_lhs = source[chain_start..word_start - 1].trim_matches([':', '.']);
        if !raw_lhs.is_empty() {
            let mut dot_parts = raw_lhs.split('.');
            let base = dot_parts.next().unwrap_or("").trim_matches(':');
            if !base.is_empty() {
                let mut members: Vec<String> = dot_parts
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();
                members.push(word.to_owned());
                return Some(CursorTarget {
                    path: base.to_owned(),
                    members,
                    span: Span::new(word_start, word_end),
                });
            }
        }
    }

    // Otherwise expand across surrounding `::` qualifiers to capture `Auth::oauth_service`.
    let mut chain_start = word_start;
    while chain_start >= 2 && bytes[chain_start - 1] == b':' && bytes[chain_start - 2] == b':' {
        let mut s = chain_start - 2;
        while s > 0 && is_ident_byte(bytes[s - 1]) {
            s -= 1;
        }
        if s == chain_start - 2 {
            break;
        }
        chain_start = s;
    }
    let path = source[chain_start..word_end].to_owned();
    Some(CursorTarget {
        path,
        members: Vec::new(),
        span: Span::new(chain_start, word_end),
    })
}

fn find_ident_span(source: &str, container: Span, name: &str) -> Option<Span> {
    let start = container.start.min(source.len());
    let end = container.end.max(start).min(source.len());
    if !source.is_char_boundary(start) || !source.is_char_boundary(end) {
        return None;
    }
    let lexed = lex(&source[start..end]);
    for tok in lexed.tokens {
        if (tok.kind == TokenKind::Ident || tok.kind.is_keyword()) && tok.text == name {
            return Some(Span::new(start + tok.span.start, start + tok.span.end));
        }
    }
    None
}

fn find_namespace_name_span(source: &str) -> Option<Span> {
    let lexed = lex(source);
    let kw_idx = lexed
        .tokens
        .iter()
        .position(|t| t.kind == TokenKind::KwNamespace)?;
    let first = lexed.tokens.get(kw_idx + 1)?;
    if first.kind != TokenKind::Ident {
        return None;
    }
    let start = first.span.start;
    let mut end = first.span.end;
    let mut i = kw_idx + 2;
    while let (Some(sep), Some(seg)) = (lexed.tokens.get(i), lexed.tokens.get(i + 1)) {
        if sep.kind == TokenKind::ColonColon && seg.kind == TokenKind::Ident {
            end = seg.span.end;
            i += 2;
        } else {
            break;
        }
    }
    Some(Span::new(start, end))
}

const fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}
