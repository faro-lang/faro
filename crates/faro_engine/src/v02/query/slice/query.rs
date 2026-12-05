//! Slice seed resolution, visibility filtering, radius BFS, and top-level `run_slice` entry point
//! for `.faro` v0.2.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::v02::catalog::Catalog;
use crate::v02::check::CheckReport;
use crate::v02::check::e0_resolve::{self, ResolvedCatalog};
use crate::v02::expand::ExpandedCatalog;
use crate::v02::query::scoped::is_visible_to;
use crate::v02::query::{OutputFormat, estimate_tokens, nearest_candidates};

use super::index::{build_graph_index, format_macro_callsite_hint};
use super::render::{collect_unknowns, fit_to_budget, render_slice_error};
use super::{
    GraphIndex, MIN_SLICE_TOKENS, SliceError, SliceInclude, SliceNode, SliceRequest, SliceResult,
    SliceView, TargetResolution,
};

/// Builds a budget-capped error [`SliceResult`] payload.
#[must_use]
pub fn make_error_slice_result(
    catalog_name: &str,
    base_digest: String,
    max_tokens: usize,
    errors: Vec<SliceError>,
    format: OutputFormat,
) -> SliceResult {
    let short_base = crate::v02::query::short_digest(&base_digest);
    let (rendered, truncated_count) =
        render_slice_error(catalog_name, &short_base, max_tokens, &errors, format);
    SliceResult {
        catalog_name: catalog_name.to_owned(),
        base_digest,
        tok_used: estimate_tokens(&rendered),
        tok_cap: max_tokens,
        truncated_count,
        more_cursor: None,
        errors,
        nodes: Vec::new(),
        cycles: Vec::new(),
        unknowns: Vec::new(),
        rendered,
    }
}

/// Visibility-checked node scope returned by [`resolve_scoped_targets`] for reuse by `faro_packet`.
#[derive(Debug, Clone)]
pub struct ScopedSliceSelection {
    /// Selected node FQNs within radius 1.
    pub node_ids: BTreeSet<String>,
    /// Explicitly targeted seed node FQNs.
    pub seed_ids: BTreeSet<String>,
    /// Owning namespace per selected node.
    pub node_ns_map: BTreeMap<String, String>,
    /// All catalog node FQNs visible to the current viewer/view.
    pub visible_ids: BTreeSet<String>,
    /// All globally `pub` node FQNs in the catalog.
    pub public_ids: BTreeSet<String>,
    /// Namespaces restricted to `@boundary` (`pub` only).
    pub boundary_namespaces: BTreeSet<String>,
    /// Nodes reached strictly via `@boundary` or facade re-exports.
    pub boundary_only_nodes: BTreeSet<String>,
    /// Unmodeled ambient-failure warnings in scope.
    pub unknowns: Vec<String>,
    /// Count of port nodes in scope.
    pub total_ports: usize,
}

impl ScopedSliceSelection {
    /// Returns `true` when `target_fqn` is visible to the current query from `from_node_id` in
    /// `from_ns`.
    #[must_use]
    pub fn is_ref_visible(&self, from_node_id: &str, from_ns: &str, target_fqn: &str) -> bool {
        if !self.visible_ids.contains(target_fqn) {
            return false;
        }
        if self.boundary_namespaces.contains(from_ns)
            || self.boundary_only_nodes.contains(from_node_id)
        {
            return self.public_ids.contains(target_fqn);
        }
        true
    }
}

/// Resolves `targets` with radius 1 using identical `faro_slice` visibility and `@boundary` rules.
///
/// # Errors
///
/// Returns the [`SliceError`] list if any target is unknown or inaccessible from `default_ns`.
pub fn resolve_scoped_targets(
    raw_catalog: &Catalog,
    check: &CheckReport,
    targets: &[String],
    default_ns: Option<&str>,
) -> Result<ScopedSliceSelection, Vec<SliceError>> {
    let resolved = e0_resolve::resolve_catalog(&check.expanded.catalog);
    resolve_scoped_targets_from_expanded(
        raw_catalog,
        &check.expanded,
        &resolved,
        targets,
        default_ns,
    )
}

