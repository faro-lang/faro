//! Token-budgeted, deterministic architectural slice query (`faro_slice`).

mod graph;
mod index;
mod query;
mod render;

use std::collections::{BTreeMap, BTreeSet};

use crate::check::e0_resolve::{self, ResolvedCatalog};
use crate::query::OutputFormat;
use crate::syntax::ast::{AttrVal, Visibility};

pub use query::run_slice;
pub(crate) use query::{
    ScopedSliceSelection, make_error_slice_result, resolve_scoped_targets,
    resolve_scoped_targets_from_expanded,
};
use query::{fallback_node_ns, ns_empty_visible};

/// Minimum token budget required to emit a header + top finding (`05` §4.3 `E_BUDGET`).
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

    /// Parses a section name (`contracts`, `machines`, etc.).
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
            "assumptions" => Some(Self::Assumptions),
            "cycles" => Some(Self::Cycles),
            "unknowns" => Some(Self::Unknowns),
            _ => None,
        }
    }
}

/// Visibility filter for [`SliceRequest`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SliceView {
    #[default]
    Full,
    Boundary,
}

/// Structured input to `faro_slice`.
#[derive(Debug, Clone)]
pub struct SliceRequest {
    pub targets: Vec<String>,
    pub default_ns: Option<String>,
    pub radius: usize,
    pub include: BTreeSet<SliceInclude>,
    pub view: SliceView,
    pub max_tokens: usize,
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
    pub id: String,
    pub kind: &'static str,
    pub section: SliceInclude,
    pub public: bool,
    pub summary: String,
    pub priority: u8,
}

/// Error emitted when a slice request has an invalid budget or unknown target ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SliceError {
    pub code: &'static str,
    pub target: String,
    pub message: String,
    pub nearest: Vec<String>,
}

/// Complete deterministic result of `faro_slice`.
#[derive(Debug, Clone)]
pub struct SliceResult {
    pub catalog_name: String,
    pub base_digest: String,
    pub tok_used: usize,
    pub tok_cap: usize,
    pub truncated_count: usize,
    pub more_cursor: Option<String>,
    pub errors: Vec<SliceError>,
    pub nodes: Vec<SliceNode>,
    pub cycles: Vec<String>,
    pub unknowns: Vec<String>,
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
struct TargetResolution {
    hits: Option<Vec<String>>,
    is_boundary: bool,
    origin_ns: Option<String>,
    boundary_ns: Vec<String>,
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
struct MacroCallsiteMeta {
    ns: String,
    callsite_name: String,
    library_rule: String,
    attrs: Vec<(String, AttrVal)>,
}

struct GraphIndex {
    nodes: BTreeMap<String, SliceNode>,
    node_ns_map: BTreeMap<String, String>,
    node_vis_map: BTreeMap<String, Visibility>,
    edges: BTreeMap<String, BTreeSet<String>>,
    short_to_fqns: BTreeMap<String, Vec<String>>,
    ns_nodes: BTreeMap<String, Vec<String>>,
    ns_reexports: BTreeMap<String, Vec<(String, Visibility)>>,
    comp_nodes: BTreeMap<String, Vec<String>>,
    comp_vis_map: BTreeMap<String, Visibility>,
    local_asms: BTreeMap<String, Vec<String>>,
    ds_assumes: BTreeMap<String, Vec<String>>,
    macro_meta_by_synth: BTreeMap<String, MacroCallsiteMeta>,
}

impl GraphIndex {
    const fn new() -> Self {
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
            local_asms: BTreeMap::new(),
            ds_assumes: BTreeMap::new(),
            macro_meta_by_synth: BTreeMap::new(),
        }
    }

