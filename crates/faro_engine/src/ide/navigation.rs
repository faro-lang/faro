//! Hover documentation, Go-to-Definition (including `OriginSpan` macro provenance), and
//! hierarchical Document Symbols for `.faro` files.

use std::fmt::Write as _;
use std::path::Path;

use crate::catalog::{Catalog, CatalogFile, normalize_existing_ancestor};
use crate::check::CheckReport;
use crate::check::e0_resolve::SymbolKind;
use crate::diag::{SourceMap, Span, Utf16Position, Utf16Range};
use crate::expand::library_signature;
use crate::fmt::{
    render_attr, render_field_path, render_params, render_path, render_port_clause,
    render_type_expr, render_vis_prefix,
};
use crate::query::{ScopedSymbolHit, is_visible_to, resolve_in_ns_scoped};
use crate::syntax::ast::{
    CompMemberKind, ComponentDecl, MachineDecl, MachineKind, PortDecl, SchemaDecl, SchemaMember,
    TopEntry, TopEntryKind, TypeRhs,
};
use crate::syntax::lexer::lex;
use crate::syntax::token::TokenKind;

use super::workspace::OpenDocument;
use super::{DocumentSymbol, HoverInfo, IdeLocation, SymbolTagKind};

#[derive(Debug, Clone)]
struct CursorTarget {
    /// Qualified symbol path before any `.member` (e.g. `"Auth::oauth_service"`).
    path: String,
    /// Optional member name when cursor sits on `.member` (e.g. `Some("verifyAccessToken")`).
    member: Option<String>,
    /// Byte span of the active hovered/clicked identifier or chain.
    span: Span,
}

