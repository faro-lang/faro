//! Sidecar binding projection (`bind > 0` counts & `@boundary`-safe anchor lookup) for `faro_packet`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::bindings::{load_bindings_from_dir, validate_bindings};
use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::query::slice::ScopedSliceSelection;

/// Deterministic in-scope binding summary for `faro_packet` renderers.
#[derive(Debug, Default)]
pub(super) struct PacketBindingView {
    /// Count of distinct in-scope catalog ports with >= 1 bound implementation.
    pub bound_ports: usize,
    /// Map from visible catalog FQN to sorted comma-joined `"<lang>:<symbol>"` anchor strings.
    anchors: BTreeMap<String, String>,
    /// Optional honesty unknown message emitted when `.faro/bindings/*.yaml` failed validation.
    pub invalid_unknown: Option<String>,
}

impl PacketBindingView {
    /// Builds a [`PacketBindingView`] from `workspace_dir/.faro/bindings/` validated against the
    /// active packet subject (`expanded` + `resolved`), redacting internal anchors across `@boundary`.
    #[must_use]
    pub fn build(
        workspace_dir: Option<&Path>,
        expanded: &Catalog,
        resolved: &ResolvedCatalog,
        selection: &ScopedSliceSelection,
        unrestricted_scope: bool,
    ) -> Self {
        let Some(ws_dir) = workspace_dir else {
            return Self::default();
        };
        if !ws_dir.join(".faro").join("bindings").exists() {
            return Self::default();
        }
        let mut bset = load_bindings_from_dir(ws_dir);
        let _coverage = validate_bindings(expanded, resolved, &mut bset);

        let invalid_unknown = bset.diagnostics.first().map(|(file, diag)| {
            if unrestricted_scope {
                format!(
                    "UNKNOWN(invalid_bindings): {file} [{}] {}",
                    diag.code, diag.message
                )
            } else {
                format!(
                    "UNKNOWN(invalid_bindings): {file} [{}] sidecar binding validation failed",
                    diag.code
                )
            }
        });

        let mut canonical_ports: BTreeSet<String> = BTreeSet::new();
        for (ns, comps) in &resolved.ports {
            for (comp, ports) in comps {
                for port in ports.keys() {
                    canonical_ports.insert(format!("{ns}::{comp}.{port}"));
                }
            }
        }

        let mut bound_port_set: BTreeSet<String> = BTreeSet::new();
        let mut anchors: BTreeMap<String, String> = BTreeMap::new();

        for (ir, entry) in &bset.entries {
            if entry.impls.is_empty() {
                continue;
            }
            if canonical_ports.contains(ir) && selection.node_ids.contains(ir) {
                bound_port_set.insert(ir.clone());
            }

            let is_boundary_redacted = !unrestricted_scope
                && (selection.boundary_only_nodes.contains(ir)
                    || !selection.visible_ids.contains(ir)
                    || selection.node_ns_map.get(ir).is_some_and(|ns| {
                        selection.boundary_namespaces.contains(ns)
                            && !selection.public_ids.contains(ir)
                    }));
            if is_boundary_redacted {
                continue;
            }

            let mut syms: BTreeSet<String> = BTreeSet::new();
            for imp in &entry.impls {
                syms.insert(format!("{}:{}", imp.lang, imp.symbol));
            }
            if !syms.is_empty() {
                let joined = syms.into_iter().collect::<Vec<_>>().join(",");
                anchors.insert(ir.clone(), joined);
            }
        }

        Self {
            bound_ports: bound_port_set.len().min(selection.total_ports),
            anchors,
            invalid_unknown,
        }
    }

    /// Resolves a deterministic anchor string for a checklist item's `src` FQNs (`"unbound"` if none).
    #[must_use]
    pub fn anchor_for_src(&self, src: &[String]) -> String {
        if src.is_empty() {
            return "unbound".to_owned();
        }
        let mut syms: BTreeSet<&str> = BTreeSet::new();
        for fqn in src {
            if let Some(a) = self.anchors.get(fqn) {
                for part in a.split(',') {
                    if !part.is_empty() {
                        syms.insert(part);
                    }
                }
            }
        }
        if syms.is_empty() {
            "unbound".to_owned()
        } else {
            syms.into_iter().collect::<Vec<_>>().join(",")
        }
    }
}