    fn add_node(&mut self, ns: &str, short: &str, vis: Visibility, node: SliceNode) {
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

    fn node_ns<'a>(&'a self, id: &'a str) -> &'a str {
        self.node_ns_map
            .get(id)
            .map_or_else(|| fallback_node_ns(id), String::as_str)
    }

    fn add_edge(&mut self, a: &str, b: &str) {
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

    fn node_visible_to(&self, node_id: &str, from_ns: &str) -> bool {
        let def_ns = self.node_ns(node_id);
        if def_ns == from_ns {
            return true;
        }
        if let Some(vis) = self.node_vis_map.get(node_id) {
            return crate::query::is_visible_to(vis, def_ns, from_ns);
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
                let viewers_ok = required_viewers.iter().all(|v| {
                    crate::query::is_visible_to(rvis, target_ns, v) && self.node_visible_to(nid, v)
                });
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
        kind: e0_resolve::SymbolKind,
        field_opt: Option<&str>,
        viewer_ns: Option<&str>,
    ) -> Option<Vec<String>> {
        if kind == e0_resolve::SymbolKind::NamespaceAlias {
            if field_opt.is_none() {
                return self.collect_visible_ns_nodes(resolved, def_ns, viewer_ns);
            }
            return None;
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
            if kind == e0_resolve::SymbolKind::Component && !f.contains('.') {
                let comp_fqn = format!("{def_ns}::{def_name}");
                let machine_fqn = format!("{def_ns}::{f}");
                if self
                    .comp_nodes
                    .get(&comp_fqn)
                    .is_some_and(|ms| ms.iter().any(|m| m == &machine_fqn))
                    && viewer_ns.is_none_or(|v| self.node_visible_to(&machine_fqn, v))
                {
                    return Some(vec![machine_fqn]);
                }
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
                        .is_some_and(|vis| crate::query::is_visible_to(vis, def_ns, v))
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
    ) -> crate::query::ScopedLookup<(Vec<String>, String)> {
        let node_visible = |id: &str, req_viewers: &[String], require_global_pub: bool| -> bool {
            req_viewers.iter().all(|h| self.node_visible_to(id, h))
                && viewer_ns.map_or_else(
                    || !require_global_pub || self.nodes.get(id).is_some_and(|n| n.public),
                    |v| self.node_visible_to(id, v),
                )
        };
        match crate::query::resolve_in_ns_scoped(resolved, start_ns, item, viewer_ns) {
            crate::query::ScopedSymbolHit::NotBound => crate::query::ScopedLookup::NotBound,
            crate::query::ScopedSymbolHit::Inaccessible => crate::query::ScopedLookup::Denied,
            crate::query::ScopedSymbolHit::Namespace {
                target_ns,
                req_viewers,
            } => {
                if field_opt.is_some() {
                    return crate::query::ScopedLookup::Denied;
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
                .map_or(crate::query::ScopedLookup::Denied, |hits| {
                    crate::query::ScopedLookup::Found((hits, target_ns))
                })
            }
            crate::query::ScopedSymbolHit::Item {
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
                    return crate::query::ScopedLookup::Denied;
                };
                let had_hits = !hits.is_empty();
                hits.retain(|id| node_visible(id, &req_viewers, via_cross_ns));
                let empty_comp_ok = hits.is_empty()
                    && !had_hits
                    && field_opt.is_none()
                    && resolved
                        .item_visibility(&def_ns, &def_name)
                        .is_some_and(|dv| {
                            crate::query::all_viewers_visible(
                                dv,
                                &def_ns,
                                &req_viewers,
                                viewer_ns,
                                via_cross_ns,
                            )
                        });
                if hits.is_empty() && !empty_comp_ok {
                    return crate::query::ScopedLookup::Denied;
                }
                crate::query::ScopedLookup::Found((hits, def_ns))
            }
            crate::query::ScopedSymbolHit::MacroChild {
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
                    return crate::query::ScopedLookup::Denied;
                }
                if node_visible(&cand_fqn, &req_viewers, true) {
                    crate::query::ScopedLookup::Found((vec![cand_fqn], def_ns))
                } else {
                    crate::query::ScopedLookup::Denied
                }
            }
            crate::query::ScopedSymbolHit::PeeledUnbound {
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
                            crate::query::ScopedLookup::Found((vec![member_fqn], eff_ns))
                        } else {
                            crate::query::ScopedLookup::Denied
                        };
                    }
                    if has_direct_node || has_direct_comp {
                        return crate::query::ScopedLookup::Denied;
                    }
                    return crate::query::ScopedLookup::NotBound;
                }
                if has_direct_node {
                    return if node_visible(&direct_fqn, &hops, true) {
                        crate::query::ScopedLookup::Found((vec![direct_fqn], eff_ns))
                    } else {
                        crate::query::ScopedLookup::Denied
                    };
                }
                if has_direct_comp {
                    return crate::query::ScopedLookup::Denied;
                }
                crate::query::ScopedLookup::NotBound
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn resolve_target(
        &self,
        resolved: &ResolvedCatalog,
        raw: &str,
        default_ns: Option<&str>,
    ) -> TargetResolution {
        let boundary_only = raw.ends_with("@boundary");
        let stripped = raw.strip_suffix("@boundary").unwrap_or(raw);
        let cleaned = stripped.strip_suffix("::*").unwrap_or(stripped);

        // Unqualified target with `default_ns`: resolve local declarations and visible
        // imports in `default_ns` before global namespace lookup so a 1-segment namespace
        // cannot shadow local items or aliases, and never leak other namespaces via
        // global short-name fallback.
        if !cleaned.contains("::")
            && let Some(from_ns) = default_ns
        {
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
            let (head, field_opt) = match cleaned.split_once('.') {
                Some((h, t)) => (h, Some(t)),
                None => (cleaned, None),
            };
            if let Some(sym) = resolved.symbols.get(from_ns).and_then(|t| t.get(head)) {
                let visible = sym.def_ns == from_ns
                    || sym.kind == e0_resolve::SymbolKind::NamespaceAlias
                    || resolved
                        .item_visibility(&sym.def_ns, &sym.def_name)
                        .is_some_and(|dv| crate::query::is_visible_to(dv, &sym.def_ns, from_ns));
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
                    let origin_ns = (sym.kind == e0_resolve::SymbolKind::NamespaceAlias)
                        .then(|| sym.def_ns.clone());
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
                && let Some(filtered) =
                    self.collect_visible_ns_nodes(resolved, cleaned, Some(from_ns))
            {
                return TargetResolution::found(
                    filtered,
                    boundary_only,
                    Some(cleaned.to_owned()),
                    vec![cleaned.to_owned()],
                );
            }
            return TargetResolution::miss(boundary_only);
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
                        .is_some_and(|vis| crate::query::is_visible_to(vis, &comp_ns, from_ns));
                if !filtered.is_empty() || empty_visible {
                    return TargetResolution::found(filtered, boundary_only, None, vec![comp_ns]);
                }
                return TargetResolution::miss(boundary_only);
            }
            return TargetResolution::found(comp_list.clone(), boundary_only, None, vec![comp_ns]);
        }

        // Qualified `::` target: try longest matching catalog namespace prefix FIRST (so an
        // alias like `import Other::App` cannot shadow catalog FQNs), then fall back to imported
        // namespace aliases under `default_ns`.
        if cleaned.contains("::") {
            let (path_part, field_opt) = match cleaned.split_once('.') {
                Some((head, tail)) => (head, Some(tail)),
                None => (cleaned, None),
            };
            let segs: Vec<String> = path_part.split("::").map(str::to_owned).collect();

            if segs.len() > 1 {
                for split in (1..segs.len()).rev() {
                    let cand_ns = segs[..split].join("::");
                    if self.ns_nodes.contains_key(&cand_ns) {
                        let item = segs[split..].join("::");
                        match self
                            .resolve_scoped_in_ns(resolved, &cand_ns, &item, field_opt, default_ns)
                        {
                            crate::query::ScopedLookup::Found((hits, def_ns)) => {
                                return TargetResolution::found(
                                    hits,
                                    boundary_only,
                                    Some(cand_ns),
                                    vec![def_ns],
                                );
                            }
                            crate::query::ScopedLookup::Denied => {
                                return TargetResolution::miss(boundary_only);
                            }
                            crate::query::ScopedLookup::NotBound => {}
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
            }

            if let Some(from_ns) = default_ns
                && segs.len() > 1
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
                    crate::query::ScopedLookup::Found((hits, def_ns)) => TargetResolution::found(
                        hits,
                        boundary_only,
                        Some(alias_ns.clone()),
                        vec![def_ns],
                    ),
                    crate::query::ScopedLookup::Denied | crate::query::ScopedLookup::NotBound => {
                        TargetResolution::miss(boundary_only)
                    }
                };
            }

            if let Some(from_ns) = default_ns {
                if segs.len() > 1
                    && let Some(sym) = resolved.symbols.get(from_ns).and_then(|t| t.get(&segs[0]))
                    && sym.def_ns != from_ns
                    && sym.kind != e0_resolve::SymbolKind::NamespaceAlias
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
            return TargetResolution::miss(boundary_only);
        }

        // Global unqualified lookup when `default_ns` is `None`.
        if let Some(matches) = self.short_to_fqns.get(cleaned)
            && !matches.is_empty()
        {
            return TargetResolution::found(matches.clone(), boundary_only, None, Vec::new());
        }
        if let Some((comp_short, mem_short)) = cleaned.split_once('.')
            && !mem_short.contains('.')
        {
            let comp_suffix = format!("::{comp_short}");
            let mut mach_hits = Vec::new();
            for (cid, members) in &self.comp_nodes {
                if cid.ends_with(&comp_suffix) {
                    let comp_ns = fallback_node_ns(cid);
                    let candidate = format!("{comp_ns}::{mem_short}");
                    if members.iter().any(|m| m == &candidate) {
                        mach_hits.push(candidate);
                    }
                }
            }
            if !mach_hits.is_empty() {
                return TargetResolution::found(mach_hits, boundary_only, None, Vec::new());
            }
        }
        let mut comp_hits = Vec::new();
        let mut comp_bns = Vec::new();
        let comp_suffix = format!("::{cleaned}");
        for (cid, members) in &self.comp_nodes {
            if cid.ends_with(&comp_suffix) {
                comp_hits.extend(members.iter().cloned());
                let cns = fallback_node_ns(cid);
                if !cns.is_empty() {
                    comp_bns.push(cns.to_owned());
                }
            }
        }
        if !comp_hits.is_empty() || !comp_bns.is_empty() {
            return TargetResolution::found(comp_hits, boundary_only, None, comp_bns);
        }
        for id in self.nodes.keys() {
            if id.ends_with(&comp_suffix) || id.contains(&format!("::{cleaned}.")) {
                comp_hits.push(id.clone());
            }
        }
        if comp_hits.is_empty() {
            TargetResolution::miss(boundary_only)
        } else {
            TargetResolution::found(comp_hits, boundary_only, None, Vec::new())
        }
    }
}
