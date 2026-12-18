//! `E0` multi-file `.faro` v0.2 resolver, Go-style qualification enforcer, visibility checker,
//! and port/flow/relaxation hygiene validator.

pub mod collect;
pub mod flows;
pub mod flows_cfg;
pub mod ports;
pub mod relaxations;
pub mod visibility;
pub mod visibility_comp;
pub mod visibility_helpers;

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::{
    AttrItem, BaseType, FieldPath, OutcomeSpec, Path, TypeExpr, Visibility,
};

use crate::catalog::Catalog;

use collect::{collect_declarations, resolve_imports, resolve_use_namespaces};
use flows::check_flows;
use ports::check_ports_and_signatures;
use relaxations::check_wired_relaxations;
use visibility::check_cross_ns_visibility;
use visibility_helpers::is_visible;

/// Resolved symbol metadata inside a namespace's flat symbol table.
#[derive(Debug, Clone)]
pub struct SymbolEntry {
    /// Declaration kind.
    pub kind: SymbolKind,
    /// Declared visibility of this binding.
    pub vis: Visibility,
    /// Canonical defining namespace.
    pub def_ns: String,
    /// Canonical defining name.
    pub def_name: String,
    /// Exact declaration span.
    pub span: Span,
}

/// Top-level symbol classification in `v0.2` `E0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SymbolKind {
    Datastore,
    Relaxation,
    Struct,
    Type,
    ExternFn,
    Lock,
    Obligation,
    Source,
    Invariant,
    Component,
    Machine,
    Flow,
    NamespaceAlias,
}

/// Single foreign-key edge extracted from either `Fk<db.t(col)>` or composite `fk(...) -> db.t(...)`.
#[derive(Debug, Clone)]
pub struct SchemaFkSummary {
    /// Local referencing column names.
    pub columns: Vec<String>,
    /// Target `db.schema` field path.
    pub target_schema: FieldPath,
    /// Referenced column names on `target_schema`.
    pub target_columns: Vec<String>,
    /// `true` when decorated with `[deferrable]`.
    pub deferrable: bool,
    /// `true` when nullable (`Fk<...>?`).
    pub optional: bool,
    /// Exact member span.
    pub span: Span,
}

/// Resolved nested schema metadata (`datastore.schema`).
#[derive(Debug, Clone)]
pub struct SchemaSummary {
    /// Declaring namespace.
    pub ns: String,
    /// Enclosing datastore local name.
    pub datastore: String,
    /// Enclosing datastore canonical FQN (`ns::db`).
    pub datastore_fqn: String,
    /// Local schema name.
    pub name: String,
    /// Effective visibility (`narrower_vis(datastore.vis, schema.vis)`).
    pub effective_vis: Visibility,
    /// Explicit `[writable_by_components: [...]]` allowlist (`None` = any component in `ns`).
    pub writable_by_components: Option<Vec<Path>>,
    /// Declared columns in deterministic name order.
    pub columns: BTreeMap<String, TypeExpr>,
    /// Primary key column names (single `[pk]` or composite `pk(...)`).
    pub pk_cols: Vec<String>,
    /// Unique column sets (`[unique]` and composite `unique(...)`).
    pub unique_sets: Vec<Vec<String>>,
    /// Foreign-key constraints (column `Fk<...>` and composite `fk(...)`).
    pub fks: Vec<SchemaFkSummary>,
    /// Exact schema declaration span.
    pub span: Span,
}

/// Parsed `[atomic: ...]` mode on a `v0.2` port.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PortAtomic {
    /// Default `atomic: none`.
    #[default]
    None,
    /// `atomic: db_txn(db)`
    DbTxn(Path),
    /// `atomic: lock(l)`
    Lock(Path),
    /// `atomic: single_writer(db.schema)`
    SingleWriter(FieldPath),
}

