//! Qualified and unqualified target resolution methods for [`GraphIndex`]
//! (split from `slice/mod.rs` to stay `<= 800` non-test LOC).

use crate::v02::check::e0_resolve::{ResolvedCatalog, SymbolKind};
use crate::v02::query::scoped::{ScopedLookup, is_visible_to};

use super::query::fallback_node_ns;
use super::{GraphIndex, TargetResolution};

impl GraphIndex {
    #[allow(clippy::too_many_lines)]
    pub(super) fn resolve_target(
        &self,
        resolved: &ResolvedCatalog,
        raw: &str,
        default_ns: Option<&str>,
    ) -> TargetResolution {
        let boundary_only = raw.ends_with("@boundary");
        let stripped = raw.strip_suffix("@boundary").unwrap_or(raw);
        let cleaned = stripped.strip_suffix("::*").unwrap_or(stripped);

        if !cleaned.contains("::")
            && let Some(from_ns) = default_ns
        {
            return self.resolve_unqualified_in_ns(resolved, cleaned, from_ns, boundary_only);
        }
        if self.ns_nodes.contains_key(cleaned) {
            return TargetResolution {
                hits: self.collect_visible_ns_nodes(resolved, cleaned, default_ns),
                is_boundary: boundary_only,
                origin_ns: Some(cleaned.to_owned()),
                boundary_ns: vec![cleaned.to_owned()],
            };
        }
        if self.nodes.contains_key(cleaned) {
            if let Some(from_ns) = default_ns
                && !self.node_visible_to(cleaned, from_ns)
            {
                return TargetResolution::miss(boundary_only);
            }
            return TargetResolution::found(
                vec![cleaned.to_owned()],
                boundary_only,
                None,
                vec![self.node_ns(cleaned).to_owned()],
            );
        }
        if let Some(comp_list) = self.comp_nodes.get(cleaned) {
            let comp_ns = fallback_node_ns(cleaned).to_owned();
            if let Some(from_ns) = default_ns {
                let filtered: Vec<String> = comp_list
                    .iter()
                    .filter(|id| self.node_visible_to(id, from_ns))
                    .cloned()
                    .collect();
                let empty_visible = comp_list.is_empty()
                    && self
                        .comp_vis_map
                        .get(cleaned)
                        .is_some_and(|vis| is_visible_to(vis, &comp_ns, from_ns));
                return if !filtered.is_empty() || empty_visible {
                    TargetResolution::found(filtered, boundary_only, None, vec![comp_ns])
                } else {
                    TargetResolution::miss(boundary_only)
                };
            }
            return TargetResolution::found(comp_list.clone(), boundary_only, None, vec![comp_ns]);
        }

        if cleaned.contains("::") {
            return self.resolve_qualified(resolved, cleaned, default_ns, boundary_only);
        }

        if let Some(matches) = self.short_to_fqns.get(cleaned)
            && !matches.is_empty()
        {
            return TargetResolution::found(matches.clone(), boundary_only, None, Vec::new());
        }
        TargetResolution::miss(boundary_only)
    }

    fn resolve_unqualified_in_ns(
        &self,
        resolved: &ResolvedCatalog,
        cleaned: &str,
        from_ns: &str,
        boundary_only: bool,
    ) -> TargetResolution {
        let qualified = format!("{from_ns}::{cleaned}");
        if self.nodes.contains_key(&qualified) {
            return TargetResolution::found(
                vec![qualified],
                boundary_only,
                None,
                vec![from_ns.to_owned()],
            );
        }
        if let Some(comp_list) = self.comp_nodes.get(&qualified) {
            return TargetResolution::found(
                comp_list.clone(),
                boundary_only,
                None,
                vec![from_ns.to_owned()],
            );
        }
        let (head, field_opt) = cleaned
            .split_once('.')
            .map_or((cleaned, None), |(h, t)| (h, Some(t)));
        if let Some(sym) = resolved.symbols.get(from_ns).and_then(|t| t.get(head)) {
            let visible = sym.def_ns == from_ns
                || sym.kind == SymbolKind::NamespaceAlias
                || resolved
                    .item_visibility(&sym.def_ns, &sym.def_name)
                    .is_some_and(|dv| is_visible_to(dv, &sym.def_ns, from_ns));
            if visible
                && let Some(hits) = self.resolve_symbol_nodes(
                    resolved,
                    &sym.def_ns,
                    &sym.def_name,
                    sym.kind,
                    field_opt,
                    Some(from_ns),
                )
            {
                let origin_ns =
                    (sym.kind == SymbolKind::NamespaceAlias).then(|| sym.def_ns.clone());
                return TargetResolution::found(
                    hits,
                    boundary_only,
                    origin_ns,
                    vec![sym.def_ns.clone()],
                );
            }
            return TargetResolution::miss(boundary_only);
        }
        if self.ns_nodes.contains_key(cleaned)
            && let Some(filtered) = self.collect_visible_ns_nodes(resolved, cleaned, Some(from_ns))
        {
            return TargetResolution::found(
                filtered,
                boundary_only,
                Some(cleaned.to_owned()),
                vec![cleaned.to_owned()],
            );
        }
        TargetResolution::miss(boundary_only)
    }

