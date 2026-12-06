//! Rich Markdown hover card generator for `.faro` v0.2 declarations, nested `db.schema[.col]`,
//! `comp.port`, `comp.Machine`, `relaxations`, built-in `@message`/`@webhook` macros, and
//! `OriginSpan` provenance (pre-split from `navigation.rs` per `R3`).

use std::fmt::Write as _;
use std::path::Path;

use faro_syntax::diag::Utf16Position;
use faro_syntax::fmt::{
    render_attr_item, render_expr, render_field_path, render_path, render_type_expr,
};
use faro_syntax::syntax::ast::{
    AttrItem, CompMemberKind, ComponentDecl, MachineDecl, PortDecl, SchemaDecl, SchemaMemberKind,
    TopEntry, TopEntryKind, Visibility,
};

use crate::catalog::Catalog;
use crate::check::CheckReport;
use crate::check::e0_resolve::SymbolKind;
use crate::expand::library_signature;
use crate::query::scoped::{ScopedSymbolHit, all_viewers_visible, resolve_in_ns_scoped};

use super::HoverInfo;
use super::navigation::{extract_cursor_target, render_param_list, render_type_rhs};
use super::workspace::OpenDocument;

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
        let mut md = format!("```faro\n@{rule}(...)\n```\n\n**Attributes:**\n");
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

    // Member hover (`db.schema`, `db.schema.col`, `comp.port`, `comp.Machine`, `struct.field`).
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
        let md = render_member_hover(
            catalog,
            check,
            &from_ns,
            &def_ns,
            &def_name,
            kind,
            &target.members,
            &req_viewers,
        )?;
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
        _ => render_local_component_member_hover(catalog, check, &from_ns, cursor, &target.path)
            .map(|md| HoverInfo {
                markdown: md,
                range,
            }),
    }
}

fn render_local_component_member_hover(
    catalog: &Catalog,
    check: &CheckReport,
    ns: &str,
    cursor: usize,
    member_name: &str,
) -> Option<String> {
    let cf = catalog.files.get(ns)?;
    let enclosing_comp = cf.file.entries.iter().find_map(|entry| {
        if entry.span.start <= cursor
            && cursor <= entry.span.end
            && let TopEntryKind::Component(c) = &entry.kind
        {
            Some(c.name.as_str())
        } else {
            None
        }
    })?;
    find_member_hover_in_file(
        cf,
        ns,
        enclosing_comp,
        SymbolKind::Component,
        &[member_name.to_owned()],
    )
    .or_else(|| {
        check.expanded.catalog.files.get(ns).and_then(|ecf| {
            find_member_hover_in_file(
                ecf,
                ns,
                enclosing_comp,
                SymbolKind::Component,
                &[member_name.to_owned()],
            )
        })
    })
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
    let fqn = format!("{def_ns}::{def_name}");
    if let Some(origin) = check.expanded.origins.get(&fqn) {
        return Some(format!(
            "```faro\n{kind:?} {def_ns}::{def_name}\n```\n\nSynthesized by `@{}` at `{}` (`{}`).",
            origin.library_rule, origin.rel_path, origin.callsite_name
        ));
    }
    None
}

