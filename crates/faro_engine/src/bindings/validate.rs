//! Catalog FQN validation and flow-enforced invariant coverage computation for `.faro/bindings/*.yaml`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::TopEntryKind;

use crate::catalog::Catalog;
use crate::check::e0_resolve::{ResolvedCatalog, SymbolKind};
use crate::expand::patterns::{attr_val_as_paths, find_named};

use super::{BindingCoverage, BindingSet, BindingTargetKind};

/// Builds a canonical map of every bindable catalog FQN to its [`BindingTargetKind`], plus
/// the set of flow-enforced invariant FQNs and total declared invariants.
pub(crate) fn catalog_bindable_targets(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
) -> (
    BTreeMap<String, BindingTargetKind>,
    BTreeSet<String>,
    BTreeSet<String>,
    BTreeSet<String>,
) {
    let mut targets: BTreeMap<String, BindingTargetKind> = BTreeMap::new();
    let mut all_ports: BTreeSet<String> = BTreeSet::new();
    let mut all_invariants: BTreeSet<String> = BTreeSet::new();
    let mut enforced_invariants: BTreeSet<String> = BTreeSet::new();

    for (ns, sym_map) in &resolved.symbols {
        for (name, entry) in sym_map {
            let fqn = format!("{ns}::{name}");
            match entry.kind {
                SymbolKind::Component => {
                    targets.insert(fqn, BindingTargetKind::Component);
                }
                SymbolKind::Flow => {
                    targets.insert(fqn, BindingTargetKind::Flow);
                }
                SymbolKind::Invariant => {
                    targets.insert(fqn.clone(), BindingTargetKind::Invariant);
                    all_invariants.insert(fqn);
                }
                _ => {}
            }
        }
    }

    for (ns, schema_map) in &resolved.schemas {
        for db_schema in schema_map.keys() {
            targets.insert(format!("{ns}::{db_schema}"), BindingTargetKind::Schema);
        }
    }

    for (ns, comp_map) in &resolved.ports {
        for (comp, port_map) in comp_map {
            for port in port_map.keys() {
                let fqn = format!("{ns}::{comp}.{port}");
                targets.insert(fqn.clone(), BindingTargetKind::Port);
                all_ports.insert(fqn);
            }
        }
    }

    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            if matches!(entry.kind, TopEntryKind::Flow(_))
                && let Some(enf_val) = find_named(&entry.bracket_attrs, "enforces")
            {
                for path in attr_val_as_paths(enf_val) {
                    if let Some((ins, iname)) = resolved.resolve_item(ns, &path) {
                        enforced_invariants.insert(format!("{ins}::{iname}"));
                    }
                }
            }
        }
    }

    (targets, all_ports, all_invariants, enforced_invariants)
}

/// Validates every [`super::BindingEntry`] in `bindings` against `expanded` and `resolved`,
/// inferring omitted `kind` fields and returning deterministic [`BindingCoverage`].
///
/// Validation errors (`E_BINDING_UNKNOWN_TARGET`, `E_BINDING_KIND_MISMATCH`) are appended
/// to `bindings.diagnostics`.
pub fn validate_bindings(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    bindings: &mut BindingSet,
) -> BindingCoverage {
    let (targets, all_ports, all_invariants, enforced_invariants) =
        catalog_bindable_targets(expanded, resolved);

    let mut bound_ports: BTreeSet<String> = BTreeSet::new();
    let mut bound_enforced_invariants: BTreeSet<String> = BTreeSet::new();
    let mut bound_tests = 0usize;

    for (ir, entry) in &mut bindings.entries {
        let Some(&actual_kind) = targets.get(ir) else {
            bindings.diagnostics.push((
                entry.source_file.clone(),
                Diagnostic::error(
                    "E_BINDING_UNKNOWN_TARGET",
                    Span::new(0, 0),
                    format!("binding target `{ir}` does not exist in catalog"),
                ),
            ));
            continue;
        };

        if let Some(declared) = entry.kind {
            if declared != actual_kind {
                bindings.diagnostics.push((
                    entry.source_file.clone(),
                    Diagnostic::error(
                        "E_BINDING_KIND_MISMATCH",
                        Span::new(0, 0),
                        format!(
                            "binding `{ir}` declared `kind: {}` but catalog declares `{}`",
                            declared.as_str(),
                            actual_kind.as_str()
                        ),
                    ),
                ));
                continue;
            }
        } else {
            entry.kind = Some(actual_kind);
        }

        bound_tests += entry.tests.len();
        if actual_kind == BindingTargetKind::Port && !entry.impls.is_empty() {
            bound_ports.insert(ir.clone());
        }
        if actual_kind == BindingTargetKind::Invariant
            && !entry.tests.is_empty()
            && enforced_invariants.contains(ir)
        {
            bound_enforced_invariants.insert(ir.clone());
        }
    }

    let design_only_invariants = all_invariants
        .iter()
        .filter(|fqn| !enforced_invariants.contains(*fqn))
        .count();

    BindingCoverage {
        bound_ports: bound_ports.len(),
        total_ports: all_ports.len(),
        bound_invariants: bound_enforced_invariants.len(),
        total_invariants: enforced_invariants.len(),
        design_only_invariants,
        bound_tests,
    }
}
