//! Target/namespace scoping and visibility resolution for `v0.2` `faro_render`
//! (pre-split with `extract_scope_diag.rs` to stay `<= 800` LOC).

use std::collections::BTreeSet;

use crate::v02::catalog::Catalog;
use crate::v02::check::CheckReport;
use crate::v02::query::slice::{ScopedSliceSelection, resolve_scoped_targets};

use super::{RenderError, RenderRequest};

pub(super) struct RenderScope {
    pub scope_label: String,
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
            namespaces,
            selection: None,
        });
    }

    let namespaces: BTreeSet<String> = raw_catalog.files.keys().cloned().collect();
    Ok(RenderScope {
        scope_label: "catalog".to_owned(),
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
}