#[allow(clippy::too_many_lines)]
fn format_entry_hover(def_ns: &str, entry: &TopEntry, target_name: &str) -> Option<String> {
    let vis = render_vis_prefix(entry.vis.as_ref());
    let attr_prefix = format_bracket_prefix(&entry.bracket_attrs);
    let desc = entry.description.as_deref();

    match &entry.kind {
        TopEntryKind::Datastore(d) if d.name == target_name => Some(format_md(
            &format!("{attr_prefix}{vis}datastore {}: {}", d.name, d.kind),
            def_ns,
            desc,
        )),
        TopEntryKind::Relaxations(rel) => {
            rel.entries.iter().find(|r| r.name == target_name).map(|r| {
                let r_vis = render_vis_prefix(r.vis.as_ref());
                format_md(
                    &format!("{r_vis}relaxation {}", r.name),
                    def_ns,
                    Some(&r.text),
                )
            })
        }
        TopEntryKind::Struct(st) if st.name == target_name => Some(format_md(
            &format!("{attr_prefix}{vis}struct {}", st.name),
            def_ns,
            desc,
        )),
        TopEntryKind::Type(t) if t.name == target_name => Some(format_md(
            &format!(
                "{attr_prefix}{vis}type {} = {}",
                t.name,
                render_type_rhs(&t.rhs)
            ),
            def_ns,
            desc,
        )),
        TopEntryKind::ExternFn(ef) if ef.name == target_name => Some(format_md(
            &format!(
                "{vis}extern fn {}({}) -> {}",
                ef.name,
                render_param_list(&ef.params),
                render_type_expr(&ef.ret)
            ),
            def_ns,
            desc,
        )),
        TopEntryKind::Lock(d) if d.name == target_name => Some(format_md(
            &format!("{attr_prefix}{vis}lock {}", d.name),
            def_ns,
            desc,
        )),
        TopEntryKind::Obligation(d) if d.name == target_name => Some(format_md(
            &format!("{attr_prefix}{vis}obligation {}", d.name),
            def_ns,
            desc,
        )),
        TopEntryKind::Source(d) if d.name == target_name => Some(format_md(
            &format!("{attr_prefix}{vis}source {}", d.name),
            def_ns,
            desc,
        )),
        TopEntryKind::Invariant(inv) if inv.name == target_name => Some(format_md(
            &format!("{attr_prefix}{vis}invariant {}", inv.name),
            def_ns,
            desc,
        )),
        TopEntryKind::Machine(m) if m.name == target_name => Some(render_machine_hover(
            def_ns,
            None,
            entry.vis.as_ref(),
            &entry.bracket_attrs,
            m,
            desc,
        )),
        TopEntryKind::Component(ComponentDecl { name, .. }) if name == target_name => Some(
            format_md(&format!("{attr_prefix}{vis}component {name}"), def_ns, desc),
        ),
        TopEntryKind::Flow(f) if f.name == target_name => Some(format_md(
            &format!(
                "{attr_prefix}{vis}flow {} for {}",
                f.name,
                render_field_path(&f.target)
            ),
            def_ns,
            desc,
        )),
        TopEntryKind::Macro(mac) if mac.name == target_name => Some(format_md(
            &format!("{vis}@{} {}", mac.path.join("::"), mac.name),
            def_ns,
            desc,
        )),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn render_member_hover(
    catalog: &Catalog,
    check: &CheckReport,
    from_ns: &str,
    def_ns: &str,
    def_name: &str,
    kind: SymbolKind,
    members: &[String],
    required_viewers: &[String],
) -> Option<String> {
    let first = members.first()?;
    if kind == SymbolKind::Component {
        if let Some(ps) = check
            .resolved
            .ports
            .get(def_ns)
            .and_then(|c| c.get(def_name))
            .and_then(|p| p.get(first))
            && !all_viewers_visible(&ps.vis, def_ns, required_viewers, Some(from_ns), false)
        {
            return None;
        }
        let mkey = format!("{def_name}.{first}");
        if let Some(ms) = check
            .resolved
            .machines
            .get(def_ns)
            .and_then(|m| m.get(&mkey))
            && !all_viewers_visible(
                &ms.effective_vis,
                def_ns,
                required_viewers,
                Some(from_ns),
                false,
            )
        {
            return None;
        }
    }
    if kind == SymbolKind::Datastore {
        let skey = format!("{def_name}.{first}");
        if let Some(ss) = check
            .resolved
            .schemas
            .get(def_ns)
            .and_then(|m| m.get(&skey))
            && !all_viewers_visible(
                &ss.effective_vis,
                def_ns,
                required_viewers,
                Some(from_ns),
                false,
            )
        {
            return None;
        }
    }

    if let Some(cf) = catalog.files.get(def_ns)
        && let Some(md) = find_member_hover_in_file(cf, def_ns, def_name, kind, members)
    {
        return Some(md);
    }
    let ecf = check.expanded.catalog.files.get(def_ns)?;
    find_member_hover_in_file(ecf, def_ns, def_name, kind, members)
}

fn find_member_hover_in_file(
    cf: &crate::catalog::CatalogFile,
    def_ns: &str,
    def_name: &str,
    kind: SymbolKind,
    members: &[String],
) -> Option<String> {
    let first = members.first()?;
    for entry in &cf.file.entries {
        match (kind, &entry.kind) {
            (SymbolKind::Component, TopEntryKind::Component(c)) if c.name == def_name => {
                for cm in &c.members {
                    match &cm.kind {
                        CompMemberKind::Port(p) if p.name == *first => {
                            return Some(render_port_hover(
                                def_ns,
                                def_name,
                                cm.vis.as_ref(),
                                &cm.bracket_attrs,
                                p,
                                cm.description.as_deref(),
                            ));
                        }
                        CompMemberKind::Machine(m) if m.name == *first => {
                            return Some(render_machine_hover(
                                def_ns,
                                Some(def_name),
                                cm.vis.as_ref(),
                                &cm.bracket_attrs,
                                m,
                                cm.description.as_deref(),
                            ));
                        }
                        _ => {}
                    }
                }
            }
            (SymbolKind::Datastore, TopEntryKind::Datastore(d)) if d.name == def_name => {
                for s in &d.schemas {
                    if s.name != *first {
                        continue;
                    }
                    if let Some(col_name) = members.get(1) {
                        for sm in &s.members {
                            if let SchemaMemberKind::Column(col) = &sm.kind
                                && col.name == *col_name
                            {
                                let attr_p = format_bracket_prefix(&sm.bracket_attrs);
                                return Some(format_md(
                                    &format!("{attr_p}{}: {}", col.name, render_type_expr(&col.ty)),
                                    &format!("{def_ns}::{def_name}.{}", s.name),
                                    sm.description.as_deref(),
                                ));
                            }
                        }
                        return None;
                    }
                    return Some(render_schema_hover(def_ns, def_name, s));
                }
            }
            (SymbolKind::Struct, TopEntryKind::Struct(st)) if st.name == def_name => {
                for f in &st.fields {
                    if f.name == *first {
                        return Some(format_md(
                            &format!("{}: {}", f.name, render_type_expr(&f.ty)),
                            &format!("{def_ns}::{def_name}"),
                            f.description.as_deref(),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn render_schema_hover(def_ns: &str, ds_name: &str, s: &SchemaDecl) -> String {
    let vis_s = render_vis_prefix(s.vis.as_ref());
    let attr_p = format_bracket_prefix(&s.bracket_attrs);
    format_md(
        &format!("{attr_p}{vis_s}schema {}", s.name),
        &format!("{def_ns}::{ds_name}"),
        s.description.as_deref(),
    )
}

fn render_port_hover(
    def_ns: &str,
    comp_name: &str,
    vis: Option<&Visibility>,
    attrs: &[AttrItem],
    p: &PortDecl,
    desc: Option<&str>,
) -> String {
    let vis_s = render_vis_prefix(vis);
    let attr_p = format_bracket_prefix(attrs);
    let mut sig = format!(
        "{attr_p}{vis_s}port {}({})",
        p.name,
        render_param_list(&p.params)
    );
    if let Some(body) = &p.body {
        if let Some(req) = &body.requires {
            let _ = write!(sig, "\n  requires: {}", render_expr(req));
        }
        if let Some(ret) = &body.returns {
            if let Some(ok) = &ret.ok {
                let _ = write!(sig, "\n  ok: {}", render_type_expr(&ok.ty));
            }
            if let Some(le) = &ret.logic_err {
                let tags: Vec<&str> = le.iter().map(|o| o.tag.as_str()).collect();
                let _ = write!(sig, "\n  logic_err: [{}]", tags.join(", "));
            }
            if let Some(ee) = &ret.env_err {
                let tags: Vec<&str> = ee.iter().map(|o| o.tag.as_str()).collect();
                let _ = write!(sig, "\n  env_err: [{}]", tags.join(", "));
            }
        }
        if let Some(ens) = &body.ensures {
            let _ = write!(sig, "\n  ensures: {}", render_expr(ens));
        }
    }
    format_md(&sig, &format!("{def_ns}::{comp_name}"), desc)
}

fn render_machine_hover(
    def_ns: &str,
    comp_name: Option<&str>,
    vis: Option<&Visibility>,
    attrs: &[AttrItem],
    m: &MachineDecl,
    desc: Option<&str>,
) -> String {
    let vis_s = render_vis_prefix(vis);
    let attr_p = format_bracket_prefix(attrs);
    let scope = comp_name.map_or_else(|| def_ns.to_owned(), |c| format!("{def_ns}::{c}"));
    format_md(&format!("{attr_p}{vis_s}machine {}", m.name), &scope, desc)
}

fn format_bracket_prefix(attrs: &[AttrItem]) -> String {
    if attrs.is_empty() {
        String::new()
    } else {
        let items: Vec<String> = attrs.iter().map(render_attr_item).collect();
        format!("[{}]\n", items.join(", "))
    }
}

fn render_vis_prefix(vis: Option<&Visibility>) -> String {
    match vis {
        Some(Visibility::Pub) => "pub ".to_owned(),
        Some(Visibility::PubParent) => "pub(parent) ".to_owned(),
        Some(Visibility::PubIn(p)) => format!("pub(in {}) ", render_path(p)),
        Some(Visibility::Internal) | None => String::new(),
    }
}

fn format_md(sig: &str, scope: &str, desc: Option<&str>) -> String {
    let mut out = format!("```faro\n{sig}\n```\n\n*Scope:* `{scope}`");
    if let Some(text) = desc {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            let _ = write!(out, "\n\n{trimmed}");
        }
    }
    out
}