/// Resolved port summary consumed by `E0`, `E1`, `E2`, and `E3`.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct PortSummary {
    /// Declaring namespace.
    pub ns: String,
    /// Owning component name.
    pub comp: String,
    /// Port name.
    pub name: String,
    /// Effective visibility (`narrower_vis(comp.vis, port.vis)`).
    pub vis: Visibility,
    /// Declared `logic_err` tags.
    pub logic_err: BTreeSet<String>,
    /// Declared `env_err` tags.
    pub env_err: BTreeSet<String>,
    /// `true` when `returns { env_err: [...] }` was explicitly written (even if empty).
    pub has_explicit_env_err: bool,
    /// `[reads: [...]]` targets.
    pub reads: Vec<FieldPath>,
    /// `[writes: [...]]` targets.
    pub writes: Vec<FieldPath>,
    /// `[external: [...]]` targets.
    pub external: Vec<Path>,
    /// `[acquires: [...]]` lock paths.
    pub acquires: Vec<Path>,
    /// `[releases: [...]]` lock paths.
    pub releases: Vec<Path>,
    /// `[atomic: ...]` mode.
    pub atomic: PortAtomic,
    /// `[idempotent_by: [...]]` key names.
    pub idempotent_by: Vec<String>,
    /// Raw `[relaxed_by: [...]]` items for relaxation resolution & flow inheritance.
    pub relaxed_by_raw: Vec<AttrItem>,
    /// `[pure]` flag.
    pub is_pure: bool,
    /// `[nondet]` flag.
    pub is_nondet: bool,
    /// `[compensation]` flag.
    pub is_compensation: bool,
    /// `true` when `ok` return type is `void` (including void shorthand without body).
    pub is_void_ok: bool,
    /// Parameter types in deterministic order for `per: input.<param>` validation.
    pub param_types: BTreeMap<String, TypeExpr>,
    /// Exact port declaration span.
    pub span: Span,
}

/// Resolved state-machine metadata (component-owned `comp.Machine` or top-level `Machine`).
#[derive(Debug, Clone)]
pub struct MachineSummary {
    /// Declaring namespace.
    pub ns: String,
    /// Owning component name (`None` for top-level shared machines).
    pub owner_comp: Option<String>,
    /// Machine name.
    pub name: String,
    /// Effective visibility.
    pub effective_vis: Visibility,
    /// Exact machine declaration span.
    pub span: Span,
}

/// Output of `v0.2` `E0` resolution across all namespaces in a catalog.
#[derive(Debug, Clone)]
pub struct ResolvedCatalog {
    /// `namespace -> local_name -> SymbolEntry`
    pub symbols: BTreeMap<String, BTreeMap<String, SymbolEntry>>,
    /// `namespace -> alias -> target_namespace`
    pub ns_aliases: BTreeMap<String, BTreeMap<String, String>>,
    /// `namespace -> "db.schema" -> SchemaSummary`
    pub schemas: BTreeMap<String, BTreeMap<String, SchemaSummary>>,
    /// `namespace -> component -> port -> PortSummary`
    pub ports: BTreeMap<String, BTreeMap<String, BTreeMap<String, PortSummary>>>,
    /// `namespace -> ("comp.Machine" | "Machine") -> MachineSummary`
    pub machines: BTreeMap<String, BTreeMap<String, MachineSummary>>,
    /// `namespace -> lock_name -> rank` (defaults to `1` per `03` §4)
    pub lock_ranks: BTreeMap<String, BTreeMap<String, i64>>,
    /// All `E0` diagnostics in deterministic order.
    pub diagnostics: Vec<(String, Diagnostic)>,
}

/// Internal lookup result distinguishing missing symbols from inaccessible re-exports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemLookup {
    Found(String, String),
    InaccessibleReexport,
    NotFound,
}

impl ResolvedCatalog {
    /// Resolves a `Path` written in `from_ns` to `(target_ns, item_name)` if found and accessible.
    #[must_use]
    pub fn resolve_item(&self, from_ns: &str, path: &Path) -> Option<(String, String)> {
        match self.lookup_item(from_ns, path) {
            ItemLookup::Found(tns, tname) => Some((tns, tname)),
            ItemLookup::InaccessibleReexport | ItemLookup::NotFound => None,
        }
    }

    /// Returns the declared visibility of a top-level item.
    #[must_use]
    pub fn item_visibility(&self, def_ns: &str, def_name: &str) -> Option<&Visibility> {
        self.symbols
            .get(def_ns)
            .and_then(|t| t.get(def_name))
            .map(|s| &s.vis)
    }

    /// Resolves a `Path` written in `from_ns` under Go-style qualification rules (`03` §3.2).
    #[must_use]
    pub fn lookup_item(&self, from_ns: &str, path: &Path) -> ItemLookup {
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
            return ItemLookup::NotFound;
        }

        let mut visited = BTreeSet::new();
        let mut hops = Vec::new();

        // 1. Longest matching catalog namespace prefix first.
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