/// Resolves `targets` with radius 1 over an already-expanded and resolved `v0.2` catalog.
///
/// # Errors
///
/// Returns the [`SliceError`] list if any target is unknown or inaccessible from `default_ns`.
pub fn resolve_scoped_targets_from_expanded(
    raw_catalog: &Catalog,
    expanded_cat: &ExpandedCatalog,
    resolved: &ResolvedCatalog,
    targets: &[String],
    default_ns: Option<&str>,
) -> Result<ScopedSliceSelection, Vec<SliceError>> {
    let expanded = &expanded_cat.catalog;
    let index = build_graph_index(raw_catalog, expanded, &expanded_cat.origins, resolved);
    let req = SliceRequest {
        targets: targets.to_vec(),
        default_ns: default_ns.map(str::to_owned),
        radius: 1,
        include: SliceInclude::all(),
        view: SliceView::Full,
        max_tokens: 100_000,
        format: OutputFormat::Line,
    };
    let (full_seeds, boundary_seeds, boundary_namespaces, errors) =
        resolve_slice_seeds(&index, resolved, &req);
    if !errors.is_empty() {
        return Err(errors);
    }
    let (visited_full, visited_boundary) = bfs_radius(
        &index,
        &full_seeds,
        &boundary_seeds,
        1,
        SliceView::Full,
        &boundary_namespaces,
        default_ns,
    );
    let reachable: BTreeSet<String> = visited_full.union(&visited_boundary).cloned().collect();
    let mut nodes: Vec<SliceNode> = reachable
        .into_iter()
        .filter_map(|id| index.nodes.get(&id).cloned())
        .filter(|n| {
            node_allowed_by_view(&index, n, SliceView::Full, &boundary_namespaces, default_ns)
        })
        .collect();
    nodes.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then_with(|| a.section.cmp(&b.section))
            .then_with(|| a.id.cmp(&b.id))
    });
    let node_ids: BTreeSet<String> = nodes.iter().map(|n| n.id.clone()).collect();
    let seed_ids: BTreeSet<String> = full_seeds
        .union(&boundary_seeds)
        .filter(|id| node_ids.contains(*id))
        .cloned()
        .collect();
    let node_ns_map: BTreeMap<String, String> = nodes
        .iter()
        .map(|n| (n.id.clone(), index.node_ns(&n.id).to_owned()))
        .collect();
    let boundary_only_nodes: BTreeSet<String> = visited_boundary
        .difference(&visited_full)
        .filter(|id| node_ids.contains(*id))
        .cloned()
        .collect();
    let visible_ids: BTreeSet<String> = index
        .nodes
        .values()
        .filter(|n| {
            node_allowed_by_view(&index, n, SliceView::Full, &boundary_namespaces, default_ns)
        })
        .map(|n| n.id.clone())
        .collect();
    let public_ids: BTreeSet<String> = index
        .nodes
        .values()
        .filter(|n| n.public)
        .map(|n| n.id.clone())
        .collect();
    let unknowns = collect_unknowns(expanded, &nodes);
    let total_ports = nodes.iter().filter(|n| n.kind == "port").count();
    Ok(ScopedSliceSelection {
        node_ids,
        seed_ids,
        node_ns_map,
        visible_ids,
        public_ids,
        boundary_namespaces,
        boundary_only_nodes,
        unknowns,
        total_ports,
    })
}

