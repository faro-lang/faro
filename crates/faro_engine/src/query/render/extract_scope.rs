//! Target/namespace scoping and visibility resolution for `v0.2` `faro_render`
//! (pre-split with `extract_scope_diag.rs` to stay `<= 800` LOC).

use std::collections::BTreeSet;

use crate::catalog::Catalog;
use crate::check::CheckReport;
use crate::check::e0_resolve::{PortSummary, ResolvedCatalog};
use crate::query::scoped::is_visible_to;
use crate::query::slice::{ScopedSliceSelection, resolve_scoped_targets};

use super::{RenderError, RenderRequest};

pub(super) const BOUNDARY_VIEWER: &str = "<boundary>";

pub(super) struct RenderScope {
    pub scope_label: String,
    pub viewer_ns: Option<String>,
    pub namespaces: BTreeSet<String>,
    pub selection: Option<ScopedSliceSelection>,
}

pub(super) fn resolve_render_scope(
    raw_catalog: &Catalog,
    check: &CheckReport,
    req: &RenderRequest,
) -> Result<RenderScope, RenderError> {
    if !req.targets.is_empty() {
        let sel =
            resolve_scoped_targets(raw_catalog, check, &req.targets, req.default_ns.as_deref())
                .map_err(|errs| {
                    let first = errs.first();
                    let code = first.map_or("E_UNKNOWN_ID", |e| e.code);
                    let msg = first
                        .map_or_else(|| "unknown render target".to_owned(), |e| e.message.clone());
                    RenderError::new(code, msg)
                })?;
        let namespaces: BTreeSet<String> = sel.node_ns_map.values().cloned().collect();
        return Ok(RenderScope {
            scope_label: req.targets.join(", "),
            viewer_ns: req.default_ns.clone(),
            namespaces,
            selection: Some(sel),
        });
    }

    if let Some(ns) = &req.default_ns {
        if !raw_catalog.files.contains_key(ns) {
            return Err(RenderError::new(
                "E_UNKNOWN_ID",
                format!("unknown namespace `{ns}`"),
            ));
        }
        let mut namespaces = BTreeSet::new();
        namespaces.insert(ns.clone());
        return Ok(RenderScope {
            scope_label: format!("ns:{ns}"),
            viewer_ns: Some(ns.clone()),
            namespaces,
            selection: None,
        });
    }

    let namespaces: BTreeSet<String> = raw_catalog.files.keys().cloned().collect();
    Ok(RenderScope {
        scope_label: "catalog".to_owned(),
        viewer_ns: None,
        namespaces,
        selection: None,
    })
}

impl RenderScope {
    pub(super) fn includes_ns(&self, ns: &str) -> bool {
        self.namespaces.contains(ns)
    }

    pub(super) fn includes_node(&self, fqn: &str, ns: &str) -> bool {
        self.selection.as_ref().map_or_else(
            || self.namespaces.contains(ns),
            |sel| sel.node_ids.contains(fqn),
        )
    }

    pub(super) fn includes_component(&self, comp_fqn: &str, ns: &str) -> bool {
        self.selection.as_ref().map_or_else(
            || self.namespaces.contains(ns),
            |sel| {
                if sel.node_ids.contains(comp_fqn) {
                    return true;
                }
                let prefix = format!("{comp_fqn}.");
                sel.node_ids.iter().any(|id| id.starts_with(&prefix))
            },
        )
    }

    pub(super) fn includes_datastore(&self, ds_fqn: &str, ns: &str) -> bool {
        self.selection.as_ref().map_or_else(
            || self.namespaces.contains(ns),
            |sel| {
                if sel.node_ids.contains(ds_fqn) {
                    return true;
                }
                let prefix = format!("{ds_fqn}.");
                sel.node_ids.iter().any(|id| id.starts_with(&prefix))
            },
        )
    }

    /// Returns the effective viewer namespace for an item in `ns` (enforcing `"<boundary>"`
    /// whenever `@boundary` scoping applies to `ns` or `fqn`).
    pub(super) fn effective_viewer_for(&self, ns: &str, fqn: Option<&str>) -> Option<&str> {
        if let Some(sel) = &self.selection
            && (sel.boundary_namespaces.contains(ns)
                || fqn.is_some_and(|id| sel.boundary_only_nodes.contains(id)))
        {
            return Some(BOUNDARY_VIEWER);
        }
        self.viewer_ns.as_deref()
    }

    pub(super) const fn is_scoped(&self) -> bool {
        self.selection.is_some() || self.viewer_ns.is_some()
    }

    #[allow(clippy::unused_self)]
    pub(super) fn is_item_visible_to(
        &self,
        resolved: &ResolvedCatalog,
        target_ns: &str,
        target_name: &str,
        viewer: Option<&str>,
    ) -> bool {
        let Some(v) = viewer else {
            return true;
        };
        resolved
            .item_visibility(target_ns, target_name)
            .is_none_or(|vis| is_visible_to(vis, target_ns, v))
    }

    pub(super) fn is_port_visible_to(
        &self,
        resolved: &ResolvedCatalog,
        port: &PortSummary,
        viewer: Option<&str>,
    ) -> bool {
        let Some(v) = viewer else {
            return true;
        };
        let comp_ok = self.is_item_visible_to(resolved, &port.ns, &port.comp, Some(v));
        comp_ok && is_visible_to(&port.vis, &port.ns, v)
    }

    pub(super) fn is_schema_visible_to(
        &self,
        resolved: &ResolvedCatalog,
        target_ns: &str,
        datastore: &str,
        schema: &str,
        viewer: Option<&str>,
    ) -> bool {
        let Some(v) = viewer else {
            return true;
        };
        if !self.is_item_visible_to(resolved, target_ns, datastore, Some(v)) {
            return false;
        }
        if let Some(ss) = resolved
            .schemas
            .get(target_ns)
            .and_then(|m| m.get(&format!("{datastore}.{schema}")))
        {
            return is_visible_to(&ss.effective_vis, target_ns, v);
        }
        true
    }
}
