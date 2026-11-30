//! Speculative assumption addition (`add_assumptions`) across flow `concurrency(assumes: ...)`
//! clauses with namespace visibility and facade re-export resolution.

use std::collections::BTreeSet;

use crate::catalog::Catalog;
use crate::query::patch::PatchError;
use crate::syntax::ast::{
    AttrItem, AttrKey, AttrVal, Expr, FieldPath, Path, Ref, TopEntryKind, WildcardOp,
};

use super::assumptions::{collect_all_assumptions, resolve_assumption_targets};

#[allow(clippy::too_many_lines)]
pub(super) fn add_assumptions(
    catalog: &mut Catalog,
    default_ns: Option<&str>,
    to_add: &[String],
) -> Result<(), Vec<PatchError>> {
    let resolved = crate::check::e0_resolve::resolve_catalog(catalog);
    let resolved_fqns = resolve_assumption_targets(catalog, &resolved, default_ns, to_add)?;
    let all_asms = collect_all_assumptions(catalog);

    for (ns, cf) in &mut catalog.files {
        let mut applicable: Vec<Path> = Vec::new();
        for fqn in &resolved_fqns {
            let Some((def_ns, def_name, vis)) = all_asms.get(fqn) else {
                continue;
            };
            if def_ns == ns {
                applicable.push(Path {
                    segments: vec![def_name.clone()],
                });
                continue;
            }
            if !crate::query::is_visible_to(vis, def_ns, ns) {
                // Never inject an out-of-scope or `internal` assumption across namespace boundaries.
                continue;
            }
            // Check whether `ns` directly imported this symbol or aliases `def_ns`.
            if let Some(sym_table) = resolved.symbols.get(ns)
                && let Some((local_name, _)) = sym_table.iter().find(|(_, sym)| {
                    sym.kind == crate::check::e0_resolve::SymbolKind::Assumption
                        && sym.def_ns == *def_ns
                        && sym.def_name == *def_name
                })
            {
                applicable.push(Path {
                    segments: vec![local_name.clone()],
                });
                continue;
            }
            if let Some(aliases) = resolved.ns_aliases.get(ns) {
                if let Some((alias, _)) = aliases.iter().find(|(_, target)| *target == def_ns) {
                    applicable.push(Path {
                        segments: vec![alias.clone(), def_name.clone()],
                    });
                    continue;
                }
                // Also follow visible re-export facade namespaces aliased in `ns` (e.g. `Auth -> App::Security::Authentication`
                // re-exporting `OAuth::A_auth_clock_skew_bounded`).
                let mut added_via_facade = false;
                for (alias, alias_ns) in aliases {
                    if let Some(facade_syms) = resolved.symbols.get(alias_ns)
                        && let Some((exported_name, _)) = facade_syms.iter().find(|(_, sym)| {
                            sym.kind == crate::check::e0_resolve::SymbolKind::Assumption
                                && crate::query::is_visible_to(&sym.vis, alias_ns, ns)
                                && sym.def_ns == *def_ns
                                && sym.def_name == *def_name
                        })
                    {
                        applicable.push(Path {
                            segments: vec![alias.clone(), exported_name.clone()],
                        });
                        added_via_facade = true;
                        break;
                    }
                }
                if added_via_facade {
                    continue;
                }
            }
            // Fallback for files that reference foreign items directly via full FQN without an
            // `import` header: inject the full FQN path only when `resolve_item` resolves it
            // unambiguously to `(def_ns, def_name)` (preventing alias-prefix shadowing).
            let mut segments: Vec<String> = def_ns.split("::").map(str::to_owned).collect();
            segments.push(def_name.clone());
            let fqn_path = Path { segments };
            if resolved.resolve_item(ns, &fqn_path) == Some((def_ns.clone(), def_name.clone())) {
                applicable.push(fqn_path);
            }
        }
        if applicable.is_empty() {
            continue;
        }
        for entry in &mut cf.file.entries {
            let TopEntryKind::Flow(flow) = &mut entry.kind else {
                continue;
            };
            let canon = |p: &Path| -> String {
                if let Some((tns, tname)) = resolved.resolve_item(ns, p) {
                    return format!("{tns}::{tname}");
                }
                if p.segments.len() == 1 {
                    return format!("{ns}::{}", p.segments[0]);
                }
                p.segments.join("::")
            };
            let attrs = flow.concurrency.get_or_insert_with(Vec::new);
            if let Some(AttrItem::Named { value, .. }) = attrs.iter_mut().find(|a| {
                matches!(
                    a,
                    AttrItem::Named {
                        key: AttrKey::Word(k),
                        ..
                    } if k == "assumes"
                )
            }) {
                match value {
                    AttrVal::Expr(Expr::Ref(r)) => {
                        let existing_key = canon(&r.field_path.path);
                        let mut to_append = Vec::new();
                        let mut seen = BTreeSet::new();
                        seen.insert(existing_key);
                        for p in &applicable {
                            if seen.insert(canon(p)) {
                                to_append.push(AttrVal::Expr(Expr::Ref(Ref {
                                    field_path: FieldPath {
                                        path: p.clone(),
                                        fields: Vec::new(),
                                    },
                                    tag: None,
                                })));
                            }
                        }
                        if !to_append.is_empty() {
                            let mut items = vec![AttrVal::Expr(Expr::Ref(r.clone()))];
                            items.extend(to_append);
                            *value = AttrVal::List {
                                items,
                                suffix: None,
                            };
                        }
                    }
                    AttrVal::List { items, .. } => {
                        let mut existing: BTreeSet<String> = items
                            .iter()
                            .filter_map(|v| match v {
                                AttrVal::Expr(Expr::Ref(r)) => Some(canon(&r.field_path.path)),
                                _ => None,
                            })
                            .collect();
                        for p in &applicable {
                            if existing.insert(canon(p)) {
                                items.push(AttrVal::Expr(Expr::Ref(Ref {
                                    field_path: FieldPath {
                                        path: p.clone(),
                                        fields: Vec::new(),
                                    },
                                    tag: None,
                                })));
                            }
                        }
                    }
                    AttrVal::Wildcard(ws) => {
                        let add_keys: BTreeSet<String> = applicable.iter().map(&canon).collect();
                        let mut existing_adds = BTreeSet::new();
                        for (wop, paths) in &mut ws.ops {
                            if *wop == WildcardOp::Sub {
                                paths.retain(|p| !add_keys.contains(&canon(p)));
                            } else if *wop == WildcardOp::Add {
                                for p in paths.iter() {
                                    existing_adds.insert(canon(p));
                                }
                            }
                        }
                        ws.ops.retain(|(_, paths)| !paths.is_empty());
                        let new_adds: Vec<Path> = applicable
                            .iter()
                            .filter(|p| existing_adds.insert(canon(p)))
                            .cloned()
                            .collect();
                        if !new_adds.is_empty() {
                            ws.ops.push((WildcardOp::Add, new_adds));
                        }
                    }
                    _ => {}
                }
            } else {
                let items: Vec<AttrVal> = applicable
                    .iter()
                    .map(|p| {
                        AttrVal::Expr(Expr::Ref(Ref {
                            field_path: FieldPath {
                                path: p.clone(),
                                fields: Vec::new(),
                            },
                            tag: None,
                        }))
                    })
                    .collect();
                attrs.push(AttrItem::Named {
                    key: AttrKey::Word("assumes".to_owned()),
                    value: AttrVal::List {
                        items,
                        suffix: None,
                    },
                });
            }
        }
    }
    Ok(())
}
