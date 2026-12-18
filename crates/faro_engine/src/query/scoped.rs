//! Scoped visibility and multi-hop namespace-alias resolution helpers shared by `v02::query`
//! (`slice`, `patch`, `what_if`, `packet`, `render`).

use std::collections::BTreeSet;

use faro_syntax::syntax::ast::Visibility;

use crate::check::e0_resolve::{ResolvedCatalog, SymbolKind};

/// Checks whether a symbol with visibility `vis` declared in `def_ns` is visible from `use_ns`.
#[must_use]
pub fn is_visible_to(vis: &Visibility, def_ns: &str, use_ns: &str) -> bool {
    if def_ns == use_ns {
        return true;
    }
    match vis {
        Visibility::Pub => true,
        Visibility::Internal => false,
        Visibility::PubParent => {
            let parent = def_ns.rsplit_once("::").map_or(def_ns, |(p, _)| p);
            use_ns == parent || use_ns.starts_with(&format!("{parent}::"))
        }
        Visibility::PubIn(path) => {
            let scope = path.segments.join("::");
            use_ns == scope || use_ns.starts_with(&format!("{scope}::"))
        }
    }
}

fn scoped_prefix(vis: &Visibility, def_ns: &str) -> Option<String> {
    match vis {
        Visibility::PubParent => {
            let parent = def_ns.rsplit_once("::").map_or(def_ns, |(p, _)| p);
            Some(parent.to_owned())
        }
        Visibility::PubIn(path) => Some(path.segments.join("::")),
        Visibility::Pub | Visibility::Internal => None,
    }
}

fn is_scope_within(narrow: &str, broad: &str) -> bool {
    narrow == broad
        || narrow
            .strip_prefix(broad)
            .is_some_and(|rest| rest.starts_with("::"))
}

/// Computes the narrower of two visibilities within `def_ns` (used for effective visibility of
/// component members and nested datastore schemas).
#[must_use]
pub fn narrower_vis(a: &Visibility, b: &Visibility, def_ns: &str) -> Visibility {
    match (a, b) {
        (Visibility::Internal, _) | (_, Visibility::Internal) => Visibility::Internal,
        (Visibility::Pub, other) | (other, Visibility::Pub) => other.clone(),
        _ => match (scoped_prefix(a, def_ns), scoped_prefix(b, def_ns)) {
            (Some(pa), Some(pb)) => {
                if is_scope_within(&pa, &pb) {
                    a.clone()
                } else if is_scope_within(&pb, &pa) {
                    b.clone()
                } else {
                    Visibility::Internal
                }
            }
            _ => Visibility::Internal,
        },
    }
}

/// Three-way outcome for namespace-scoped query lookups (`Found`, `Denied`, or `NotBound`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScopedLookup<T> {
    /// Target resolved and is visible to all required viewers.
    Found(T),
    /// Target exists but is hidden by visibility rules.
    Denied,
    /// Target is not bound in the namespace.
    NotBound,
}

/// Checks visibility across all intermediate re-export hops and `viewer_ns`.
///
/// When `viewer_ns` is `None` and `require_global_pub` is `true`, requires `Visibility::Pub`.
#[must_use]
pub fn all_viewers_visible(
    vis: &Visibility,
    def_ns: &str,
    req_viewers: &[String],
    viewer_ns: Option<&str>,
    require_global_pub: bool,
) -> bool {
    req_viewers.iter().all(|h| is_visible_to(vis, def_ns, h))
        && viewer_ns.map_or(!require_global_pub || *vis == Visibility::Pub, |v| {
            is_visible_to(vis, def_ns, v)
        })
}

