//! `E0` multi-file resolver, visibility/encapsulation enforcer, and port/flow hygiene checker.

mod assumptions;
mod collect;
mod flows;
mod ports;
mod visibility;
mod visibility_comp;
mod visibility_helpers;

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{Effect, Path, Ref, Visibility};

use assumptions::check_wired_assumptions;
use collect::{collect_declarations, resolve_imports, resolve_schema_datastores};
use flows::check_flows;
pub(crate) use flows::{build_flow_step_adj, collect_flow_steps, collect_span_steps};
use ports::check_ports_and_signatures;
use visibility::check_cross_ns_visibility;
use visibility_helpers::is_visible;

/// Resolved symbol metadata inside a namespace's flat symbol table.
#[derive(Debug, Clone)]
pub struct SymbolEntry {
    pub kind: SymbolKind,
    pub vis: Visibility,
    pub def_ns: String,
    pub def_name: String,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    Datastore,
    Assumption,
    Schema,
    Type,
    SpecFn,
    Lock,
    Obligation,
    Source,
    Invariant,
    Component,
    Machine,
    Flow,
    NamespaceAlias,
}

/// Resolved port summary used by `E0` and `E1`.
#[derive(Debug, Clone)]
pub struct PortSummary {
    pub ns: String,
    pub comp: String,
    pub name: String,
    pub vis: Visibility,
    pub fails: BTreeSet<String>,
    pub env: BTreeSet<String>,
    pub has_explicit_env: bool,
    pub has_external: bool,
    pub effects: Vec<Effect>,
    /// Locks acquired via `atomic lock(...)`.
    pub atomic_locks: Vec<Path>,
    pub has_assumes: bool,
    pub span: Span,
}

/// Output of `E0` resolution across all namespaces in a catalog.
#[derive(Debug, Clone)]
pub struct ResolvedCatalog {
    /// `namespace -> local_name -> SymbolEntry`
    pub symbols: BTreeMap<String, BTreeMap<String, SymbolEntry>>,
    /// `namespace -> alias -> target_namespace`
    pub ns_aliases: BTreeMap<String, BTreeMap<String, String>>,
    /// `namespace -> component -> port -> PortSummary`
    pub ports: BTreeMap<String, BTreeMap<String, BTreeMap<String, PortSummary>>>,
    /// `namespace -> machine_name -> (owning_component, effective_vis)`
    pub machines: BTreeMap<String, BTreeMap<String, (String, Visibility)>>,
    /// `namespace -> lock_name -> rank`
    pub lock_ranks: BTreeMap<String, BTreeMap<String, i64>>,
    /// `namespace -> schema_name -> datastore_name`
    pub schema_datastores: BTreeMap<String, BTreeMap<String, String>>,
    pub diagnostics: Vec<(String, Diagnostic)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ItemLookup {
    Found(String, String),
    InaccessibleReexport,
    NotFound,
}

impl ResolvedCatalog {
    /// Resolves a `Path` written in `from_ns` to `(target_ns, item_name)` if found.
    #[must_use]
    pub fn resolve_item(&self, from_ns: &str, path: &Path) -> Option<(String, String)> {
        match self.lookup_item(from_ns, path) {
            ItemLookup::Found(tns, tname) => Some((tns, tname)),
            ItemLookup::InaccessibleReexport | ItemLookup::NotFound => None,
        }
    }

    /// Returns the declared visibility of an item (symbol or component-owned machine).
    #[must_use]
    pub fn item_visibility(&self, def_ns: &str, def_name: &str) -> Option<&Visibility> {
        self.symbols
            .get(def_ns)
            .and_then(|t| t.get(def_name))
            .map(|s| &s.vis)
            .or_else(|| {
                self.machines
                    .get(def_ns)
                    .and_then(|m| m.get(def_name))
                    .map(|(_, vis)| vis)
            })
    }

