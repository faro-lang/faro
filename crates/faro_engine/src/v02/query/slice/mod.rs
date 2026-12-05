//! Token-budgeted, deterministic architectural slice query (`faro_slice`) for `.faro` v0.2.

pub mod graph;
pub mod graph_members;
pub mod index;
pub mod query;
pub mod render;
pub mod resolve;

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::v02::ast::{AttrVal, Visibility};

use crate::v02::check::e0_resolve::{ResolvedCatalog, SymbolKind};
use crate::v02::query::OutputFormat;
use crate::v02::query::scoped::{
    ScopedLookup, ScopedSymbolHit, all_viewers_visible, is_visible_to, resolve_in_ns_scoped,
};

pub use query::{
    ScopedSliceSelection, make_error_slice_result, resolve_scoped_targets,
    resolve_scoped_targets_from_expanded, run_slice,
};
use query::{fallback_node_ns, ns_empty_visible};

/// Minimum token budget required to emit a header + top finding (`E_BUDGET`).
pub const MIN_SLICE_TOKENS: usize = 80;

/// Sections that may be requested in a [`SliceRequest`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SliceInclude {
    Contracts,
    Machines,
    Schemas,
    Flows,
    Locks,
    Obligations,
    Invariants,
    Assumptions,
    Cycles,
    Unknowns,
}

impl SliceInclude {
    /// Returns all slice sections enabled by default.
    #[must_use]
    pub fn all() -> BTreeSet<Self> {
        [
            Self::Contracts,
            Self::Machines,
            Self::Schemas,
            Self::Flows,
            Self::Locks,
            Self::Obligations,
            Self::Invariants,
            Self::Assumptions,
            Self::Cycles,
            Self::Unknowns,
        ]
        .into_iter()
        .collect()
    }

    /// Parses a section name (`contracts`, `machines`, `relaxations`, `assumptions`, etc.).
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "contracts" | "ports" => Some(Self::Contracts),
            "machines" => Some(Self::Machines),
            "schemas" | "tables" => Some(Self::Schemas),
            "flows" => Some(Self::Flows),
            "locks" => Some(Self::Locks),
            "obligations" => Some(Self::Obligations),
            "invariants" => Some(Self::Invariants),
            "assumptions" | "relaxations" => Some(Self::Assumptions),
            "cycles" => Some(Self::Cycles),
            "unknowns" => Some(Self::Unknowns),
            _ => None,
        }
    }
}

/// Visibility filter for [`SliceRequest`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SliceView {
    /// Full intra-namespace view (respecting `default_ns` cross-namespace visibility).
    #[default]
    Full,
    /// Public API boundary only (`Visibility::Pub`).
    Boundary,
}

/// Structured input to `v0.2` `faro_slice`.
#[derive(Debug, Clone)]
pub struct SliceRequest {
    /// Optional target symbols, namespaces, or `<ns>@boundary` selectors.
    pub targets: Vec<String>,
    /// Optional viewer namespace enforcing cross-namespace visibility.
    pub default_ns: Option<String>,
    /// BFS hop radius (`0..=2`).
    pub radius: usize,
    /// Sections to include in output.
    pub include: BTreeSet<SliceInclude>,
    /// Full or boundary-only view filter.
    pub view: SliceView,
    /// Hard token cap.
    pub max_tokens: usize,
    /// Output format (`Line` or `Json`).
    pub format: OutputFormat,
}

impl Default for SliceRequest {
    fn default() -> Self {
        Self {
            targets: Vec::new(),
            default_ns: None,
            radius: 1,
            include: SliceInclude::all(),
            view: SliceView::Full,
            max_tokens: 1500,
            format: OutputFormat::Line,
        }
    }
}

/// A single structured slice item (rendered to both compact line and JSON formats).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SliceNode {
    /// Canonical node FQN (`ns::item` or `ns::owner.member`).
    pub id: String,
    /// Node kind (`port`, `machine`, `schema`, `flow`, `invariant`, `lock`, `obligation`, `relaxation`, `source`).
    pub kind: &'static str,
    /// Slice section bucket.
    pub section: SliceInclude,
    /// `true` when globally `pub`.
    pub public: bool,
    /// Compact one-line summary.
    pub summary: String,
    /// Lower priority renders first under tight token budgets.
    pub priority: u8,
}

/// Error emitted when a slice request has an invalid budget or unknown target ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SliceError {
    /// Machine-readable error code (`E_BUDGET`, `E_UNKNOWN_ID`, `E_CATALOG_LOAD`).
    pub code: &'static str,
    /// Offending target string.
    pub target: String,
    /// Human-readable error message.
    pub message: String,
    /// Closest visible candidate IDs for `E_UNKNOWN_ID`.
    pub nearest: Vec<String>,
}