/// Result of resolving `(start_ns, item)` through zero or more `NamespaceAlias` hops and/or
/// `pub import` re-export bindings while enforcing visibility across every hop and `viewer_ns`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScopedSymbolHit {
    /// Resolved to a canonical non-alias symbol `(def_ns, def_name, kind)`.
    Item {
        /// Defining namespace.
        def_ns: String,
        /// Defining symbol name.
        def_name: String,
        /// Symbol kind.
        kind: SymbolKind,
        /// Intermediate viewer namespaces whose visibility must also hold on accessed members/nodes.
        req_viewers: Vec<String>,
        /// True when resolved via any cross-namespace re-export or `NamespaceAlias` hop.
        via_cross_ns: bool,
    },
    /// Resolved to a `NamespaceAlias` targeting `target_ns`.
    Namespace {
        /// Target namespace FQN.
        target_ns: String,
        /// Intermediate viewer namespaces.
        req_viewers: Vec<String>,
    },
    /// Macro-synthesized child `head::tail` where `head` is re-exported from `(def_ns, def_name)`.
    MacroChild {
        /// Defining namespace.
        def_ns: String,
        /// Macro callsite name.
        def_name: String,
        /// Child suffix after `::`.
        tail: String,
        /// Intermediate viewer namespaces.
        req_viewers: Vec<String>,
    },
    /// Peeled one or more valid `NamespaceAlias` hops, leaving an unbound tail in `eff_ns`.
    PeeledUnbound {
        /// Effective namespace after peeling aliases.
        eff_ns: String,
        /// Remaining item name.
        eff_item: String,
        /// Hop namespaces traversed.
        hops: Vec<String>,
    },
    /// Target was bound in `start_ns` (or along an alias chain) but failed visibility or cycle checks.
    Inaccessible,
    /// Target is not bound in `start_ns`.
    NotBound,
}

/// Canonical single-source resolver for qualified `(start_ns, item)` lookups across `slice`,
/// `patch`, and `what_if`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn resolve_in_ns_scoped(
    resolved: &ResolvedCatalog,
    start_ns: &str,
    item: &str,
    viewer_ns: Option<&str>,
) -> ScopedSymbolHit {
    let Ok((eff_ns, eff_item, hops)) = peel_ns_alias_chain(resolved, start_ns, item, viewer_ns)
    else {
        return ScopedSymbolHit::Inaccessible;
    };
    let peeled = !hops.is_empty();

    if let Some(sym) = resolved.symbols.get(&eff_ns).and_then(|t| t.get(&eff_item)) {
        let is_alias = sym.kind == SymbolKind::NamespaceAlias;
        let is_cross_ns = sym.def_ns != eff_ns;
        let sym_vis_ok = if is_alias || is_cross_ns {
            if !peeled && viewer_ns == Some(eff_ns.as_str()) {
                true
            } else {
                sym.vis != Visibility::Internal
                    && all_viewers_visible(&sym.vis, &eff_ns, &hops, viewer_ns, true)
            }
        } else {
            all_viewers_visible(&sym.vis, &eff_ns, &hops, viewer_ns, peeled)
        };
        if !sym_vis_ok {
            return ScopedSymbolHit::Inaccessible;
        }
        if is_alias {
            let mut req_viewers = Vec::with_capacity(hops.len() + 1);
            req_viewers.push(eff_ns);
            req_viewers.extend(hops);
            return ScopedSymbolHit::Namespace {
                target_ns: sym.def_ns.clone(),
                req_viewers,
            };
        }
        if is_cross_ns {
            let def_ok = resolved
                .item_visibility(&sym.def_ns, &sym.def_name)
                .is_some_and(|dv| {
                    is_visible_to(dv, &sym.def_ns, &eff_ns)
                        && all_viewers_visible(dv, &sym.def_ns, &hops, viewer_ns, true)
                });
            if !def_ok {
                return ScopedSymbolHit::Inaccessible;
            }
            let mut req_viewers = Vec::with_capacity(hops.len() + 1);
            req_viewers.push(eff_ns);
            req_viewers.extend(hops);
            return ScopedSymbolHit::Item {
                def_ns: sym.def_ns.clone(),
                def_name: sym.def_name.clone(),
                kind: sym.kind,
                req_viewers,
                via_cross_ns: true,
            };
        }
        return ScopedSymbolHit::Item {
            def_ns: sym.def_ns.clone(),
            def_name: sym.def_name.clone(),
            kind: sym.kind,
            req_viewers: hops,
            via_cross_ns: peeled,
        };
    }

    if let Some(ms) = resolved
        .machines
        .get(&eff_ns)
        .and_then(|m| m.get(&eff_item))
    {
        if all_viewers_visible(&ms.effective_vis, &eff_ns, &hops, viewer_ns, peeled) {
            return ScopedSymbolHit::Item {
                def_ns: eff_ns,
                def_name: eff_item,
                kind: SymbolKind::Machine,
                req_viewers: hops,
                via_cross_ns: peeled,
            };
        }
        return ScopedSymbolHit::Inaccessible;
    }

    if let Some((head, tail)) = eff_item.split_once("::")
        && let Some(sym) = resolved.symbols.get(&eff_ns).and_then(|t| t.get(head))
        && sym.def_ns != eff_ns
        && sym.kind != SymbolKind::NamespaceAlias
    {
        let child_name = format!("{}::{tail}", sym.def_name);
        if let Some(child_vis) = resolved.item_visibility(&sym.def_ns, &child_name) {
            let sym_vis_ok = if !peeled && viewer_ns == Some(eff_ns.as_str()) {
                true
            } else {
                sym.vis != Visibility::Internal
                    && all_viewers_visible(&sym.vis, &eff_ns, &hops, viewer_ns, true)
            };
            if !sym_vis_ok {
                return ScopedSymbolHit::Inaccessible;
            }
            let mut req_viewers = Vec::with_capacity(hops.len() + 1);
            req_viewers.push(eff_ns);
            req_viewers.extend(hops);
            if !all_viewers_visible(child_vis, &sym.def_ns, &req_viewers, viewer_ns, true) {
                return ScopedSymbolHit::Inaccessible;
            }
            return ScopedSymbolHit::MacroChild {
                def_ns: sym.def_ns.clone(),
                def_name: sym.def_name.clone(),
                tail: tail.to_owned(),
                req_viewers,
            };
        }
    }

    if peeled {
        ScopedSymbolHit::PeeledUnbound {
            eff_ns,
            eff_item,
            hops,
        }
    } else {
        ScopedSymbolHit::NotBound
    }
}

