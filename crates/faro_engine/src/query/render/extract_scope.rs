//! Scoping (`--ns`, `--target`) and visibility/diagnostic-scope filtering for [`RenderDocument`].

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::{ResolvedCatalog, SymbolKind, collect_flow_steps};
use crate::diag::{Diagnostic, Severity, Span};
use crate::expand::ExpandedCatalog;
use crate::query::is_visible_to;
use crate::query::sensitivity::is_fqn_visible_to;
use crate::query::slice::resolve_scoped_targets_from_expanded;
use crate::syntax::ast::{
    AtomicSpec, ColAttr, CompMemberKind, PortClause, SchemaMember, TopEntryKind,
};

use super::extract_topology::find_attr_ref_fqn;
use super::{RenderError, RenderRequest};

/// Synthetic external viewer namespace whose [`is_visible_to`] predicate matches ONLY
/// `Visibility::Pub`, enforcing `@boundary` encapsulation uniformly across all extractors.
pub(super) const BOUNDARY_VIEWER_NS: &str = "<boundary>";

/// Scope filter computed from `--target` (including `@boundary`) and/or `--ns`.
pub(super) struct ScopeFilter {
    pub(super) active: bool,
    pub(super) viewer_ns: Option<String>,
    pub(super) node_ids: BTreeSet<String>,
    pub(super) component_fqns: BTreeSet<String>,
    pub(super) datastore_fqns: BTreeSet<String>,
    pub(super) namespaces: BTreeSet<String>,
    pub(super) boundary_namespaces: BTreeSet<String>,
    pub(super) boundary_only_nodes: BTreeSet<String>,
    pub(super) scope_label: String,
}

impl ScopeFilter {
    pub(super) fn unrestricted() -> Self {
        Self {
            active: false,
            viewer_ns: None,
            node_ids: BTreeSet::new(),
            component_fqns: BTreeSet::new(),
            datastore_fqns: BTreeSet::new(),
            namespaces: BTreeSet::new(),
            boundary_namespaces: BTreeSet::new(),
            boundary_only_nodes: BTreeSet::new(),
            scope_label: "whole catalog".to_owned(),
        }
    }

    pub(super) fn includes_node(&self, fqn: &str) -> bool {
        !self.active || self.node_ids.contains(fqn)
    }

    pub(super) fn includes_component(&self, fqn: &str) -> bool {
        !self.active || self.component_fqns.contains(fqn)
    }

    pub(super) fn includes_datastore(&self, fqn: &str) -> bool {
        !self.active || self.datastore_fqns.contains(fqn)
    }

    pub(super) fn includes_namespace(&self, ns: &str) -> bool {
        !self.active || self.namespaces.contains(ns)
    }

    pub(super) fn includes_any(&self, fqn: &str) -> bool {
        !self.active
            || self.node_ids.contains(fqn)
            || self.component_fqns.contains(fqn)
            || self.datastore_fqns.contains(fqn)
    }

    pub(super) fn is_boundary_constrained(&self, def_ns: &str, fqn: Option<&str>) -> bool {
        self.boundary_namespaces.contains(def_ns)
            || fqn.is_some_and(|f| self.boundary_only_nodes.contains(f))
    }

    pub(super) fn has_boundary_constraints(&self) -> bool {
        !self.boundary_namespaces.is_empty() || !self.boundary_only_nodes.is_empty()
    }