/// Runs a deterministic, token-budgeted `faro_slice` query over `raw_catalog` and its [`CheckReport`].
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn run_slice(raw_catalog: &Catalog, check: &CheckReport, req: &SliceRequest) -> SliceResult {
    let base_digest = check.semantic_digest.clone();
    let short_base = crate::v02::query::short_digest(&base_digest);
    if req.max_tokens < MIN_SLICE_TOKENS {
        let err = SliceError {
            code: "E_BUDGET",
            target: String::new(),
            message: format!(
                "max_tokens={} is below minimum required budget ({MIN_SLICE_TOKENS})",
                req.max_tokens
            ),
            nearest: Vec::new(),
        };
        return make_error_slice_result(
            &raw_catalog.manifest.name,
            base_digest,
            req.max_tokens,
            vec![err],
            req.format,
        );
    }

    let expanded = &check.expanded.catalog;
    let resolved = e0_resolve::resolve_catalog(expanded);
    let index = build_graph_index(raw_catalog, expanded, &check.expanded.origins, &resolved);
    let (full_seeds, boundary_seeds, boundary_namespaces, errors) =
        resolve_slice_seeds(&index, &resolved, req);
    if !errors.is_empty() {
        return make_error_slice_result(
            &raw_catalog.manifest.name,
            base_digest,
            req.max_tokens,
            errors,
            req.format,
        );
    }

    let radius = req.radius.min(2);
    let (visited_full, visited_boundary) = bfs_radius(
        &index,
        &full_seeds,
        &boundary_seeds,
        radius,
        req.view,
        &boundary_namespaces,
        req.default_ns.as_deref(),
    );
    let reachable: BTreeSet<String> = visited_full.union(&visited_boundary).cloned().collect();
    let mut selected: Vec<SliceNode> = reachable
        .into_iter()
        .filter_map(|id| index.nodes.get(&id).cloned())
        .filter(|n| req.include.contains(&n.section))
        .filter(|n| {
            node_allowed_by_view(
                &index,
                n,
                req.view,
                &boundary_namespaces,
                req.default_ns.as_deref(),
            )
        })
        .map(|mut n| {
            if n.kind == "machine"
                && let Some(meta) = index.macro_meta_by_synth.get(&n.id)
            {
                let node_boundary_only = !visited_full.contains(&n.id);
                let hint = format_macro_callsite_hint(
                    meta,
                    raw_catalog,
                    &resolved,
                    req.default_ns.as_deref(),
                    req.view,
                    &boundary_namespaces,
                    node_boundary_only,
                );
                n.summary.push_str(&hint);
            }
            n
        })
        .collect();
    selected.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then_with(|| a.section.cmp(&b.section))
            .then_with(|| a.id.cmp(&b.id))
    });

    let include_cycles = req.include.contains(&SliceInclude::Cycles);
    let cycles = if include_cycles {
        collect_cycle_strings(check)
    } else {
        Vec::new()
    };
    let unknowns = if req.include.contains(&SliceInclude::Unknowns) {
        collect_unknowns(expanded, &selected)
    } else {
        Vec::new()
    };

    let Some(fitted) = fit_to_budget(
        &raw_catalog.manifest.name,
        &short_base,
        req.max_tokens,
        req.format,
        &selected,
        &cycles,
        &unknowns,
        include_cycles,
    ) else {
        let err = SliceError {
            code: "E_BUDGET",
            target: String::new(),
            message: format!(
                "max_tokens={} is too small to fit the minimal response envelope",
                req.max_tokens
            ),
            nearest: Vec::new(),
        };
        return make_error_slice_result(
            &raw_catalog.manifest.name,
            base_digest,
            req.max_tokens,
            vec![err],
            req.format,
        );
    };
    let tok_used = estimate_tokens(&fitted.rendered);

    SliceResult {
        catalog_name: raw_catalog.manifest.name.clone(),
        base_digest,
        tok_used,
        tok_cap: req.max_tokens,
        truncated_count: fitted.truncated_count,
        more_cursor: fitted.more_cursor,
        errors,
        nodes: fitted.nodes,
        cycles: fitted.cycles,
        unknowns: fitted.unknowns,
        rendered: fitted.rendered,
    }
}

pub(super) fn fallback_node_ns(id: &str) -> &str {
    id.rsplit_once("::").map_or("", |(ns, _)| ns)
}

pub(super) fn ns_empty_visible(
    resolved: &ResolvedCatalog,
    target_ns: &str,
    viewer_ns: &str,
) -> bool {
    if target_ns == viewer_ns {
        return true;
    }
    match resolved.symbols.get(target_ns) {
        None => true,
        Some(table) if table.is_empty() => true,
        Some(table) => table
            .values()
            .any(|sym| is_visible_to(&sym.vis, target_ns, viewer_ns)),
    }
}

