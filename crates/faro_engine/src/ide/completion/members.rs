//! Member dot, tag literal, and import/use completion helpers for `.faro` v0.2
//! (split from `completion/mod.rs` to stay `<= 800` non-test LOC).

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::Utf16Range;
use faro_syntax::fmt::render_type_expr;
use faro_syntax::syntax::ast::{
    CompMemberKind, ComponentDecl, File, MachineMember, MachineTail, Param, SchemaMemberKind,
    TopEntryKind, TransitionRhs, TransitionTarget,
};

use crate::catalog::Catalog;
use crate::check::CheckReport;
use crate::check::e0_resolve::SymbolKind;
use crate::query::scoped::{ScopedSymbolHit, all_viewers_visible, resolve_in_ns_scoped};

use super::super::navigation::render_param_list;
use super::super::workspace::OpenDocument;
use super::super::{CompletionItem, CompletionKind, TextEdit};
use super::collect_qualified_completions;
use super::scan::{STD_LIBRARIES, insert_item, simple_item};

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn collect_member_completions(
    items: &mut BTreeMap<String, CompletionItem>,
    lhs_chain: &str,
    partial: &str,
    current_ns: Option<&str>,
    ctx: Option<(&Catalog, &CheckReport)>,
    doc: &OpenDocument,
    cursor: usize,
) {
    if lhs_chain == "input"
        && let Some((_, _, file)) = &doc.last_good
        && let Some(params) = enclosing_port_params(file, cursor)
    {
        for p in params {
            if p.name.starts_with(partial) {
                let detail = p.ty.as_ref().map(render_type_expr);
                insert_item(
                    items,
                    simple_item(&p.name, CompletionKind::Field, detail, 0),
                );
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

    if let Some((base_lhs, mid)) = lhs_chain.split_once('.') {
        let ScopedSymbolHit::Item {
            def_ns,
            def_name,
            kind,
            req_viewers,
            ..
        } = resolve_in_ns_scoped(resolved, from_ns, base_lhs, Some(from_ns))
        else {
            return;
        };
        match kind {
            SymbolKind::Datastore => {
                let skey = format!("{def_name}.{mid}");
                if let Some(ss) = resolved.schemas.get(&def_ns).and_then(|m| m.get(&skey))
                    && all_viewers_visible(
                        &ss.effective_vis,
                        &def_ns,
                        &req_viewers,
                        Some(from_ns),
                        false,
                    )
                {
                    for (col_name, ty) in &ss.columns {
                        if col_name.starts_with(partial) {
                            insert_item(
                                items,
                                simple_item(
                                    col_name,
                                    CompletionKind::Field,
                                    Some(render_type_expr(ty)),
                                    0,
                                ),
                            );
                        }
                    }
                }
            }
            SymbolKind::Component => {
                let mkey = format!("{def_name}.{mid}");
                if let Some(ms) = resolved.machines.get(&def_ns).and_then(|m| m.get(&mkey))
                    && all_viewers_visible(
                        &ms.effective_vis,
                        &def_ns,
                        &req_viewers,
                        Some(from_ns),
                        false,
                    )
                {
                    collect_machine_member_completions(
                        items,
                        catalog,
                        &def_ns,
                        Some(&def_name),
                        mid,
                        partial,
                    );
                }
            }
            _ => {}
        }
        return;
    }

    let ScopedSymbolHit::Item {
        def_ns,
        def_name,
        kind,
        req_viewers,
        ..
    } = resolve_in_ns_scoped(resolved, from_ns, lhs_chain, Some(from_ns))
    else {
        return;
    };

    match kind {
        SymbolKind::Component => {
            if let Some(ports) = resolved.ports.get(&def_ns).and_then(|c| c.get(&def_name)) {
                for (port_name, ps) in ports {
                    if port_name.starts_with(partial)
                        && all_viewers_visible(&ps.vis, &def_ns, &req_viewers, Some(from_ns), false)
                    {
                        let detail = format_port_detail(catalog, &def_ns, &def_name, port_name)
                            .or_else(|| {
                                format_port_detail(
                                    &check.expanded.catalog,
                                    &def_ns,
                                    &def_name,
                                    port_name,
                                )
                            });
                        insert_item(
                            items,
                            simple_item(port_name, CompletionKind::Method, detail, 0),
                        );
                    }
                }
            }
            if let Some(machines) = resolved.machines.get(&def_ns) {
                for ms in machines.values() {
                    if ms.owner_comp.as_deref() == Some(def_name.as_str())
                        && ms.name.starts_with(partial)
                        && all_viewers_visible(
                            &ms.effective_vis,
                            &def_ns,
                            &req_viewers,
                            Some(from_ns),
                            false,
                        )
                    {
                        insert_item(
                            items,
                            simple_item(
                                &ms.name,
                                CompletionKind::Enum,
                                Some(format!("machine {def_ns}::{def_name}.{}", ms.name)),
                                1,
                            ),
                        );
                    }
                }
            }
        }
        SymbolKind::Datastore => {
            if let Some(schemas) = resolved.schemas.get(&def_ns) {
                for ss in schemas.values() {
                    if ss.datastore == def_name
                        && ss.name.starts_with(partial)
                        && all_viewers_visible(
                            &ss.effective_vis,
                            &def_ns,
                            &req_viewers,
                            Some(from_ns),
                            false,
                        )
                    {
                        insert_item(
                            items,
                            simple_item(
                                &ss.name,
                                CompletionKind::Struct,
                                Some(format!("schema {def_ns}::{def_name}.{}", ss.name)),
                                0,
                            ),
                        );
                    }
                }
            }
        }
        SymbolKind::Struct => {
            if let Some(cf) = catalog.files.get(&def_ns) {
                for entry in &cf.file.entries {
                    if let TopEntryKind::Struct(st) = &entry.kind
                        && st.name == def_name
                    {
                        for f in &st.fields {
                            if f.name.starts_with(partial) {
                                insert_item(
                                    items,
                                    simple_item(
                                        &f.name,
                                        CompletionKind::Field,
                                        Some(render_type_expr(&f.ty)),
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
            collect_machine_member_completions(items, catalog, &def_ns, None, &def_name, partial);
        }
        _ => {}
    }
}

fn collect_machine_member_completions(
    items: &mut BTreeMap<String, CompletionItem>,
    catalog: &Catalog,
    def_ns: &str,
    owner_comp: Option<&str>,
    machine_name: &str,
    partial: &str,
) {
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
    let Some(cf) = catalog.files.get(def_ns) else {
        return;
    };
    for entry in &cf.file.entries {
        match (owner_comp, &entry.kind) {
            (Some(cname), TopEntryKind::Component(comp)) if comp.name == cname => {
                for cm in &comp.members {
                    if let CompMemberKind::Machine(mc) = &cm.kind
                        && mc.name == machine_name
                        && let MachineTail::Inline { members, .. } = &mc.tail
                    {
                        for mm in members {
                            if let MachineMember::Counter(c) = mm
                                && c.name.starts_with(partial)
                            {
                                insert_item(
                                    items,
                                    simple_item(
                                        &c.name,
                                        CompletionKind::Variable,
                                        Some(render_type_expr(&c.ty)),
                                        0,
                                    ),
                                );
                            }
                        }
                    }
                }
            }
            (None, TopEntryKind::Machine(mc)) if mc.name == machine_name => {
                if let MachineTail::Inline { members, .. } = &mc.tail {
                    for mm in members {
                        if let MachineMember::Counter(c) = mm
                            && c.name.starts_with(partial)
                        {
                            insert_item(
                                items,
                                simple_item(
                                    &c.name,
                                    CompletionKind::Variable,
                                    Some(render_type_expr(&c.ty)),
                                    0,
                                ),
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

pub(super) fn collect_tag_completions(
    items: &mut BTreeMap<String, CompletionItem>,
    typed: &str,
    replace_range: Utf16Range,
    current_ns: Option<&str>,
    ctx: Option<(&Catalog, &CheckReport)>,
    doc: &OpenDocument,
) {
    let mut tags: BTreeSet<String> = BTreeSet::new();
    let raw_prefix = typed.trim_start_matches('\'');

    if let Some((_, _, file)) = &doc.last_good {
        collect_file_tags(file, &mut tags);
    }
    if let (Some(from_ns), Some((_, check))) = (current_ns, ctx)
        && let Some(comps) = check.resolved.ports.get(from_ns)
    {
        for ports in comps.values() {
            for ps in ports.values() {
                for t in &ps.logic_err {
                    tags.insert(t.clone());
                }
                for t in &ps.env_err {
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
        insert_item(
            items,
            CompletionItem {
                label: quoted.clone(),
                kind: CompletionKind::EnumMember,
                detail: Some("Tag literal".to_owned()),
                documentation: None,
                insert_text: None,
                text_edit: Some(TextEdit {
                    range: replace_range,
                    new_text: quoted,
                }),
                sort_priority: 0,
            },
        );
    }
}

pub(super) fn collect_import_completions(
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

fn collect_file_tags(file: &File, out: &mut BTreeSet<String>) {
    for entry in &file.entries {
        match &entry.kind {
            TopEntryKind::Component(comp) => {
                for cm in &comp.members {
                    match &cm.kind {
                        CompMemberKind::Port(p) => {
                            if let Some(ret) = p.body.as_ref().and_then(|b| b.returns.as_ref()) {
                                if let Some(le) = &ret.logic_err {
                                    for o in le {
                                        out.insert(o.tag.clone());
                                    }
                                }
                                if let Some(ee) = &ret.env_err {
                                    for o in ee {
                                        out.insert(o.tag.clone());
                                    }
                                }
                            }
                        }
                        CompMemberKind::Machine(mc) => collect_machine_tags(&mc.tail, out),
                        CompMemberKind::Macro(_) => {}
                    }
                }
            }
            TopEntryKind::Machine(mc) => collect_machine_tags(&mc.tail, out),
            TopEntryKind::Datastore(ds) => {
                for s in &ds.schemas {
                    for m in &s.members {
                        if let SchemaMemberKind::Column(c) = &m.kind
                            && let faro_syntax::syntax::ast::BaseType::Enum(tags) = &c.ty.base
                        {
                            for t in tags {
                                out.insert(t.clone());
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn collect_machine_tags(tail: &MachineTail, out: &mut BTreeSet<String>) {
    if let MachineTail::Inline { members, .. } = tail {
        for mm in members {
            if let MachineMember::Transition(tr) = mm {
                for s in &tr.from {
                    out.insert(s.clone());
                }
                match &tr.rhs {
                    TransitionRhs::Normal {
                        to: TransitionTarget::Tag(t),
                        ..
                    } => {
                        out.insert(t.clone());
                    }
                    TransitionRhs::Uncertain { outcomes, .. } => {
                        for o in outcomes {
                            out.insert(o.clone());
                        }
                    }
                    TransitionRhs::Normal {
                        to: TransitionTarget::SelfState,
                        ..
                    } => {}
                }
            }
        }
    }
}

fn enclosing_port_params(file: &File, cursor: usize) -> Option<&[Param]> {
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
                    return Some(&p.params);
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
                        .body
                        .as_ref()
                        .and_then(|b| b.returns.as_ref())
                        .and_then(|r| r.ok.as_ref())
                        .map_or_else(|| "void".to_owned(), |ok| render_type_expr(&ok.ty));
                    return Some(format!("({}) -> {ret}", render_param_list(&p.params)));
                }
            }
        }
    }
    None
}