        // 2. Local `::`-qualified macro-synthesized symbols (e.g. `Webhook::Payload`).
        let joined = path.segments.join("::");
        visited.clear();
        hops.clear();
        if let Some(res) = self.lookup_in_ns(from_ns, from_ns, &joined, &mut hops, &mut visited) {
            return res;
        }

        // 3. Imported namespace aliases (e.g. `Webhooks::PspSettlementWebhook::Payload`).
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
            !matches!(vis, Visibility::Internal)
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
            return Some(if ok {
                ItemLookup::Found(sym.def_ns.clone(), sym.def_name.clone())
            } else {
                ItemLookup::InaccessibleReexport
            });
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
                return Some(if ok {
                    ItemLookup::Found(child_sym.def_ns.clone(), child_sym.def_name.clone())
                } else {
                    ItemLookup::InaccessibleReexport
                });
            }
        }
        None
    }

    /// Resolves a nested schema reference `db.schema` or `Alias::db.schema` written in `from_ns`.
    #[must_use]
    pub fn resolve_schema(&self, from_ns: &str, fp: &FieldPath) -> Option<&SchemaSummary> {
        if fp.fields.len() != 1 {
            return None;
        }
        let (target_ns, ds_name) = self.resolve_item(from_ns, &fp.path)?;
        let key = format!("{ds_name}.{}", fp.fields[0]);
        self.schemas.get(&target_ns).and_then(|m| m.get(&key))
    }

    /// Resolves a port reference `comp.port` or `Alias::comp.port` written in `from_ns`.
    #[must_use]
    pub fn resolve_port(&self, from_ns: &str, fp: &FieldPath) -> Option<&PortSummary> {
        if fp.fields.len() != 1 {
            return None;
        }
        let (target_ns, comp_name) = self.resolve_item(from_ns, &fp.path)?;
        self.ports
            .get(&target_ns)
            .and_then(|cs| cs.get(&comp_name))
            .and_then(|ps| ps.get(&fp.fields[0]))
    }

    /// Resolves either a top-level shared `Machine` (`fp.fields.is_empty()`) or a component-owned
    /// `comp.Machine` (`fp.fields.len() == 1`) written in `from_ns`.
    #[must_use]
    pub fn resolve_machine(&self, from_ns: &str, fp: &FieldPath) -> Option<&MachineSummary> {
        if fp.fields.is_empty() {
            let (target_ns, name) = self.resolve_item(from_ns, &fp.path)?;
            self.machines.get(&target_ns).and_then(|m| m.get(&name))
        } else if fp.fields.len() == 1 {
            let (target_ns, comp_name) = self.resolve_item(from_ns, &fp.path)?;
            let key = format!("{comp_name}.{}", fp.fields[0]);
            self.machines.get(&target_ns).and_then(|m| m.get(&key))
        } else {
            None
        }
    }
}

/// Runs all `v0.2` `E0` checks deterministically over an expanded [`Catalog`].
#[must_use]
pub fn resolve_catalog(catalog: &Catalog) -> ResolvedCatalog {
    let mut resolved = ResolvedCatalog {
        symbols: BTreeMap::new(),
        ns_aliases: BTreeMap::new(),
        schemas: BTreeMap::new(),
        ports: BTreeMap::new(),
        machines: BTreeMap::new(),
        lock_ranks: BTreeMap::new(),
        diagnostics: Vec::new(),
    };

    // Pass 1: collect all local declarations, nested schemas, ports, machines, and locks.
    collect_declarations(catalog, &mut resolved);

    // Pass 2: bounded fixpoint for multi-hop `pub import` facades, then diagnostic pass + `use`.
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
    resolve_use_namespaces(catalog, &mut resolved);

    // Pass 3: port/schema/signature hygiene, flow validation, cross-ns visibility, relaxations.
    check_ports_and_signatures(catalog, &mut resolved);
    check_flows(catalog, &mut resolved);
    check_cross_ns_visibility(catalog, &mut resolved);
    check_wired_relaxations(catalog, &mut resolved);

    resolved
}

/// Whether a step must bind the successful return value.
pub(crate) fn requires_binding(ty: Option<&TypeExpr>) -> bool {
    ty.is_some_and(|ty| ty.optional || !matches!(ty.base, BaseType::Void))
}

/// Preserve the original outcome while indexing one channel by tag.
pub(crate) fn channel(
    outcomes: Option<&[OutcomeSpec]>,
) -> impl Iterator<Item = (String, &OutcomeSpec)> {
    outcomes.into_iter().flatten().map(|o| (o.tag.clone(), o))
}