/// Computes Markdown hover documentation at `pos`.
#[must_use]
pub(super) fn compute_hover(
    _norm_path: &Path,
    doc: &OpenDocument,
    pos: Utf16Position,
    ctx: Option<(&Catalog, &CheckReport)>,
) -> Option<HoverInfo> {
    let cursor = doc.source_map.utf16_to_byte(&doc.text, pos);
    let target = extract_cursor_target(&doc.text, cursor)?;
    let range = Some(doc.source_map.span_to_utf16(&doc.text, target.span));

    // Built-in library macros (`std::bus::message`, `std::http::webhook`, `message`, `webhook`).
    let macro_rule = match target.path.as_str() {
        "std::bus::message" | "message" => Some("std::bus::message"),
        "std::http::webhook" | "webhook" => Some("std::http::webhook"),
        _ => None,
    };
    if let Some(rule) = macro_rule
        && let Some(sig) = library_signature(rule)
    {
        let mut md = format!("```faro\n{rule}!(...)\n```\n\n**Attributes:**\n");
        for p in sig.params {
            let req = if p.required { "required" } else { "optional" };
            let _ = writeln!(md, "- `{}` ({req})", p.name);
        }
        return Some(HoverInfo {
            markdown: md.trim_end().to_owned(),
            range,
        });
    }

    let (catalog, check) = ctx?;
    let from_ns = doc
        .last_good
        .as_ref()
        .map(|(_, _, f)| f.namespace.segments.join("::"))?;

    // Handle member hover (`comp.port`, `comp.machine`, `schema.column`).
    if let Some(member) = &target.member {
        let ScopedSymbolHit::Item {
            def_ns,
            def_name,
            kind,
            ..
        } = resolve_in_ns_scoped(&check.resolved, &from_ns, &target.path, Some(&from_ns))
        else {
            return None;
        };
        let md = render_member_hover(catalog, check, &from_ns, &def_ns, &def_name, kind, member)?;
        return Some(HoverInfo {
            markdown: md,
            range,
        });
    }

    match resolve_in_ns_scoped(&check.resolved, &from_ns, &target.path, Some(&from_ns)) {
        ScopedSymbolHit::Item {
            def_ns,
            def_name,
            kind,
            ..
        } => {
            let md = render_item_hover(catalog, check, &def_ns, &def_name, kind)?;
            Some(HoverInfo {
                markdown: md,
                range,
            })
        }
        ScopedSymbolHit::Namespace { target_ns, .. } => Some(HoverInfo {
            markdown: format!("```faro\nnamespace {target_ns}\n```"),
            range,
        }),
        _ => None,
    }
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

    if let Some(member) = &target.member {
        let ScopedSymbolHit::Item {
            def_ns,
            def_name,
            kind,
            ..
        } = resolve_in_ns_scoped(&check.resolved, &from_ns, &target.path, Some(&from_ns))
        else {
            return None;
        };
        if let Some(loc) = locate_member_definition(catalog, &def_ns, &def_name, kind, member) {
            return Some(loc);
        }
        // Fallback for macro-synthesized component ports/machines via OriginSpan.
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
        _ => None,
    }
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
        TopEntryKind::Datastore(d) => Some(leaf_sym(
            &d.name,
            Some(d.kind.clone()),
            SymbolTagKind::Datastore,
            src,
            sm,
            entry.span,
            range,
        )),
        TopEntryKind::Assumption(a) => Some(leaf_sym(
            &a.name,
            None,
            SymbolTagKind::Assumption,
            src,
            sm,
            a.span,
            range,
        )),
        TopEntryKind::Assumptions(items) => {
            let children = items
                .iter()
                .map(|a| {
                    let c_range = sm.span_to_utf16(src, a.span);
                    leaf_sym(
                        &a.name,
                        None,
                        SymbolTagKind::Assumption,
                        src,
                        sm,
                        a.span,
                        c_range,
                    )
                })
                .collect();
            let sel = clamped_selection_range(src, sm, entry.span, "assumptions", range);
            Some(DocumentSymbol {
                name: "assumptions".to_owned(),
                detail: None,
                kind: SymbolTagKind::Assumptions,
                range,
                selection_range: sel,
                children,
            })
        }
        TopEntryKind::Schema(s) => {
            let children = s
                .members
                .iter()
                .filter_map(|m| match m {
                    SchemaMember::Column(col) => {
                        let c_range = sm.span_to_utf16(src, col.span);
                        Some(leaf_sym(
                            &col.name,
                            Some(render_type_expr(&col.ty)),
                            SymbolTagKind::Column,
                            src,
                            sm,
                            col.span,
                            c_range,
                        ))
                    }
                    SchemaMember::TableKey { .. } => None,
                })
                .collect();
            let sel = clamped_selection_range(src, sm, entry.span, &s.name, range);
            Some(DocumentSymbol {
                name: s.name.clone(),
                detail: s
                    .datastore
                    .as_ref()
                    .map(|d| format!("@ {}", render_path(d))),
                kind: SymbolTagKind::Schema,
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
        TopEntryKind::SpecFn(sf) => Some(leaf_sym(
            &sf.name,
            Some(format!(
                "({}) -> {}",
                render_params(&sf.params),
                render_type_expr(&sf.ret)
            )),
            SymbolTagKind::SpecFn,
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
        TopEntryKind::Component(comp) => {
            let children = comp
                .members
                .iter()
                .map(|cm| {
                    let c_range = sm.span_to_utf16(src, cm.span);
                    match &cm.kind {
                        CompMemberKind::Port(p) => leaf_sym(
                            &p.name,
                            Some(format!(
                                "({}) -> {}",
                                render_params(&p.tail.params),
                                p.tail
                                    .ret
                                    .as_ref()
                                    .map_or_else(|| "Unit".to_owned(), render_type_expr)
                            )),
                            SymbolTagKind::Port,
                            src,
                            sm,
                            cm.span,
                            c_range,
                        ),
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
                            Some(format!("{}!", render_path(&mac.path))),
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
            Some(render_field_path(&flow.target.field_path)),
            SymbolTagKind::Flow,
            src,
            sm,
            entry.span,
            range,
        )),
        TopEntryKind::Macro(mac) => Some(leaf_sym(
            &mac.name,
            Some(format!("{}!", render_path(&mac.path))),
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
            TopEntryKind::Assumption(a) if a.name == def_name => {
                return Some(make_loc(cf, a.span, def_name));
            }
            TopEntryKind::Assumptions(items) => {
                for a in items {
                    if a.name == def_name {
                        return Some(make_loc(cf, a.span, def_name));
                    }
                }
            }
            TopEntryKind::Schema(s) if s.name == def_name => {
                return Some(make_loc(cf, entry.span, def_name));
            }
            TopEntryKind::Type(t) if t.name == def_name => {
                return Some(make_loc(cf, entry.span, def_name));
            }
            TopEntryKind::SpecFn(sf) if sf.name == def_name => {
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
            TopEntryKind::Component(c) => {
                if c.name == def_name {
                    return Some(make_loc(cf, entry.span, def_name));
                }
                for cm in &c.members {
                    if let CompMemberKind::Machine(m) = &cm.kind
                        && m.name == def_name
                    {
                        return Some(make_loc(cf, cm.span, def_name));
                    }
                }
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
    member: &str,
) -> Option<IdeLocation> {
    let cf = catalog.files.get(def_ns)?;
    for entry in &cf.file.entries {
        match (kind, &entry.kind) {
            (SymbolKind::Component, TopEntryKind::Component(c)) if c.name == def_name => {
                for cm in &c.members {
                    let hit = match &cm.kind {
                        CompMemberKind::Port(p) => p.name == member,
                        CompMemberKind::Machine(m) => m.name == member,
                        CompMemberKind::Macro(mac) => mac.name == member,
                    };
                    if hit {
                        return Some(make_loc(cf, cm.span, member));
                    }
                }
            }
            (SymbolKind::Schema, TopEntryKind::Schema(s)) if s.name == def_name => {
                for sm in &s.members {
                    if let SchemaMember::Column(col) = sm
                        && col.name == member
                    {
                        return Some(make_loc(cf, col.span, member));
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

fn render_item_hover(
    catalog: &Catalog,
    check: &CheckReport,
    def_ns: &str,
    def_name: &str,
    kind: SymbolKind,
) -> Option<String> {
    if let Some(cf) = catalog.files.get(def_ns) {
        for entry in &cf.file.entries {
            if let Some(md) = format_entry_hover(def_ns, entry, def_name) {
                return Some(md);
            }
        }
    }
    // Synthesized macro item fallback using expanded catalog + OriginSpan.
    let fqn = format!("{def_ns}::{def_name}");
    if let Some(origin) = check.expanded.origins.get(&fqn) {
        return Some(format!(
            "```faro\n{kind:?} {def_ns}::{def_name}\n```\n\nSynthesized by `{}!` at `{}` (`{}`).",
            origin.library_rule, origin.rel_path, origin.callsite_name
        ));
    }
    None
}

#[allow(clippy::too_many_lines)]
fn format_entry_hover(def_ns: &str, entry: &TopEntry, target_name: &str) -> Option<String> {
    let vis = render_vis_prefix(entry.vis.as_ref());
    let attrs: Vec<String> = entry.attrs.iter().map(render_attr).collect();
    let attr_prefix = if attrs.is_empty() {
        String::new()
    } else {
        format!("{}\n", attrs.join("\n"))
    };

    match &entry.kind {
        TopEntryKind::Datastore(d) if d.name == target_name => Some(format_md(
            &format!("{attr_prefix}{vis}datastore {}: {}", d.name, d.kind),
            def_ns,
            d.description.as_deref(),
        )),
        TopEntryKind::Assumption(a) if a.name == target_name => Some(format_md(
            &format!("{vis}assumption {}", a.name),
            def_ns,
            Some(&a.text),
        )),
        TopEntryKind::Assumptions(items) => items.iter().find(|a| a.name == target_name).map(|a| {
            let a_vis = render_vis_prefix(a.vis.as_ref());
            format_md(
                &format!("{a_vis}assumption {}", a.name),
                def_ns,
                Some(&a.text),
            )
        }),
        TopEntryKind::Schema(SchemaDecl {
            name,
            datastore,
            description,
            ..
        }) if name == target_name => {
            let ds = datastore
                .as_ref()
                .map_or_else(String::new, |p| format!(" @ {}", render_path(p)));
            Some(format_md(
                &format!("{attr_prefix}{vis}schema {name}{ds}"),
                def_ns,
                description.as_deref(),
            ))
        }
        TopEntryKind::Type(t) if t.name == target_name => Some(format_md(
            &format!(
                "{attr_prefix}{vis}type {} = {}",
                t.name,
                render_type_rhs(&t.rhs)
            ),
            def_ns,
            t.description.as_deref(),
        )),
        TopEntryKind::SpecFn(sf) if sf.name == target_name => Some(format_md(
            &format!(
                "{vis}spec fn {}({}) -> {}",
                sf.name,
                render_params(&sf.params),
                render_type_expr(&sf.ret)
            ),
            def_ns,
            sf.description.as_deref(),
        )),
        TopEntryKind::Lock(d) if d.name == target_name => Some(format_md(
            &format!("{vis}lock {}", d.name),
            def_ns,
            d.description.as_deref(),
        )),
        TopEntryKind::Obligation(d) if d.name == target_name => Some(format_md(
            &format!("{vis}obligation {}", d.name),
            def_ns,
            d.description.as_deref(),
        )),
        TopEntryKind::Source(d) if d.name == target_name => Some(format_md(
            &format!("{vis}source {}", d.name),
            def_ns,
            d.description.as_deref(),
        )),
        TopEntryKind::Invariant(inv) if inv.name == target_name => Some(format_md(
            &format!("{vis}invariant {}", inv.name),
            def_ns,
            inv.description.as_deref(),
        )),
        TopEntryKind::Component(ComponentDecl {
            name,
            description,
            members,
            ..
        }) => {
            if name == target_name {
                return Some(format_md(
                    &format!("{attr_prefix}{vis}component {name}"),
                    def_ns,
                    description.as_deref(),
                ));
            }
            for cm in members {
                if let CompMemberKind::Machine(m) = &cm.kind
                    && m.name == target_name
                {
                    return Some(render_machine_hover(def_ns, name, cm.vis.as_ref(), m));
                }
            }
            None
        }
        TopEntryKind::Flow(f) if f.name == target_name => Some(format_md(
            &format!(
                "{}flow {}({})",
                vis,
                f.name,
                render_field_path(&f.target.field_path)
            ),
            def_ns,
            f.description.as_deref(),
        )),
        TopEntryKind::Macro(mac) if mac.name == target_name => Some(format_md(
            &format!("{vis}{}! {}", render_path(&mac.path), mac.name),
            def_ns,
            None,
        )),
        _ => None,
    }
}

fn render_member_hover(
    catalog: &Catalog,
    check: &CheckReport,
    from_ns: &str,
    def_ns: &str,
    def_name: &str,
    kind: SymbolKind,
    member: &str,
) -> Option<String> {
    if kind == SymbolKind::Component
        && let Some(ps) = check
            .resolved
            .ports
            .get(def_ns)
            .and_then(|c| c.get(def_name))
            .and_then(|p| p.get(member))
        && !is_visible_to(&ps.vis, def_ns, from_ns)
    {
        return None;
    }

    let cf = catalog
        .files
        .get(def_ns)
        .or_else(|| check.expanded.catalog.files.get(def_ns))?;
    for entry in &cf.file.entries {
        match (kind, &entry.kind) {
            (SymbolKind::Component, TopEntryKind::Component(c)) if c.name == def_name => {
                for cm in &c.members {
                    match &cm.kind {
                        CompMemberKind::Port(p) if p.name == member => {
                            return Some(render_port_hover(def_ns, def_name, cm.vis.as_ref(), p));
                        }
                        CompMemberKind::Machine(m) if m.name == member => {
                            return Some(render_machine_hover(
                                def_ns,
                                def_name,
                                cm.vis.as_ref(),
                                m,
                            ));
                        }
                        _ => {}
                    }
                }
            }
            (SymbolKind::Schema, TopEntryKind::Schema(s)) if s.name == def_name => {
                for sm in &s.members {
                    if let SchemaMember::Column(col) = sm
                        && col.name == member
                    {
                        return Some(format!(
                            "```faro\n{}: {}\n```\n\nColumn of `{def_ns}::{def_name}`.",
                            col.name,
                            render_type_expr(&col.ty)
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn render_port_hover(
    def_ns: &str,
    comp_name: &str,
    vis: Option<&crate::syntax::ast::Visibility>,
    p: &PortDecl,
) -> String {
    let vis_s = render_vis_prefix(vis);
    let comp_kw = if p.compensation { "compensation " } else { "" };
    let ret = p
        .tail
        .ret
        .as_ref()
        .map_or_else(String::new, |t| format!(" -> {}", render_type_expr(t)));
    let mut sig = format!(
        "{vis_s}{comp_kw}port {}({}){ret}",
        p.name,
        render_params(&p.tail.params)
    );
    for clause in &p.tail.clauses {
        let _ = write!(sig, "\n  {}", render_port_clause(clause));
    }
    let desc = p.tail.body.as_ref().and_then(|items| {
        items.iter().find_map(|it| match it {
            crate::syntax::ast::PortBodyItem::Description(d) => Some(d.as_str()),
            _ => None,
        })
    });
    format_md(&sig, &format!("{def_ns}::{comp_name}"), desc)
}

fn render_machine_hover(
    def_ns: &str,
    comp_name: &str,
    vis: Option<&crate::syntax::ast::Visibility>,
    m: &MachineDecl,
) -> String {
    let vis_s = render_vis_prefix(vis);
    let desc = match &m.kind {
        MachineKind::Inline { members, .. } => members.iter().find_map(|mm| match mm {
            crate::syntax::ast::MachineMember::Description(d) => Some(d.as_str()),
            _ => None,
        }),
        MachineKind::Pattern(_) => None,
    };
    format_md(
        &format!("{vis_s}machine {}", m.name),
        &format!("{def_ns}::{comp_name}"),
        desc,
    )
}

fn render_type_rhs(rhs: &TypeRhs) -> String {
    match rhs {
        TypeRhs::Opaque => "opaque".to_owned(),
        TypeRhs::Distinct(ty) => format!("distinct {}", render_type_expr(ty)),
        TypeRhs::Alias(ty) => render_type_expr(ty),
    }
}

fn format_md(sig: &str, scope: &str, desc: Option<&str>) -> String {
    let mut out = format!("```faro\n{sig}\n```\n\n*Namespace:* `{scope}`");
    if let Some(raw) = desc {
        let clean = unquote_str(raw);
        if !clean.is_empty() {
            let _ = write!(out, "\n\n{clean}");
        }
    }
    out
}

fn unquote_str(raw: &str) -> &str {
    raw.strip_prefix("\"\"\"")
        .and_then(|s| s.strip_suffix("\"\"\""))
        .or_else(|| raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')))
        .unwrap_or(raw)
        .trim()
}

fn extract_cursor_target(source: &str, cursor: usize) -> Option<CursorTarget> {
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

    // Check if preceded by `.` (member access `Path::comp.port` or `schema.col`).
    if word_start > 0
        && bytes[word_start - 1] == b'.'
        && !(word_start >= 2 && bytes[word_start - 2] == b'.')
    {
        let mut lhs_start = word_start - 1;
        while lhs_start > 0 && (is_ident_byte(bytes[lhs_start - 1]) || bytes[lhs_start - 1] == b':')
        {
            lhs_start -= 1;
        }
        let lhs = source[lhs_start..word_start - 1].trim_matches(':');
        if !lhs.is_empty() {
            return Some(CursorTarget {
                path: lhs.to_owned(),
                member: Some(word.to_owned()),
                span: Span::new(word_start, word_end),
            });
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
        member: None,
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

/// Locates the declared namespace path span (e.g. `App::Security::Authentication`) immediately
/// following the `namespace` keyword in `source`.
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
