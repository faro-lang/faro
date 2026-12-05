//! Context-aware, visibility-enforced completion engine for `.faro` v0.2 documents.

mod members;
mod scan;

use std::collections::BTreeMap;
use std::path::Path;

use faro_syntax::diag::{Span, Utf16Position};

use crate::v02::catalog::Catalog;
use crate::v02::check::CheckReport;
use crate::v02::check::e0_resolve::SymbolKind;
use crate::v02::expand::{LibraryAttrKind, library_signature};
use crate::v02::query::scoped::{ScopedSymbolHit, resolve_in_ns_scoped};

use super::workspace::OpenDocument;
use super::{CompletionItem, CompletionKind, TextEdit};
use members::{collect_import_completions, collect_member_completions, collect_tag_completions};
use scan::{
    BRACKET_ATTRS, BUILTIN_TYPE_LIST, BlockContext, COMP_KEYWORDS, DATASTORE_KEYWORDS,
    FLOW_KEYWORDS, MACHINE_KEYWORDS, MACRO_DECORATORS, PORT_KEYWORDS, RETURNS_KEYWORDS,
    SCHEMA_KEYWORDS, STD_LIB_ITEMS, STD_LIBRARIES, TOP_KEYWORDS, detect_block_context,
    detect_current_namespace, finalize_items, insert_item, is_type_position, scan_at_prefix,
    scan_bracket_attr_key, scan_colon_chain, scan_dot_chain, scan_ident_prefix, scan_import_line,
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

    // 1. Triggered `@decorator` / `@macro` completion.
    if let Some((start_byte, typed)) = scan_at_prefix(prefix_src) {
        let replace_range = doc
            .source_map
            .span_to_utf16(&doc.text, Span::new(start_byte, cursor));
        for &(label, detail) in MACRO_DECORATORS {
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

    // 2. Bracket attribute key completion (`[pk, auto_increment, reads: ...]`).
    if let Some((start_byte, typed)) = scan_bracket_attr_key(prefix_src) {
        let replace_range = doc
            .source_map
            .span_to_utf16(&doc.text, Span::new(start_byte, cursor));
        for &(label, detail) in BRACKET_ATTRS {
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
                        sort_priority: 2,
                    },
                );
            }
        }
        return finalize_items(items);
    }

    // 3. Tag literal completion (`'Tag'`).
    if let Some((start_byte, typed)) = scan_tag_trigger(prefix_src) {
        let replace_range = doc
            .source_map
            .span_to_utf16(&doc.text, Span::new(start_byte, cursor));
        collect_tag_completions(
            &mut items,
            typed,
            replace_range,
            current_ns.as_deref(),
            ctx,
            doc,
        );
        return finalize_items(items);
    }

    // 4. `import` / `use` / `namespace` line completion.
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

    // 5. Member dot completion (`db.schema`, `db.schema.col`, `comp.port`, `input.param`).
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

    // 6. Namespace qualifier completion (`Path::partial`).
    if let Some((qual_path, partial)) = scan_colon_chain(prefix_src) {
        collect_qualified_completions(&mut items, &qual_path, &partial, current_ns.as_deref(), ctx);
        return finalize_items(items);
    }

    let partial = scan_ident_prefix(prefix_src);
    let block = detect_block_context(prefix_src);

    // 7. Macro header key / keyword-value completions driven by `LibrarySignature`.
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

    // 8. Type position vs block-scoped keywords + visible in-scope symbols.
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
        BlockContext::Datastore => DATASTORE_KEYWORDS,
        BlockContext::Schema => SCHEMA_KEYWORDS,
        BlockContext::Component => COMP_KEYWORDS,
        BlockContext::Port => PORT_KEYWORDS,
        BlockContext::Returns => RETURNS_KEYWORDS,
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
                        SymbolKind::Type
                            | SymbolKind::Struct
                            | SymbolKind::Datastore
                            | SymbolKind::NamespaceAlias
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
pub(super) fn collect_qualified_completions(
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