    #[allow(clippy::too_many_lines)]
    fn lookup_in_ns(
        &self,
        from_ns: &str,
        target_ns: &str,
        item: &str,
        hops: &mut Vec<String>,
        visited: &mut BTreeSet<(String, String)>,
    ) -> Option<ItemLookup> {
        if !visited.insert((target_ns.to_owned(), item.to_owned())) {
            return None;
        }
        let hop_binding_visible = |vis: &Visibility, cur_ns: &str, hops: &[String]| -> bool {
            if hops.is_empty() && cur_ns == from_ns {
                return true;
            }
            vis != &Visibility::Internal
                && is_visible(vis, cur_ns, from_ns)
                && hops
                    .iter()
                    .all(|h| h == cur_ns || is_visible(vis, cur_ns, h))
        };
        let local_visible_to_hops = |vis: &Visibility, cur_ns: &str, hops: &[String]| -> bool {
            hops.iter()
                .all(|h| h == cur_ns || is_visible(vis, cur_ns, h))
        };
        if let Some(sym) = self.symbols.get(target_ns).and_then(|t| t.get(item))
            && sym.kind != SymbolKind::NamespaceAlias
        {
            let ok = if sym.def_ns == target_ns {
                local_visible_to_hops(&sym.vis, target_ns, hops)
            } else {
                hop_binding_visible(&sym.vis, target_ns, hops)
                    && self
                        .item_visibility(&sym.def_ns, &sym.def_name)
                        .is_some_and(|dv| local_visible_to_hops(dv, &sym.def_ns, hops))
            };
            if ok {
                return Some(ItemLookup::Found(sym.def_ns.clone(), sym.def_name.clone()));
            }
            return Some(ItemLookup::InaccessibleReexport);
        }
        if self
            .machines
            .get(target_ns)
            .is_some_and(|m| m.contains_key(item))
        {
            if !hops.is_empty()
                && !self
                    .item_visibility(target_ns, item)
                    .is_some_and(|dv| local_visible_to_hops(dv, target_ns, hops))
            {
                return Some(ItemLookup::InaccessibleReexport);
            }
            return Some(ItemLookup::Found(target_ns.to_owned(), item.to_owned()));
        }
        if let Some((head, tail)) = item.split_once("::")
            && let Some(sym) = self.symbols.get(target_ns).and_then(|t| t.get(head))
        {
            if sym.kind == SymbolKind::NamespaceAlias {
                if !hop_binding_visible(&sym.vis, target_ns, hops) {
                    return Some(ItemLookup::InaccessibleReexport);
                }
                hops.push(target_ns.to_owned());
                let inner = self.lookup_in_ns(from_ns, &sym.def_ns, tail, hops, visited);
                hops.pop();
                let inner = inner?;
                if let ItemLookup::Found(ref def_ns, ref def_name) = inner
                    && def_ns != target_ns
                    && !self
                        .item_visibility(def_ns, def_name)
                        .is_some_and(|dv| is_visible(dv, def_ns, target_ns))
                {
                    return Some(ItemLookup::InaccessibleReexport);
                }
                return Some(inner);
            }
            let child_name = format!("{}::{tail}", sym.def_name);
            if let Some(child_sym) = self
                .symbols
                .get(&sym.def_ns)
                .and_then(|t| t.get(&child_name))
            {
                let ok = if sym.def_ns == target_ns {
                    local_visible_to_hops(&child_sym.vis, &sym.def_ns, hops)
                } else {
                    hop_binding_visible(&sym.vis, target_ns, hops)
                        && is_visible(&child_sym.vis, &sym.def_ns, target_ns)
                        && local_visible_to_hops(&child_sym.vis, &sym.def_ns, hops)
                };
                if ok {
                    return Some(ItemLookup::Found(
                        child_sym.def_ns.clone(),
                        child_sym.def_name.clone(),
                    ));
                }
                return Some(ItemLookup::InaccessibleReexport);
            }
            if self
                .machines
                .get(&sym.def_ns)
                .is_some_and(|m| m.contains_key(&child_name))
            {
                let child_vis_ok =
                    self.item_visibility(&sym.def_ns, &child_name)
                        .is_some_and(|dv| {
                            (sym.def_ns == target_ns || is_visible(dv, &sym.def_ns, target_ns))
                                && local_visible_to_hops(dv, &sym.def_ns, hops)
                        });
                let ok = if sym.def_ns == target_ns {
                    child_vis_ok
                } else {
                    hop_binding_visible(&sym.vis, target_ns, hops) && child_vis_ok
                };
                if ok {
                    return Some(ItemLookup::Found(sym.def_ns.clone(), child_name));
                }
                return Some(ItemLookup::InaccessibleReexport);
            }
        }
        None
    }