/// Complete deterministic result of `faro_slice`.
#[derive(Debug, Clone)]
pub struct SliceResult {
    /// Catalog name from `faro.toml`.
    pub catalog_name: String,
    /// SHA-256 semantic digest of the catalog.
    pub base_digest: String,
    /// Estimated token count of `rendered`.
    pub tok_used: usize,
    /// Requested token budget.
    pub tok_cap: usize,
    /// Number of omitted nodes/metadata items due to budget truncation.
    pub truncated_count: usize,
    /// Pagination cursor if nodes were truncated.
    pub more_cursor: Option<String>,
    /// Structured errors, if any.
    pub errors: Vec<SliceError>,
    /// Selected nodes in deterministic priority order.
    pub nodes: Vec<SliceNode>,
    /// Cycle diagnostics included in this slice.
    pub cycles: Vec<String>,
    /// Unmodeled ambient-failure warnings included in this slice.
    pub unknowns: Vec<String>,
    /// Final rendered output (`Line` or `Json`).
    pub rendered: String,
}

impl SliceResult {
    /// Returns `true` when zero errors occurred.
    #[must_use]
    pub const fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
}

#[derive(Debug, Clone)]
pub(super) struct TargetResolution {
    pub(super) hits: Option<Vec<String>>,
    pub(super) is_boundary: bool,
    pub(super) origin_ns: Option<String>,
    pub(super) boundary_ns: Vec<String>,
}

impl TargetResolution {
    const fn miss(is_boundary: bool) -> Self {
        Self {
            hits: None,
            is_boundary,
            origin_ns: None,
            boundary_ns: Vec::new(),
        }
    }