fn node_allowed_by_view(
    index: &GraphIndex,
    node: &SliceNode,
    view: SliceView,
    boundary_namespaces: &BTreeSet<String>,
    default_ns: Option<&str>,
) -> bool {
    if let Some(from_ns) = default_ns
        && !index.node_visible_to(&node.id, from_ns)
    {
        return false;
    }
    if view == SliceView::Boundary {
        return node.public;
    }
    if boundary_namespaces.contains(index.node_ns(&node.id)) {
        return node.public;
    }
    true
}

#[allow(clippy::too_many_lines)]
fn resolve_slice_seeds(
    index: &GraphIndex,
    resolved: &ResolvedCatalog,
    req: &SliceRequest,
) -> (
    BTreeSet<String>,
    BTreeSet<String>,
    BTreeSet<String>,
    Vec<SliceError>,
) {
    let mut errors = Vec::new();
    let mut full_seeds = BTreeSet::new();
    let mut boundary_seeds = BTreeSet::new();
    let mut boundary_namespaces = BTreeSet::new();
    let mut explicit_full_namespaces = BTreeSet::new();
    if req.targets.is_empty() {
        let from_ns = req.default_ns.as_deref();
        for (id, node) in &index.nodes {
            if !from_ns.is_none_or(|ns| index.node_visible_to(id, ns)) {
                continue;
            }
            if req.view == SliceView::Full {
                full_seeds.insert(id.clone());
            } else if node.public {
                boundary_seeds.insert(id.clone());
            }
        }
        return (full_seeds, boundary_seeds, boundary_namespaces, errors);
    }
    for target in &req.targets {
        let TargetResolution {
            hits: found,
            is_boundary,
            origin_ns,
            boundary_ns,
        } = index.resolve_target(resolved, target, req.default_ns.as_deref());
        let Some(matched) = found else {
            let boundary_filter = req.view == SliceView::Boundary || is_boundary;
            let from_ns_opt = req.default_ns.as_deref();
            let node_candidates = index.nodes.iter().filter_map(|(id, node)| {
                if boundary_filter && !node.public {
                    return None;
                }
                if let Some(from_ns) = from_ns_opt
                    && !index.node_visible_to(id, from_ns)
                {
                    return None;
                }
                Some(id.as_str())
            });
            let comp_candidates = index.comp_nodes.iter().filter_map(|(cid, members)| {
                if boundary_filter
                    && !members
                        .iter()
                        .any(|mid| index.nodes.get(mid).is_some_and(|n| n.public))
                {
                    return None;
                }
                if let Some(from_ns) = from_ns_opt
                    && fallback_node_ns(cid) != from_ns
                    && !members
                        .iter()
                        .any(|mid| index.node_visible_to(mid, from_ns))
                {
                    return None;
                }
                Some(cid.as_str())
            });
            let ns_candidates = index.ns_nodes.iter().filter_map(|(ns_key, ns_members)| {
                if boundary_filter
                    && !ns_members
                        .iter()
                        .any(|mid| index.nodes.get(mid).is_some_and(|n| n.public))
                {
                    return None;
                }
                if let Some(from_ns) = from_ns_opt
                    && ns_key != from_ns
                    && !ns_members
                        .iter()
                        .any(|mid| index.node_visible_to(mid, from_ns))
                {
                    return None;
                }
                Some(ns_key.as_str())
            });
            let candidates: Vec<&str> = node_candidates
                .chain(ns_candidates)
                .chain(comp_candidates)
                .collect();
            errors.push(SliceError {
                code: "E_UNKNOWN_ID",
                target: target.clone(),
                message: format!("unknown slice target `{target}`"),
                nearest: nearest_candidates(target, candidates, 3),
            });
            continue;
        };
        if is_boundary {
            if let Some(ons) = &origin_ns
                && index.ns_nodes.contains_key(ons.as_str())
            {
                boundary_namespaces.insert(ons.clone());
            }
            for bns in boundary_ns {
                if !bns.is_empty() && index.ns_nodes.contains_key(bns.as_str()) {
                    boundary_namespaces.insert(bns);
                }
            }
            for id in matched {
                let ns = index.node_ns(&id);
                if !ns.is_empty() {
                    boundary_namespaces.insert(ns.to_owned());
                }
                if index.nodes.get(&id).is_some_and(|n| n.public) {
                    boundary_seeds.insert(id);
                }
            }
        } else {
            for id in matched {
                let is_facade_reexport = origin_ns
                    .as_deref()
                    .is_some_and(|ons| index.node_ns(&id) != ons);
                if is_facade_reexport {
                    if index.nodes.get(&id).is_some_and(|n| n.public) {
                        boundary_seeds.insert(id);
                    } else if req.default_ns.is_some() && req.view == SliceView::Full {
                        full_seeds.insert(id);
                    }
                } else if req.view == SliceView::Full {
                    let ns = index.node_ns(&id);
                    if !ns.is_empty() {
                        explicit_full_namespaces.insert(ns.to_owned());
                    }
                    full_seeds.insert(id);
                } else if index.nodes.get(&id).is_some_and(|n| n.public) {
                    boundary_seeds.insert(id);
                }
            }
        }
    }
    for full_ns in &explicit_full_namespaces {
        boundary_namespaces.remove(full_ns);
    }
    (full_seeds, boundary_seeds, boundary_namespaces, errors)
}