    #[allow(clippy::too_many_lines)]
    fn lookup_item(&self, from_ns: &str, path: &Path) -> ItemLookup {
        if path.segments.is_empty() {
            return ItemLookup::NotFound;
        }
        if path.segments.len() == 1 {
            let name = &path.segments[0];
            if let Some(sym) = self.symbols.get(from_ns).and_then(|t| t.get(name))
                && sym.kind != SymbolKind::NamespaceAlias
            {
                return ItemLookup::Found(sym.def_ns.clone(), sym.def_name.clone());
            }
            if self
                .machines
                .get(from_ns)
                .is_some_and(|m| m.contains_key(name))
            {
                return ItemLookup::Found(from_ns.to_owned(), name.clone());
            }
            return ItemLookup::NotFound;
        }

        let mut visited = BTreeSet::new();
        let mut hops = Vec::new();

        // 1. Try longest matching catalog namespace prefix FIRST (so an alias like
        //    `import Other::App` cannot shadow full catalog FQNs such as `App::Parent::A_pub`
        //    or `App::Pipeline::Events::RawTelemetry::NoSilentDrop`). Only stop when `cand_ns`
        //    actually binds `item`, continuing past parent/root `mod.faro` namespaces.
        for split in (1..path.segments.len()).rev() {
            let cand_ns = path.segments[..split].join("::");
            if self.symbols.contains_key(&cand_ns) {
                let item = path.segments[split..].join("::");
                visited.clear();
                hops.clear();
                if let Some(res) =
                    self.lookup_in_ns(from_ns, &cand_ns, &item, &mut hops, &mut visited)
                {
                    return res;
                }
            }
        }

        // 2. Check local `::`-qualified macro-synthesized symbols (and group-imported macro
        //    children) in `from_ns` (e.g. `RawTelemetry::Payload`, `RawTelemetry::NoSilentDrop`).
        let joined = path.segments.join("::");
        visited.clear();
        hops.clear();
        if let Some(res) = self.lookup_in_ns(from_ns, from_ns, &joined, &mut hops, &mut visited) {
            return res;
        }

        // 3. Fall back to imported namespace aliases in `from_ns` (e.g. `Auth::oauth_service`,
        //    `Facade::Topic::Payload`, or component-owned machines like `Tokens::TokenFamilyLifecycle`).
        let head = &path.segments[0];
        let rest = &path.segments[1..];
        if let Some(target_ns) = self.ns_aliases.get(from_ns).and_then(|m| m.get(head)) {
            let item = rest.join("::");
            visited.clear();
            hops.clear();
            if let Some(res) = self.lookup_in_ns(from_ns, target_ns, &item, &mut hops, &mut visited)
            {
                return res;
            }
        }
        ItemLookup::NotFound
    }

    /// Resolves a port reference `comp.port` or `Alias::comp.port` written in `from_ns`.
    #[must_use]
    pub fn resolve_port(&self, from_ns: &str, reference: &Ref) -> Option<&PortSummary> {
        if reference.field_path.fields.len() != 1 {
            return None;
        }
        let port_name = &reference.field_path.fields[0];
        let comp_path = &reference.field_path.path;
        let (target_ns, comp_name) = self.resolve_item(from_ns, comp_path)?;
        self.ports
            .get(&target_ns)
            .and_then(|cs| cs.get(&comp_name))
            .and_then(|ps| ps.get(port_name))
    }
}

/// Runs all `E0` checks over an expanded [`Catalog`].
#[must_use]
pub fn resolve_catalog(catalog: &Catalog) -> ResolvedCatalog {
    let mut resolved = ResolvedCatalog {
        symbols: BTreeMap::new(),
        ns_aliases: BTreeMap::new(),
        ports: BTreeMap::new(),
        machines: BTreeMap::new(),
        lock_ranks: BTreeMap::new(),
        schema_datastores: BTreeMap::new(),
        diagnostics: Vec::new(),
    };

    // Pass 1: collect all local declarations, ports, locks, and schema datastores.
    collect_declarations(catalog, &mut resolved);

    // Pass 2: bounded silent fixpoint for multi-hop `pub import` facades in arbitrary
    // alphabetical namespace order, followed by one final diagnostic pass.
    let max_iters = catalog.files.len().max(1);
    for _ in 0..max_iters {
        let before_syms: usize = resolved.symbols.values().map(BTreeMap::len).sum();
        let before_aliases: usize = resolved.ns_aliases.values().map(BTreeMap::len).sum();
        resolve_imports(catalog, &mut resolved, false);
        let after_syms: usize = resolved.symbols.values().map(BTreeMap::len).sum();
        let after_aliases: usize = resolved.ns_aliases.values().map(BTreeMap::len).sum();
        if after_syms == before_syms && after_aliases == before_aliases {
            break;
        }
    }
    resolve_imports(catalog, &mut resolved, true);
    resolve_schema_datastores(catalog, &mut resolved);

    // Pass 3: check public contract surfaces, port hygiene, flow routing, cross-namespace
    // encapsulation, lock-across-IO, and assumptions.
    check_ports_and_signatures(catalog, &mut resolved);
    check_flows(catalog, &mut resolved);
    check_cross_ns_visibility(catalog, &mut resolved);
    check_wired_assumptions(catalog, &mut resolved);

    resolved
}