    const fn found(
        hits: Vec<String>,
        is_boundary: bool,
        origin_ns: Option<String>,
        boundary_ns: Vec<String>,
    ) -> Self {
        Self {
            hits: Some(hits),
            is_boundary,
            origin_ns,
            boundary_ns,
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct MacroCallsiteMeta {
    pub(super) ns: String,
    pub(super) callsite_name: String,
    pub(super) library_rule: String,
    pub(super) attrs: Vec<(String, AttrVal)>,
}

pub(super) struct GraphIndex {
    pub(super) nodes: BTreeMap<String, SliceNode>,
    pub(super) node_ns_map: BTreeMap<String, String>,
    pub(super) node_vis_map: BTreeMap<String, Visibility>,
    pub(super) edges: BTreeMap<String, BTreeSet<String>>,
    pub(super) short_to_fqns: BTreeMap<String, Vec<String>>,
    pub(super) ns_nodes: BTreeMap<String, Vec<String>>,
    pub(super) ns_reexports: BTreeMap<String, Vec<(String, Visibility)>>,
    pub(super) comp_nodes: BTreeMap<String, Vec<String>>,
    pub(super) comp_vis_map: BTreeMap<String, Visibility>,
    pub(super) local_relaxations: BTreeMap<String, Vec<String>>,
    pub(super) ds_relaxations: BTreeMap<String, Vec<String>>,
    pub(super) macro_meta_by_synth: BTreeMap<String, MacroCallsiteMeta>,
}

impl GraphIndex {
    pub(super) const fn new() -> Self {
        Self {
            nodes: BTreeMap::new(),
            node_ns_map: BTreeMap::new(),
            node_vis_map: BTreeMap::new(),
            edges: BTreeMap::new(),
            short_to_fqns: BTreeMap::new(),
            ns_nodes: BTreeMap::new(),
            ns_reexports: BTreeMap::new(),
            comp_nodes: BTreeMap::new(),
            comp_vis_map: BTreeMap::new(),
            local_relaxations: BTreeMap::new(),
            ds_relaxations: BTreeMap::new(),
            macro_meta_by_synth: BTreeMap::new(),
        }
    }

    pub(super) fn add_node(&mut self, ns: &str, short: &str, vis: Visibility, node: SliceNode) {
        let id = node.id.clone();
        self.nodes.insert(id.clone(), node);
        self.node_ns_map.insert(id.clone(), ns.to_owned());
        self.node_vis_map.insert(id.clone(), vis);
        self.short_to_fqns
            .entry(short.to_owned())
            .or_default()
            .push(id.clone());
        self.ns_nodes.entry(ns.to_owned()).or_default().push(id);
    }

    pub(super) fn node_ns<'a>(&'a self, id: &'a str) -> &'a str {
        self.node_ns_map
            .get(id)
            .map_or_else(|| fallback_node_ns(id), String::as_str)
    }

    pub(super) fn add_edge(&mut self, a: &str, b: &str) {
        if a != b {
            self.edges
                .entry(a.to_owned())
                .or_default()
                .insert(b.to_owned());
            self.edges
                .entry(b.to_owned())
                .or_default()
                .insert(a.to_owned());
        }
    }

    pub(super) fn node_visible_to(&self, node_id: &str, from_ns: &str) -> bool {
        let def_ns = self.node_ns(node_id);
        if def_ns == from_ns {
            return true;
        }
        if let Some(vis) = self.node_vis_map.get(node_id) {
            return is_visible_to(vis, def_ns, from_ns);
        }
        self.nodes.get(node_id).is_some_and(|n| n.public)
    }

    fn collect_visible_ns_nodes(
        &self,
        resolved: &ResolvedCatalog,
        target_ns: &str,
        viewer_ns: Option<&str>,
    ) -> Option<Vec<String>> {
        let viewers: Vec<&str> = viewer_ns.into_iter().collect();
        self.collect_visible_ns_nodes_multi(resolved, target_ns, &viewers, viewer_ns.is_none())
    }

    fn collect_visible_ns_nodes_multi(
        &self,
        resolved: &ResolvedCatalog,
        target_ns: &str,
        required_viewers: &[&str],
        global_pub_only: bool,
    ) -> Option<Vec<String>> {
        let ns_list = self.ns_nodes.get(target_ns)?;
        let mut filtered: Vec<String> = ns_list
            .iter()
            .filter(|id| {
                required_viewers.iter().all(|v| self.node_visible_to(id, v))
                    && (!global_pub_only
                        || required_viewers.is_empty()
                        || self.nodes.get(*id).is_some_and(|n| n.public))
            })
            .cloned()
            .collect();
        if let Some(reexports) = self.ns_reexports.get(target_ns) {
            for (nid, rvis) in reexports {
                let viewers_ok = required_viewers
                    .iter()
                    .all(|v| is_visible_to(rvis, target_ns, v) && self.node_visible_to(nid, v));
                let global_ok = !global_pub_only
                    || (*rvis == Visibility::Pub && self.nodes.get(nid).is_some_and(|n| n.public));
                if viewers_ok && global_ok && !filtered.contains(nid) {
                    filtered.push(nid.clone());
                }
            }
        }
        let empty_ok = ns_list.is_empty()
            && self.ns_reexports.get(target_ns).is_none_or(Vec::is_empty)
            && required_viewers
                .iter()
                .all(|v| ns_empty_visible(resolved, target_ns, v));
        if (required_viewers.is_empty() && global_pub_only) || !filtered.is_empty() || empty_ok {
            Some(filtered)
        } else {
            None
        }
    }

    fn resolve_symbol_nodes(
        &self,
        resolved: &ResolvedCatalog,
        def_ns: &str,
        def_name: &str,
        kind: SymbolKind,
        field_opt: Option<&str>,
        viewer_ns: Option<&str>,
    ) -> Option<Vec<String>> {
        if kind == SymbolKind::NamespaceAlias {
            return field_opt
                .is_none()
                .then(|| self.collect_visible_ns_nodes(resolved, def_ns, viewer_ns))
                .flatten();
        }
        if let Some(f) = field_opt {
            let target_fqn = format!("{def_ns}::{def_name}.{f}");
            if self.nodes.contains_key(&target_fqn) {
                if let Some(v) = viewer_ns
                    && !self.node_visible_to(&target_fqn, v)
                {
                    return None;
                }
                return Some(vec![target_fqn]);
            }
            return None;
        }
        let target_fqn = format!("{def_ns}::{def_name}");
        if self.nodes.contains_key(&target_fqn) {
            if let Some(v) = viewer_ns
                && !self.node_visible_to(&target_fqn, v)
            {
                return None;
            }
            return Some(vec![target_fqn]);
        }
        if let Some(members) = self.comp_nodes.get(&target_fqn) {
            let filtered: Vec<String> = members
                .iter()
                .filter(|id| viewer_ns.is_none_or(|v| self.node_visible_to(id, v)))
                .cloned()
                .collect();
            let empty_visible = members.is_empty()
                && viewer_ns.is_none_or(|v| {
                    self.comp_vis_map
                        .get(&target_fqn)
                        .is_some_and(|vis| is_visible_to(vis, def_ns, v))
                });
            if viewer_ns.is_none() || !filtered.is_empty() || empty_visible {
                return Some(filtered);
            }
            return None;
        }
        None
    }

    #[allow(clippy::too_many_lines)]
    fn resolve_scoped_in_ns(
        &self,
        resolved: &ResolvedCatalog,
        start_ns: &str,
        item: &str,
        field_opt: Option<&str>,
        viewer_ns: Option<&str>,
    ) -> ScopedLookup<(Vec<String>, String)> {
        let node_visible = |id: &str, req_viewers: &[String], require_global_pub: bool| -> bool {
            req_viewers.iter().all(|h| self.node_visible_to(id, h))
                && viewer_ns.map_or_else(
                    || !require_global_pub || self.nodes.get(id).is_some_and(|n| n.public),
                    |v| self.node_visible_to(id, v),
                )
        };
        match resolve_in_ns_scoped(resolved, start_ns, item, viewer_ns) {
            ScopedSymbolHit::NotBound => ScopedLookup::NotBound,
            ScopedSymbolHit::Inaccessible => ScopedLookup::Denied,
            ScopedSymbolHit::Namespace {
                target_ns,
                req_viewers,
            } => {
                if field_opt.is_some() {
                    return ScopedLookup::Denied;
                }
                let mut refs: Vec<&str> = req_viewers.iter().map(String::as_str).collect();
                if let Some(v) = viewer_ns
                    && !refs.contains(&v)
                {
                    refs.push(v);
                }
                self.collect_visible_ns_nodes_multi(
                    resolved,
                    &target_ns,
                    &refs,
                    viewer_ns.is_none(),
                )
                .map_or(ScopedLookup::Denied, |hits| {
                    ScopedLookup::Found((hits, target_ns))
                })
            }
            ScopedSymbolHit::Item {
                def_ns,
                def_name,
                kind,
                req_viewers,
                via_cross_ns,
            } => {
                let first_viewer = req_viewers.first().map(String::as_str).or(viewer_ns);
                let Some(mut hits) = self.resolve_symbol_nodes(
                    resolved,
                    &def_ns,
                    &def_name,
                    kind,
                    field_opt,
                    first_viewer,
                ) else {
                    return ScopedLookup::Denied;
                };
                let had_hits = !hits.is_empty();
                hits.retain(|id| node_visible(id, &req_viewers, via_cross_ns));
                let empty_comp_ok = hits.is_empty()
                    && !had_hits
                    && field_opt.is_none()
                    && resolved
                        .item_visibility(&def_ns, &def_name)
                        .is_some_and(|dv| {
                            all_viewers_visible(dv, &def_ns, &req_viewers, viewer_ns, via_cross_ns)
                        });
                if hits.is_empty() && !empty_comp_ok {
                    return ScopedLookup::Denied;
                }
                ScopedLookup::Found((hits, def_ns))
            }
            ScopedSymbolHit::MacroChild {
                def_ns,
                def_name,
                tail,
                req_viewers,
            } => {
                let mut cand_fqn = format!("{def_ns}::{def_name}::{tail}");
                if let Some(f) = field_opt {
                    cand_fqn.push('.');
                    cand_fqn.push_str(f);
                }
                if !self.nodes.contains_key(&cand_fqn) {
                    return ScopedLookup::Denied;
                }
                if node_visible(&cand_fqn, &req_viewers, true) {
                    ScopedLookup::Found((vec![cand_fqn], def_ns))
                } else {
                    ScopedLookup::Denied
                }
            }
            ScopedSymbolHit::PeeledUnbound {
                eff_ns,
                eff_item,
                hops,
            } => {
                let direct_fqn = format!("{eff_ns}::{eff_item}");
                let has_direct_node =
                    self.nodes.contains_key(&direct_fqn) && self.node_ns(&direct_fqn) == eff_ns;
                let has_direct_comp = self.comp_nodes.get(&direct_fqn).is_some_and(|ms| {
                    ms.first()
                        .map_or_else(|| fallback_node_ns(&direct_fqn), |m| self.node_ns(m))
                        == eff_ns
                });
                if let Some(f) = field_opt {
                    let member_fqn = format!("{direct_fqn}.{f}");
                    if self.nodes.contains_key(&member_fqn) && self.node_ns(&member_fqn) == eff_ns {
                        return if node_visible(&member_fqn, &hops, true) {
                            ScopedLookup::Found((vec![member_fqn], eff_ns))
                        } else {
                            ScopedLookup::Denied
                        };
                    }
                    return if has_direct_node || has_direct_comp {
                        ScopedLookup::Denied
                    } else {
                        ScopedLookup::NotBound
                    };
                }
                if has_direct_node {
                    return if node_visible(&direct_fqn, &hops, true) {
                        ScopedLookup::Found((vec![direct_fqn], eff_ns))
                    } else {
                        ScopedLookup::Denied
                    };
                }
                if has_direct_comp {
                    ScopedLookup::Denied
                } else {
                    ScopedLookup::NotBound
                }
            }
        }
    }
}