fn peel_ns_alias_chain(
    resolved: &ResolvedCatalog,
    start_ns: &str,
    item: &str,
    viewer_ns: Option<&str>,
) -> Result<(String, String, Vec<String>), ()> {
    let mut cur_ns = start_ns.to_owned();
    let mut cur_item = item.to_owned();
    let mut hops: Vec<String> = Vec::new();
    let mut visited: BTreeSet<(String, String)> = BTreeSet::new();

    while let Some((head, tail)) = cur_item.split_once("::") {
        let Some(sym) = resolved.symbols.get(&cur_ns).and_then(|t| t.get(head)) else {
            break;
        };
        if sym.kind != SymbolKind::NamespaceAlias {
            break;
        }
        if !visited.insert((cur_ns.clone(), head.to_owned())) {
            return Err(());
        }
        let hop_ok = if hops.is_empty() && viewer_ns == Some(cur_ns.as_str()) {
            true
        } else {
            sym.vis != Visibility::Internal
                && all_viewers_visible(&sym.vis, &cur_ns, &hops, viewer_ns, true)
        };
        if !hop_ok {
            return Err(());
        }
        let next_item = tail.to_owned();
        hops.push(cur_ns.clone());
        cur_ns.clone_from(&sym.def_ns);
        cur_item = next_item;
    }

    Ok((cur_ns, cur_item, hops))
}