    #[allow(clippy::too_many_lines)]
    fn resolve_qualified(
        &self,
        resolved: &ResolvedCatalog,
        cleaned: &str,
        default_ns: Option<&str>,
        boundary_only: bool,
    ) -> TargetResolution {
        let (path_part, field_opt) = cleaned
            .split_once('.')
            .map_or((cleaned, None), |(head, tail)| (head, Some(tail)));
        let segs: Vec<String> = path_part.split("::").map(str::to_owned).collect();

        if segs.len() > 1 {
            for split in (1..segs.len()).rev() {
                let cand_ns = segs[..split].join("::");
                if self.ns_nodes.contains_key(&cand_ns) {
                    let item = segs[split..].join("::");
                    match self
                        .resolve_scoped_in_ns(resolved, &cand_ns, &item, field_opt, default_ns)
                    {
                        ScopedLookup::Found((hits, def_ns)) => {
                            return TargetResolution::found(
                                hits,
                                boundary_only,
                                Some(cand_ns),
                                vec![def_ns],
                            );
                        }
                        ScopedLookup::Denied => return TargetResolution::miss(boundary_only),
                        ScopedLookup::NotBound => {}
                    }
                }
            }
        }

        if let Some(from_ns) = default_ns {
            let local_fqn = format!("{from_ns}::{cleaned}");
            if self.nodes.contains_key(&local_fqn) && self.node_ns(&local_fqn) == from_ns {
                return TargetResolution::found(
                    vec![local_fqn],
                    boundary_only,
                    None,
                    vec![from_ns.to_owned()],
                );
            }
            if let Some(comp_list) = self.comp_nodes.get(&local_fqn)
                && comp_list
                    .first()
                    .map_or_else(|| fallback_node_ns(&local_fqn), |m| self.node_ns(m))
                    == from_ns
            {
                return TargetResolution::found(
                    comp_list.clone(),
                    boundary_only,
                    None,
                    vec![from_ns.to_owned()],
                );
            }
            if segs.len() > 1
                && let Some(alias_ns) = resolved
                    .ns_aliases
                    .get(from_ns)
                    .and_then(|m| m.get(&segs[0]))
            {
                return match self.resolve_scoped_in_ns(
                    resolved,
                    from_ns,
                    path_part,
                    field_opt,
                    Some(from_ns),
                ) {
                    ScopedLookup::Found((hits, def_ns)) => TargetResolution::found(
                        hits,
                        boundary_only,
                        Some(alias_ns.clone()),
                        vec![def_ns],
                    ),
                    ScopedLookup::Denied | ScopedLookup::NotBound => {
                        TargetResolution::miss(boundary_only)
                    }
                };
            }
            if segs.len() > 1
                && let Some(sym) = resolved.symbols.get(from_ns).and_then(|t| t.get(&segs[0]))
                && sym.def_ns != from_ns
                && sym.kind != SymbolKind::NamespaceAlias
            {
                let mut cand_fqn =
                    format!("{}::{}::{}", sym.def_ns, sym.def_name, segs[1..].join("::"));
                if let Some(f) = field_opt {
                    cand_fqn.push('.');
                    cand_fqn.push_str(f);
                }
                if self.nodes.contains_key(&cand_fqn)
                    && self.node_ns(&cand_fqn) == sym.def_ns
                    && self.node_visible_to(&cand_fqn, from_ns)
                {
                    return TargetResolution::found(
                        vec![cand_fqn],
                        boundary_only,
                        None,
                        vec![sym.def_ns.clone()],
                    );
                }
            }
            return TargetResolution::miss(boundary_only);
        }

        if let Some(matches) = self.short_to_fqns.get(cleaned)
            && !matches.is_empty()
        {
            return TargetResolution::found(matches.clone(), boundary_only, None, Vec::new());
        }
        TargetResolution::miss(boundary_only)
    }
}