    /// Returns the effective viewer namespace for an item in `def_ns` (optionally identified by
    /// `fqn`): `Some(BOUNDARY_VIEWER_NS)` whenever `@boundary` constrains that item/namespace,
    /// otherwise `self.viewer_ns.as_deref()`.
    pub(super) fn effective_viewer_for<'a>(
        &'a self,
        def_ns: &str,
        fqn: Option<&str>,
    ) -> Option<&'a str> {
        if self.is_boundary_constrained(def_ns, fqn) {
            Some(BOUNDARY_VIEWER_NS)
        } else {
            self.viewer_ns.as_deref()
        }
    }

    /// Checks whether a symbol with visibility `vis` in `(target_ns, target_fqn)` is visible
    /// under `base_viewer` AND under `BOUNDARY_VIEWER_NS` whenever `(target_ns, target_fqn)` is
    /// `@boundary`-constrained.
    pub(super) fn is_vis_allowed_for(
        &self,
        vis: &crate::syntax::ast::Visibility,
        target_ns: &str,
        target_fqn: Option<&str>,
        base_viewer: Option<&str>,
    ) -> bool {
        if let Some(vns) = base_viewer
            && !is_visible_to(vis, target_ns, vns)
        {
            return false;
        }
        if self.is_boundary_constrained(target_ns, target_fqn)
            && !is_visible_to(vis, target_ns, BOUNDARY_VIEWER_NS)
        {
            return false;
        }
        true
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_scope_filter(
    raw_catalog: &Catalog,
    expanded: &ExpandedCatalog,
    resolved: &ResolvedCatalog,
    req: &RenderRequest,
) -> Result<ScopeFilter, RenderError> {
    if req.targets.is_empty() && req.default_ns.is_none() {
        return Ok(ScopeFilter::unrestricted());
    }

    if req.targets.is_empty() {
        let Some(ns) = req.default_ns.as_deref() else {
            return Ok(ScopeFilter::unrestricted());
        };
        if !expanded.catalog.files.contains_key(ns) {
            return Err(RenderError::new(
                "E_UNKNOWN_ID",
                format!("unknown namespace `{ns}`"),
            ));
        }
        let mut node_ids = BTreeSet::new();
        let mut component_fqns = BTreeSet::new();
        let mut datastore_fqns = BTreeSet::new();
        let mut namespaces = BTreeSet::new();
        namespaces.insert(ns.to_owned());

        if let Some(cf) = expanded.catalog.files.get(ns) {
            for entry in &cf.file.entries {
                match &entry.kind {
                    TopEntryKind::Datastore(d) => {
                        datastore_fqns.insert(format!("{ns}::{}", d.name));
                    }
                    TopEntryKind::Schema(s) => {
                        node_ids.insert(format!("{ns}::{}", s.name));
                        if let Some(ds) = &s.datastore
                            && let Some((dns, dname)) = resolved.resolve_item(ns, ds)
                            && is_item_visible(resolved, &dns, &dname, ns)
                        {
                            datastore_fqns.insert(format!("{dns}::{dname}"));
                            namespaces.insert(dns);
                        }
                        if let Some(owner_fqn) = find_attr_ref_fqn(&s.attrs, "owner", ns, resolved)
                            && let Some((ons, oname)) = owner_fqn.rsplit_once("::")
                            && is_item_visible(resolved, ons, oname, ns)
                        {
                            namespaces.insert(ons.to_owned());
                            component_fqns.insert(owner_fqn);
                        }
                        for mem in &s.members {
                            if let SchemaMember::Column(col) = mem {
                                for attr in &col.attrs {
                                    if let ColAttr::Fk { target, .. } = attr
                                        && let Some((tns, tname)) =
                                            resolved.resolve_item(ns, &target.path)
                                        && is_item_visible(resolved, &tns, &tname, ns)
                                    {
                                        node_ids.insert(format!("{tns}::{tname}"));
                                        namespaces.insert(tns);
                                    }
                                }
                            }
                        }
                    }
                    TopEntryKind::Component(c) => {
                        let cfqn = format!("{ns}::{}", c.name);
                        component_fqns.insert(cfqn);
                        for dep in &c.deps {
                            if let Some((dns, dname)) = resolved.resolve_item(ns, dep)
                                && is_item_visible(resolved, &dns, &dname, ns)
                            {
                                component_fqns.insert(format!("{dns}::{dname}"));
                                namespaces.insert(dns);
                            }
                        }
                        for dep in &c.async_deps {
                            if let Some((dns, dname)) = resolved.resolve_item(ns, dep)
                                && is_item_visible(resolved, &dns, &dname, ns)
                            {
                                component_fqns.insert(format!("{dns}::{dname}"));
                                namespaces.insert(dns);
                            }
                        }
                        for md in &c.modifies {
                            if let Some((mns, mname)) = resolved.resolve_item(ns, md)
                                && is_item_visible(resolved, &mns, &mname, ns)
                            {
                                node_ids.insert(format!("{mns}::{mname}"));
                                namespaces.insert(mns);
                            }
                        }
                        for m in &c.members {
                            match &m.kind {
                                CompMemberKind::Port(p) => {
                                    node_ids.insert(format!("{ns}::{}.{}", c.name, p.name));
                                }
                                CompMemberKind::Machine(mc) => {
                                    node_ids.insert(format!("{ns}::{}", mc.name));
                                }
                                CompMemberKind::Macro(_) => {}
                            }
                        }
                    }
                    TopEntryKind::Flow(f) => {
                        node_ids.insert(format!("{ns}::{}", f.name));
                        for st in collect_flow_steps(f) {
                            if let Some(callee) = resolved.resolve_port(ns, &st.tail.callee)
                                && is_visible_to(&callee.vis, &callee.ns, ns)
                            {
                                component_fqns.insert(format!("{}::{}", callee.ns, callee.comp));
                                node_ids.insert(format!(
                                    "{}::{}.{}",
                                    callee.ns, callee.comp, callee.name
                                ));
                                namespaces.insert(callee.ns.clone());
                            }
                        }
                    }
                    TopEntryKind::Invariant(i) => {
                        node_ids.insert(format!("{ns}::{}", i.name));
                    }
                    TopEntryKind::Lock(d)
                    | TopEntryKind::Obligation(d)
                    | TopEntryKind::Source(d) => {
                        node_ids.insert(format!("{ns}::{}", d.name));
                    }
                    TopEntryKind::Assumption(a) => {
                        node_ids.insert(format!("{ns}::{}", a.name));
                    }
                    TopEntryKind::Assumptions(list) => {
                        for a in list {
                            node_ids.insert(format!("{ns}::{}", a.name));
                        }
                    }
                    _ => {}
                }
            }
        }
        return Ok(ScopeFilter {
            active: true,
            viewer_ns: Some(ns.to_owned()),
            node_ids,
            component_fqns,
            datastore_fqns,
            namespaces,
            boundary_namespaces: BTreeSet::new(),
            boundary_only_nodes: BTreeSet::new(),
            scope_label: format!("namespace {ns}"),
        });
    }

    let sel = resolve_scoped_targets_from_expanded(
        raw_catalog,
        expanded,
        resolved,
        &req.targets,
        req.default_ns.as_deref(),
    )
    .map_err(|errs| {
        let first = errs.first();
        let code = first.map_or("E_UNKNOWN_ID", |e| e.code);
        let msg = first.map_or_else(|| "unknown render target".to_owned(), |e| e.message.clone());
        RenderError::new(code, msg)
    })?;

    let mut component_fqns = BTreeSet::new();
    let mut datastore_fqns = BTreeSet::new();
    let mut namespaces: BTreeSet<String> = sel.node_ns_map.values().cloned().collect();
    let mut boundary_namespaces = sel.boundary_namespaces;
    let mut boundary_only_nodes = sel.boundary_only_nodes;
    let mut non_boundary_ns: BTreeSet<String> = BTreeSet::new();
    let mut non_boundary_added: BTreeSet<String> = BTreeSet::new();
    let mut explicit_boundary_comps: BTreeSet<String> = BTreeSet::new();
    for (id, id_ns) in &sel.node_ns_map {
        if !boundary_namespaces.contains(id_ns) && !boundary_only_nodes.contains(id) {
            non_boundary_ns.insert(id_ns.clone());
            non_boundary_added.insert(id.clone());
        }
    }

    let viewer_ns = req.default_ns.as_deref();
    let eff_v = |from_ns: &str, from_fqn: &str, bns: &BTreeSet<String>, bn: &BTreeSet<String>| {
        if bns.contains(from_ns) || bn.contains(from_fqn) {
            Some(BOUNDARY_VIEWER_NS)
        } else {
            viewer_ns
        }
    };
    let item_ok = |dns: &str, dname: &str, v: Option<&str>, bns: &BTreeSet<String>| {
        let v_eff = if bns.contains(dns) {
            Some(BOUNDARY_VIEWER_NS)
        } else {
            v
        };
        v_eff.is_none_or(|vns| is_item_visible(resolved, dns, dname, vns))
    };

    for (ns, cf) in &expanded.catalog.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Datastore(d) => {
                    let dfqn = format!("{ns}::{}", d.name);
                    let v = eff_v(ns, &dfqn, &boundary_namespaces, &boundary_only_nodes);
                    if sel.node_ids.contains(&dfqn) && item_ok(ns, &d.name, v, &boundary_namespaces)
                    {
                        datastore_fqns.insert(dfqn.clone());
                        namespaces.insert(ns.clone());
                        if v != Some(BOUNDARY_VIEWER_NS) {
                            non_boundary_added.insert(dfqn);
                            non_boundary_ns.insert(ns.clone());
                        }
                    }
                }
                TopEntryKind::Component(c) => {
                    let cfqn = format!("{ns}::{}", c.name);
                    let direct_boundary = req.targets.iter().any(|t| {
                        t.strip_suffix("@boundary").is_some_and(|raw| {
                            raw == cfqn
                                || (req.default_ns.as_deref() == Some(ns.as_str()) && raw == c.name)
                        })
                    });
                    let direct_full = req.targets.iter().any(|t| {
                        !t.ends_with("@boundary")
                            && (t == &cfqn
                                || (req.default_ns.as_deref() == Some(ns.as_str()) && t == &c.name))
                    });
                    let direct = direct_boundary || direct_full;
                    let selected_members: Vec<String> = c
                        .members
                        .iter()
                        .filter_map(|m| match &m.kind {
                            CompMemberKind::Port(p) => {
                                let id = format!("{ns}::{}.{}", c.name, p.name);
                                sel.node_ids.contains(&id).then_some(id)
                            }
                            CompMemberKind::Machine(mc) => {
                                let id = format!("{ns}::{}", mc.name);
                                sel.node_ids.contains(&id).then_some(id)
                            }
                            CompMemberKind::Macro(_) => None,
                        })
                        .collect();
                    let owns_selected = !selected_members.is_empty();
                    if direct_boundary && !direct_full {
                        explicit_boundary_comps.insert(cfqn.clone());
                    }
                    if (direct_boundary && !direct_full)
                        || (owns_selected
                            && !direct_full
                            && selected_members
                                .iter()
                                .all(|id| boundary_only_nodes.contains(id)))
                    {
                        boundary_only_nodes.insert(cfqn.clone());
                    }
                    let v = eff_v(ns, &cfqn, &boundary_namespaces, &boundary_only_nodes);
                    if (direct || owns_selected) && item_ok(ns, &c.name, v, &boundary_namespaces) {
                        component_fqns.insert(cfqn.clone());
                        namespaces.insert(ns.clone());
                        if v != Some(BOUNDARY_VIEWER_NS) {
                            non_boundary_added.insert(cfqn.clone());
                            non_boundary_ns.insert(ns.clone());
                        }
                        for m in &c.members {
                            if let CompMemberKind::Port(p) = &m.kind {
                                let pfqn = format!("{ns}::{}.{}", c.name, p.name);
                                if sel.node_ids.contains(&pfqn) {
                                    let pv = eff_v(
                                        ns,
                                        &pfqn,
                                        &boundary_namespaces,
                                        &boundary_only_nodes,
                                    );
                                    for clause in &p.tail.clauses {
                                        if let PortClause::Atomic(AtomicSpec::DbTxn(ds)) = clause
                                            && let Some((dns, dname)) =
                                                resolved.resolve_item(ns, ds)
                                            && item_ok(&dns, &dname, pv, &boundary_namespaces)
                                        {
                                            let dfqn = format!("{dns}::{dname}");
                                            datastore_fqns.insert(dfqn.clone());
                                            namespaces.insert(dns);
                                            if pv == Some(BOUNDARY_VIEWER_NS) {
                                                boundary_only_nodes.insert(dfqn);
                                            } else {
                                                non_boundary_added.insert(dfqn);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                TopEntryKind::Schema(s) => {
                    let sfqn = format!("{ns}::{}", s.name);
                    let v = eff_v(ns, &sfqn, &boundary_namespaces, &boundary_only_nodes);
                    if sel.node_ids.contains(&sfqn)
                        && let Some(ds) = &s.datastore
                        && let Some((dns, dname)) = resolved.resolve_item(ns, ds)
                        && item_ok(&dns, &dname, v, &boundary_namespaces)
                    {
                        let dfqn = format!("{dns}::{dname}");
                        datastore_fqns.insert(dfqn.clone());
                        namespaces.insert(dns);
                        if v == Some(BOUNDARY_VIEWER_NS) {
                            boundary_only_nodes.insert(dfqn);
                        } else {
                            non_boundary_added.insert(dfqn);
                        }
                    }
                }
                TopEntryKind::Flow(f) => {
                    let ffqn = format!("{ns}::{}", f.name);
                    if sel.node_ids.contains(&ffqn) {
                        let v = eff_v(ns, &ffqn, &boundary_namespaces, &boundary_only_nodes);
                        let port_ok = |p: &crate::check::e0_resolve::PortSummary| {
                            let pv = if boundary_namespaces.contains(&p.ns) {
                                Some(BOUNDARY_VIEWER_NS)
                            } else {
                                v
                            };
                            pv.is_none_or(|vns| {
                                is_visible_to(&p.vis, &p.ns, vns)
                                    && is_item_visible(resolved, &p.ns, &p.comp, vns)
                            })
                        };
                        if let Some(ep) = resolved.resolve_port(ns, &f.target)
                            && port_ok(ep)
                        {
                            let cfqn = format!("{}::{}", ep.ns, ep.comp);
                            component_fqns.insert(cfqn.clone());
                            namespaces.insert(ep.ns.clone());
                            if v == Some(BOUNDARY_VIEWER_NS) {
                                boundary_only_nodes.insert(cfqn);
                            } else {
                                non_boundary_added.insert(cfqn);
                            }
                        }
                        for st in collect_flow_steps(f) {
                            if let Some(callee) = resolved.resolve_port(ns, &st.tail.callee)
                                && port_ok(callee)
                            {
                                let cfqn = format!("{}::{}", callee.ns, callee.comp);
                                component_fqns.insert(cfqn.clone());
                                namespaces.insert(callee.ns.clone());
                                if v == Some(BOUNDARY_VIEWER_NS) {
                                    boundary_only_nodes.insert(cfqn);
                                } else {
                                    non_boundary_added.insert(cfqn);
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    for id in &non_boundary_added {
        if !explicit_boundary_comps.contains(id) {
            boundary_only_nodes.remove(id);
        }
    }
    // Propagate component-level `@boundary` constraints to all member ports and machines of any
    // component remaining in `boundary_only_nodes` (including non-`pub` members omitted from the
    // boundary slice), so mixed full + `comp@boundary` in a shared namespace redacts them.
    let mut comp_member_boundaries = Vec::new();
    for (ns, cf) in &expanded.catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Component(c) = &entry.kind else {
                continue;
            };
            let comp_fqn = format!("{ns}::{}", c.name);
            if !boundary_only_nodes.contains(&comp_fqn) {
                continue;
            }
            if let Some(ports) = resolved.ports.get(ns).and_then(|cm| cm.get(&c.name)) {
                for p_name in ports.keys() {
                    let pfqn = format!("{ns}::{}.{p_name}", c.name);
                    if !non_boundary_added.contains(&pfqn) {
                        comp_member_boundaries.push(pfqn);
                    }
                }
            }
            if let Some(machs) = resolved.machines.get(ns) {
                for (m_name, (owner_comp, _)) in machs {
                    if owner_comp == &c.name {
                        let mfqn = format!("{ns}::{m_name}");
                        if !non_boundary_added.contains(&mfqn) {
                            comp_member_boundaries.push(mfqn);
                        }
                    }
                }
            }
        }
    }
    boundary_only_nodes.extend(comp_member_boundaries);
    if !boundary_namespaces.is_empty() || !boundary_only_nodes.is_empty() {
        for ns in expanded.catalog.files.keys() {
            if !non_boundary_ns.contains(ns) {
                boundary_namespaces.insert(ns.clone());
            }
        }
    }

    Ok(ScopeFilter {
        active: true,
        viewer_ns: req.default_ns.clone(),
        node_ids: sel.node_ids,
        component_fqns,
        datastore_fqns,
        namespaces,
        boundary_namespaces,
        boundary_only_nodes,
        scope_label: format!("targets: {}", req.targets.join(", ")),
    })
}

pub(super) fn is_item_visible(
    resolved: &ResolvedCatalog,
    def_ns: &str,
    def_name: &str,
    viewer_ns: &str,
) -> bool {
    resolved
        .item_visibility(def_ns, def_name)
        .is_some_and(|v| is_visible_to(v, def_ns, viewer_ns))
}

/// Checks whether a syntactic `path` resolved in `use_ns` is visible to `viewer_ns` and
/// satisfies any `@boundary` constraint on the target item or namespace.
pub(super) fn path_item_visible(
    resolved: &ResolvedCatalog,
    use_ns: &str,
    path: &crate::syntax::ast::Path,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
) -> bool {
    if viewer_ns.is_none() && !scope.has_boundary_constraints() {
        return true;
    }
    let Some((def_ns, def_name)) = resolved.resolve_item(use_ns, path) else {
        return viewer_ns.is_none_or(|vns| use_ns == vns);
    };
    let target_fqn = format!("{def_ns}::{def_name}");
    if let Some(vns) = viewer_ns
        && !is_item_visible(resolved, &def_ns, &def_name, vns)
    {
        return false;
    }
    if scope.is_boundary_constrained(&def_ns, Some(&target_fqn))
        && !is_item_visible(resolved, &def_ns, &def_name, BOUNDARY_VIEWER_NS)
    {
        return false;
    }
    true
}

/// Returns whether a catalog diagnostic belongs to the active render `scope`.
///
/// Checks flow-prefixed FQNs (`"<fqn>: ..."`), cycle chains (`" -> "`, including
/// `E_NAMESPACE_IMPORT_CYCLE`), file ownership under standalone `--ns`, exact AST span ownership
/// for flows/schemas, the first backticked subject token (stripping trailing `.field` chains and
/// preventing `Component` fallback), remaining AST span ownership, and strict viewer/boundary
/// fallback.
#[allow(clippy::too_many_lines)]
pub(super) fn diag_in_scope(
    rel_path: &str,
    diag: &Diagnostic,
    rel_to_ns: &BTreeMap<String, String>,
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    scope: &ScopeFilter,
) -> bool {
    if !scope.active {
        return true;
    }
    let viewer_ns = scope.viewer_ns.as_deref();
    let is_ns_scope = scope.scope_label.starts_with("namespace ");
    let fqn_ok = |fqn: &str| {
        let fqn_ns = fqn.rsplit_once("::").map_or("", |(n, _)| n);
        let eff_v = scope.effective_viewer_for(fqn_ns, Some(fqn));
        scope.includes_any(fqn)
            && eff_v.is_none_or(|vns| is_fqn_visible_to(resolved, fqn, Some(vns)))
    };

    // 1. Flow-prefixed diagnostics (`"App::Ns::flow: ..."`).
    if let Some((prefix, _)) = diag.message.split_once(": ") {
        let p = prefix.trim();
        if p.contains("::") && !p.contains(' ') {
            return fqn_ok(p);
        }
    }

    // 2. Cycle chains (`"...: A -> B -> A"`).
    if let Some((_, chain)) = diag.message.split_once(": ")
        && chain.contains(" -> ")
    {
        if diag.code == "E_NAMESPACE_IMPORT_CYCLE" {
            return if is_ns_scope {
                viewer_ns.is_some_and(|vns| chain.split(" -> ").any(|part| part.trim() == vns))
            } else {
                chain
                    .split(" -> ")
                    .any(|part| scope.includes_namespace(part.trim()))
            };
        }
        return chain.split(" -> ").any(|part| fqn_ok(part.trim()));
    }

    let file_ns = rel_to_ns.get(rel_path).map(String::as_str);

    // 3. Under standalone `--ns <vns>`, diagnostics emitted on `<vns>`'s own file are owned
    //    by `<vns>` (including `E_VISIBILITY_VIOLATION` / `E_PRIVATE_IN_PUBLIC_SIGNATURE`
    //    referencing inaccessible foreign symbols).
    if is_ns_scope && viewer_ns.is_some() && file_ns == viewer_ns {
        return true;
    }

    // 3.5. Exact AST span ownership for Flow & Schema declarations: prevents `E_NESTED_OPTION`
    //      on an unrelated schema or `step \`orders\`...` in a flow from leaking or colliding.
    if let Some(fns) = file_ns
        && let Some(owner) = resolve_diag_flow_or_schema_by_span(rel_path, diag.span, expanded, fns)
    {
        return fqn_ok(&owner);
    }

    // 3.75. `E2a` `on invoke` contract diagnostics list `<port_fqn>` first and the owning
    //       `<inv_fqn>` second (`on invoke contract ... for invariant \`<inv_fqn>\`...`).
    //       Attribute them to the owning invariant so private/out-of-scope invariants cannot leak
    //       through an in-scope port and in-scope invariants targeting `@boundary` ports keep
    //       their error/unknown verdicts.
    if diag.message.starts_with("on invoke contract ") {
        if let Some((_, after_inv)) = diag.message.split_once(" for invariant `")
            && let Some((inv_fqn, _)) = after_inv.split_once('`')
        {
            return fqn_ok(inv_fqn.trim());
        }
        if let Some(fns) = file_ns
            && let Some(owner) =
                resolve_diag_other_owner_by_span(rel_path, diag.span, expanded, fns)
        {
            return fqn_ok(&owner);
        }
    }

    // 4. First backticked token is the diagnostic's subject (`port \`...\``, `machine \`...\``, etc.).
    if let Some((_, after_open)) = diag.message.split_once('`')
        && let Some((first_tok_raw, _)) = after_open.split_once('`')
    {
        let first_tok = first_tok_raw.trim();
        if is_path_like_diag_subject(first_tok) {
            if let Some((ns_part, rest)) = first_tok.rsplit_once("::") {
                if let Some(matched) = match_diag_subject_in_ns(ns_part, rest, resolved, &fqn_ok) {
                    return matched;
                }
            } else if let Some(fns) = file_ns
                && let Some(matched) = match_diag_subject_in_ns(fns, first_tok, resolved, &fqn_ok)
            {
                return matched;
            }
        }
    }

    // 4.5. Remaining AST span ownership (datastores, invariants, components, etc.).
    if let Some(fns) = file_ns
        && let Some(owner) = resolve_diag_other_owner_by_span(rel_path, diag.span, expanded, fns)
    {
        return fqn_ok(&owner);
    }

    // 5. Unattributed file-level diagnostic fallback.
    let Some(ns) = file_ns else {
        return false;
    };
    if let Some(vns) = viewer_ns {
        return ns == vns;
    }
    if scope.boundary_namespaces.contains(ns) {
        return false;
    }
    scope.includes_namespace(ns)
}

/// Returns `true` when `diag` is a `Severity::Error` specifically attributable to flow `flow_fqn`.
pub(super) fn diag_targets_flow(
    rel_path: &str,
    diag: &Diagnostic,
    rel_to_ns: &BTreeMap<String, String>,
    expanded: &Catalog,
    flow_ns: &str,
    flow_name: &str,
    flow_fqn: &str,
) -> bool {
    if diag.severity != Severity::Error {
        return false;
    }
    if diag.message.starts_with(&format!("{flow_fqn}: ")) {
        return true;
    }
    let file_ns = rel_to_ns.get(rel_path).map(String::as_str);
    if file_ns == Some(flow_ns) {
        if let Some(owner) =
            resolve_diag_flow_or_schema_by_span(rel_path, diag.span, expanded, flow_ns)
        {
            return owner == flow_fqn;
        }
        if resolve_diag_other_owner_by_span(rel_path, diag.span, expanded, flow_ns).is_some() {
            return false;
        }
    }
    if let Some((_, after_open)) = diag.message.split_once('`')
        && let Some((tok_raw, _)) = after_open.split_once('`')
    {
        let tok = tok_raw.trim();
        if tok == flow_fqn
            || tok
                .strip_prefix(flow_fqn)
                .is_some_and(|r| r.starts_with('.'))
        {
            return true;
        }
        if file_ns == Some(flow_ns)
            && (tok == flow_name
                || tok
                    .strip_prefix(flow_name)
                    .is_some_and(|r| r.starts_with('.')))
        {
            return true;
        }
    }
    false
}

fn resolve_diag_flow_or_schema_by_span(
    rel_path: &str,
    span: Span,
    expanded: &Catalog,
    file_ns: &str,
) -> Option<String> {
    if span.start == 0 && span.end == 0 {
        return None;
    }
    let cf = expanded.files.get(file_ns)?;
    if cf.rel_path != rel_path {
        return None;
    }
    for entry in &cf.file.entries {
        if entry.span.end > entry.span.start
            && entry.span.start <= span.start
            && span.end <= entry.span.end
        {
            match &entry.kind {
                TopEntryKind::Flow(f) => return Some(format!("{file_ns}::{}", f.name)),
                TopEntryKind::Schema(s) => return Some(format!("{file_ns}::{}", s.name)),
                _ => return None,
            }
        }
    }
    None
}

fn resolve_diag_other_owner_by_span(
    rel_path: &str,
    span: Span,
    expanded: &Catalog,
    file_ns: &str,
) -> Option<String> {
    if span.start == 0 && span.end == 0 {
        return None;
    }
    let cf = expanded.files.get(file_ns)?;
    if cf.rel_path != rel_path {
        return None;
    }
    for entry in &cf.file.entries {
        if entry.span.end > entry.span.start
            && entry.span.start <= span.start
            && span.end <= entry.span.end
        {
            return match &entry.kind {
                TopEntryKind::Datastore(d) => Some(format!("{file_ns}::{}", d.name)),
                TopEntryKind::Invariant(i) => Some(format!("{file_ns}::{}", i.name)),
                TopEntryKind::Lock(d) | TopEntryKind::Obligation(d) | TopEntryKind::Source(d) => {
                    Some(format!("{file_ns}::{}", d.name))
                }
                TopEntryKind::Assumption(a) => Some(format!("{file_ns}::{}", a.name)),
                TopEntryKind::Type(t) => Some(format!("{file_ns}::{}", t.name)),
                TopEntryKind::SpecFn(f) => Some(format!("{file_ns}::{}", f.name)),
                TopEntryKind::Component(c) => Some(format!("{file_ns}::{}", c.name)),
                _ => None,
            };
        }
    }
    None
}

fn is_path_like_diag_subject(tok: &str) -> bool {
    !tok.is_empty()
        && tok
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.'))
}

fn match_diag_subject_in_ns(
    ns: &str,
    subject: &str,
    resolved: &ResolvedCatalog,
    fqn_ok: &impl Fn(&str) -> bool,
) -> Option<bool> {
    if let Some((parent, rest)) = subject.split_once('.') {
        let member = rest.split('.').next().unwrap_or(rest);
        // 1. Component port (`comp.port` or `comp.port.param`).
        if resolved
            .ports
            .get(ns)
            .and_then(|c| c.get(parent))
            .is_some_and(|p| p.contains_key(member))
        {
            return Some(fqn_ok(&format!("{ns}::{parent}.{member}")));
        }
        // 2. Machine owned by component (`comp.Machine` or `comp.Machine.counter`).
        if resolved
            .machines
            .get(ns)
            .and_then(|m| m.get(member))
            .is_some_and(|(owner_comp, _)| owner_comp == parent)
        {
            return Some(fqn_ok(&format!("{ns}::{member}")));
        }
        // 3. Column / step / member on a non-Component top-level item (`schema.col`, `flow.step`).
        let is_component = resolved
            .symbols
            .get(ns)
            .and_then(|t| t.get(parent))
            .is_some_and(|s| s.kind == SymbolKind::Component);
        if !is_component && resolved.item_visibility(ns, parent).is_some() {
            return Some(fqn_ok(&format!("{ns}::{subject}")) || fqn_ok(&format!("{ns}::{parent}")));
        }
        return None;
    }
    if resolved.item_visibility(ns, subject).is_some()
        || resolved
            .machines
            .get(ns)
            .is_some_and(|m| m.contains_key(subject))
    {
        return Some(fqn_ok(&format!("{ns}::{subject}")));
    }
    None
}

fn tc_visible_to(resolved: &ResolvedCatalog, port_fqn: &str, viewer_ns: &str) -> bool {
    let Some((ns, rest)) = port_fqn.rsplit_once("::") else {
        return true;
    };
    let Some((comp, port)) = rest.split_once('.') else {
        return true;
    };
    is_item_visible(resolved, ns, comp, viewer_ns)
        && resolved
            .ports
            .get(ns)
            .and_then(|c| c.get(comp))
            .and_then(|p| p.get(port))
            .is_some_and(|ps| is_visible_to(&ps.vis, ns, viewer_ns))
}

fn tc_machine_allowed_for<F>(
    resolved: &ResolvedCatalog,
    port_fqn: &str,
    machine_ref: &str,
    check: F,
) -> bool
where
    F: Fn(&str, &str, &crate::syntax::ast::Visibility, &str) -> bool,
{
    if let Some((pns, _)) = port_fqn.rsplit_once("::")
        && let Some((owner_comp, vis)) = resolved
            .machines
            .get(pns)
            .and_then(|ms| ms.get(machine_ref))
    {
        return check(pns, owner_comp, vis, &format!("{pns}::{machine_ref}"));
    }
    if machine_ref.contains("::") {
        let mut cur = machine_ref;
        while let Some((prefix, _)) = cur.rsplit_once("::") {
            let tail = &machine_ref[prefix.len() + 2..];
            if let Some((owner_comp, vis)) =
                resolved.machines.get(prefix).and_then(|ms| ms.get(tail))
            {
                return check(prefix, owner_comp, vis, machine_ref);
            }
            cur = prefix;
        }
    }
    for (mns, ms) in &resolved.machines {
        if let Some((owner_comp, vis)) = ms.get(machine_ref)
            && !check(mns, owner_comp, vis, &format!("{mns}::{machine_ref}"))
        {
            return false;
        }
    }
    true
}

/// Checks whether a `TrustedContract` entry `(port_fqn, machine_ref)` is visible under both
/// `flow_viewer` and any active `@boundary` constraints on the port, its component, the machine,
/// or the machine's owning component.
pub(super) fn tc_entry_allowed(
    resolved: &ResolvedCatalog,
    port_fqn: &str,
    machine_ref: &str,
    flow_viewer: Option<&str>,
    scope: &ScopeFilter,
) -> bool {
    if let Some(vns) = flow_viewer
        && !tc_visible_to(resolved, port_fqn, vns)
    {
        return false;
    }
    let port_ns = port_fqn.rsplit_once("::").map_or("", |(n, _)| n);
    let port_comp_fqn = port_fqn.split_once('.').map(|(c, _)| c);
    let port_boundary = scope.is_boundary_constrained(port_ns, Some(port_fqn))
        || port_comp_fqn.is_some_and(|c| scope.is_boundary_constrained(port_ns, Some(c)));
    if port_boundary && !tc_visible_to(resolved, port_fqn, BOUNDARY_VIEWER_NS) {
        return false;
    }
    if let Some(vns) = flow_viewer
        && !tc_machine_allowed_for(
            resolved,
            port_fqn,
            machine_ref,
            |mns, owner_comp, vis, _| {
                is_visible_to(vis, mns, vns) && is_item_visible(resolved, mns, owner_comp, vns)
            },
        )
    {
        return false;
    }
    if scope.has_boundary_constraints()
        && !tc_machine_allowed_for(
            resolved,
            port_fqn,
            machine_ref,
            |mns, owner_comp, vis, mfqn| {
                let comp_fqn = format!("{mns}::{owner_comp}");
                if scope.is_boundary_constrained(mns, Some(mfqn))
                    || scope.is_boundary_constrained(mns, Some(&comp_fqn))
                {
                    is_visible_to(vis, mns, BOUNDARY_VIEWER_NS)
                        && is_item_visible(resolved, mns, owner_comp, BOUNDARY_VIEWER_NS)
                } else {
                    true
                }
            },
        )
    {
        return false;
    }
    true
}