/// Check an exact candidate audience, requiring universal export for
/// interface-only access. A boundary never counts as a local reader.
#[cfg(feature = "m9-stage")]
pub(crate) fn candidate_visible(
    audience: &crate::check::e0_resolve::visibility_helpers::Audience,
    reader: Option<&[String]>,
) -> bool {
    use crate::check::e0_resolve::visibility_helpers::Audience;
    reader.map_or_else(
        || audience.covers(&Audience::new(&[], &Visibility::Pub)),
        |ns| audience.admits(ns),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::check::e0_resolve::resolve_catalog;
    use crate::expand_catalog;
    use faro_syntax::syntax::ast::Path;

    const SC_LEAF: &str = "\
faro 0.2
namespace App::Org::Leaf
use std::http::webhook
relaxations { pub r1: \"R.\" }
pub component c { pub port p() }
pub machine LeafMach { t1: 'A' -> 'B' on c.p }
pub(parent) component pc { pub port q() }
pub @webhook Hook(
  signature: hmac_sha256,
  replay_window_ms: 10_000,
  dedup_key: payload.id,
  per: payload.id,
  relaxed_by: [r1],
) {
  payload: { id: Text(1..64, bytes) }
}
";
    const SC_MID: &str = "\
faro 0.2
namespace App::Org::Mid
pub import App::Org::Leaf as L
pub import App::Org::Leaf::{Hook, LeafMach}
import App::Org::Leaf as PrivL
";
    const SC_OUTER: &str = "\
faro 0.2
namespace External::Out
pub import App::Org::Mid as M
";

    #[test]
    fn scoped_visibility_narrowing_and_multi_hop_resolution_cover_all_arms() {
        let p_org = Visibility::PubIn(Path {
            segments: vec!["App".to_owned(), "Org".to_owned()],
        });
        let p_app = Visibility::PubIn(Path {
            segments: vec!["App".to_owned()],
        });
        let p_other = Visibility::PubIn(Path {
            segments: vec!["Other".to_owned()],
        });
        assert_eq!(narrower_vis(&p_org, &p_app, "App::Org::Leaf"), p_org);
        assert_eq!(narrower_vis(&p_app, &p_org, "App::Org::Leaf"), p_org);
        assert_eq!(
            narrower_vis(&p_org, &p_other, "App::Org::Leaf"),
            Visibility::Internal
        );
        assert_eq!(
            narrower_vis(&Visibility::PubParent, &p_app, "App::Org::Leaf"),
            Visibility::PubParent
        );

        let cat = Catalog::from_sources(
            "sc_t",
            &[
                ("app/org/leaf.faro", SC_LEAF),
                ("app/org/mid.faro", SC_MID),
                ("external/out.faro", SC_OUTER),
            ],
        );
        let exp = expand_catalog(&cat);
        let res = resolve_catalog(&exp.catalog);

        // Multi-hop alias -> Namespace, Item, Machine, MacroChild, PeeledUnbound, Inaccessible, NotBound!
        assert!(matches!(
            resolve_in_ns_scoped(&res, "External::Out", "M::L", Some("External::Out")),
            ScopedSymbolHit::Namespace { .. }
        ));
        assert!(matches!(
            resolve_in_ns_scoped(&res, "External::Out", "M::L::c", Some("External::Out")),
            ScopedSymbolHit::Item { .. }
        ));
        assert!(matches!(
            resolve_in_ns_scoped(&res, "External::Out", "M::LeafMach", Some("External::Out")),
            ScopedSymbolHit::Item { .. }
        ));
        assert!(matches!(
            resolve_in_ns_scoped(
                &res,
                "External::Out",
                "M::L::LeafMach",
                Some("External::Out")
            ),
            ScopedSymbolHit::Item { .. }
        ));
        // Look up an actual synthesized `Hook::<tail>` child to exercise `ScopedSymbolHit::MacroChild`.
        if let Some(tail) = exp
            .origins
            .keys()
            .find_map(|k| k.strip_prefix("App::Org::Leaf::Hook::"))
        {
            assert!(matches!(
                resolve_in_ns_scoped(
                    &res,
                    "External::Out",
                    &format!("M::Hook::{tail}"),
                    Some("External::Out"),
                ),
                ScopedSymbolHit::MacroChild { .. }
            ));
        }
        assert!(matches!(
            resolve_in_ns_scoped(
                &res,
                "External::Out",
                "M::L::unbound",
                Some("External::Out")
            ),
            ScopedSymbolHit::PeeledUnbound { .. }
        ));
        assert!(matches!(
            resolve_in_ns_scoped(&res, "External::Out", "M::PrivL::c", Some("External::Out")),
            ScopedSymbolHit::Inaccessible
        ));
        assert!(matches!(
            resolve_in_ns_scoped(&res, "External::Out", "M::L::pc", Some("External::Out")),
            ScopedSymbolHit::Inaccessible
        ));
        assert!(matches!(
            resolve_in_ns_scoped(&res, "External::Out", "nonexistent", Some("External::Out")),
            ScopedSymbolHit::NotBound
        ));
    }
}