#[cfg(test)]
mod tests {
    use crate::v02::catalog::Catalog;
    use crate::v02::check::check_catalog;
    use crate::v02::query::slice::index::build_graph_index;

    const NS_A: &str = "\
faro 0.2
namespace App::A
pub datastore db: relational {
  pub schema t { [pk] id: Uuid }
}
pub component svc_a {
  pub port pub_p(id: Id<db.t>)
  port priv_p()
}
pub component empty_c {}
component priv_empty_c {}
";
    const NS_B: &str = "\
faro 0.2
namespace App::B
pub import App::A as A
pub import App::A::{svc_a, db}
pub component svc_b {
  pub port q(id: Id<db.t>)
}
";

    #[test]
    fn resolve_target_covers_unqualified_qualified_aliases_empty_comps_and_denials() {
        let cat = Catalog::from_sources("res_t", &[("app/a.faro", NS_A), ("app/b.faro", NS_B)]);
        let chk = check_catalog(&cat);
        let idx = build_graph_index(
            &cat,
            &chk.expanded.catalog,
            &chk.expanded.origins,
            &chk.resolved,
        );

        // Unqualified from App::B: local comp, imported symbol, imported alias, member, unknown.
        assert!(
            idx.resolve_target(&chk.resolved, "svc_b", Some("App::B"))
                .hits
                .is_some()
        );
        assert!(
            idx.resolve_target(&chk.resolved, "svc_b.q", Some("App::B"))
                .hits
                .is_some()
        );
        assert!(
            idx.resolve_target(&chk.resolved, "svc_a", Some("App::B"))
                .hits
                .is_some()
        );
        assert!(
            idx.resolve_target(&chk.resolved, "svc_a.pub_p", Some("App::B"))
                .hits
                .is_some()
        );
        assert!(
            idx.resolve_target(&chk.resolved, "svc_a.priv_p", Some("App::B"))
                .hits
                .is_none()
        );
        assert!(
            idx.resolve_target(&chk.resolved, "A", Some("App::B"))
                .hits
                .is_some()
        );
        assert!(
            idx.resolve_target(&chk.resolved, "missing", Some("App::B"))
                .hits
                .is_none()
        );

        // Qualified with namespace, alias, re-export, empty comp visible/invisible, @boundary, ::*.
        assert!(
            idx.resolve_target(&chk.resolved, "A::svc_a.pub_p", Some("App::B"))
                .hits
                .is_some()
        );
        assert!(
            idx.resolve_target(&chk.resolved, "A::svc_a.priv_p", Some("App::B"))
                .hits
                .is_none()
        );
        assert!(
            idx.resolve_target(&chk.resolved, "App::B::svc_a.pub_p", Some("App::B"))
                .hits
                .is_some()
        );
        assert!(
            !idx.resolve_target(&chk.resolved, "App::A::empty_c", Some("App::B"))
                .boundary_ns
                .is_empty()
        );
        assert!(
            idx.resolve_target(&chk.resolved, "App::A::priv_empty_c", Some("App::B"))
                .hits
                .is_none()
        );
        assert!(
            idx.resolve_target(&chk.resolved, "App::A::*", None)
                .hits
                .is_some()
        );
        assert!(
            idx.resolve_target(&chk.resolved, "svc_b.q", None)
                .hits
                .is_some()
        );
        assert!(
            idx.resolve_target(&chk.resolved, "App::A::svc_a.priv_p", Some("App::B"))
                .hits
                .is_none()
        );
    }
}