fn collect_cycle_strings(check: &CheckReport) -> Vec<String> {
    let set: BTreeSet<String> = check
        .diagnostics
        .iter()
        .filter(|(_, d)| {
            matches!(
                d.code,
                "E_NAMESPACE_IMPORT_CYCLE"
                    | "E_COMPONENT_CYCLE"
                    | "E_SCHEMA_FK_CYCLE"
                    | "E_LOCK_ORDER_CYCLE"
                    | "E_UNBOUNDED_FLOW_CYCLE"
            )
        })
        .map(|(_, d)| format!("{}: {}", d.code, d.message))
        .collect();
    set.into_iter().collect()
}

fn bfs_radius(
    index: &GraphIndex,
    full_seeds: &BTreeSet<String>,
    boundary_seeds: &BTreeSet<String>,
    radius: usize,
    view: SliceView,
    boundary_namespaces: &BTreeSet<String>,
    default_ns: Option<&str>,
) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut visited_full = BTreeSet::new();
    let mut visited_boundary = BTreeSet::new();
    let mut queue = VecDeque::new();
    for s in full_seeds {
        if index
            .nodes
            .get(s)
            .is_some_and(|n| node_allowed_by_view(index, n, view, boundary_namespaces, default_ns))
            && visited_full.insert(s.clone())
        {
            queue.push_back((s.clone(), 0usize, false));
        }
    }
    for s in boundary_seeds {
        if index.nodes.get(s).is_some_and(|n| {
            n.public && node_allowed_by_view(index, n, view, boundary_namespaces, default_ns)
        }) && !visited_full.contains(s)
            && visited_boundary.insert(s.clone())
        {
            queue.push_back((s.clone(), 0usize, true));
        }
    }
    while let Some((cur, dist, boundary_only)) = queue.pop_front() {
        if dist >= radius {
            continue;
        }
        if let Some(neighbors) = index.edges.get(&cur) {
            for next in neighbors {
                let allowed = index.nodes.get(next).is_some_and(|n| {
                    (!boundary_only || n.public)
                        && node_allowed_by_view(index, n, view, boundary_namespaces, default_ns)
                });
                if !allowed {
                    continue;
                }
                if boundary_only {
                    if !visited_full.contains(next) && visited_boundary.insert(next.clone()) {
                        queue.push_back((next.clone(), dist + 1, true));
                    }
                } else if visited_full.insert(next.clone()) {
                    queue.push_back((next.clone(), dist + 1, false));
                }
            }
        }
    }
    (visited_full, visited_boundary)
}
