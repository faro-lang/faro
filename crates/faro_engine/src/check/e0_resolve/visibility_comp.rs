//! Component, machine, and port body reference/visibility checks for `v0.2` `E0`.

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::{
    AttrItem, CompMemberKind, ComponentDecl, MachineDecl, MachineMember, MachineTail, OblMod,
    PortDecl, TransitionRhs, TransitionTrigger,
};

use crate::catalog::Catalog;
use crate::expand::patterns::{attr_val_as_field_path, attr_val_as_paths, find_named};

use super::visibility::{check_expr_visibility, check_per_attr};
use super::visibility_helpers::{
    check_path_kind_resolved, check_path_visible, format_field_path, is_visible,
};
use super::{PortAtomic, ResolvedCatalog, SymbolKind};

/// Validates `[deps]`, `[async_deps]`, member machines, and member ports of `comp`.
#[allow(clippy::too_many_arguments)]
pub fn check_component_visibility(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    comp: &ComponentDecl,
    bracket_attrs: &[AttrItem],
    diags: &mut Vec<(String, Diagnostic)>,
) {
    for attr_name in ["deps", "async_deps"] {
        if let Some(val) = find_named(bracket_attrs, attr_name) {
            for p in attr_val_as_paths(val) {
                check_path_visible(
                    resolved,
                    ns,
                    rel_path,
                    span,
                    &format!("component `{}` `{attr_name}`", comp.name),
                    &p,
                    diags,
                );
                check_path_kind_resolved(
                    resolved,
                    ns,
                    rel_path,
                    span,
                    &format!("component `{}` `{attr_name}`", comp.name),
                    &p,
                    SymbolKind::Component,
                    "component",
                    diags,
                );
            }
        }
    }

    for member in &comp.members {
        match &member.kind {
            CompMemberKind::Machine(mc) => {
                check_machine_visibility(
                    catalog,
                    resolved,
                    ns,
                    rel_path,
                    member.span,
                    Some(&comp.name),
                    mc,
                    &member.bracket_attrs,
                    diags,
                );
            }
            CompMemberKind::Port(port) => {
                check_port_references(resolved, ns, rel_path, &comp.name, port, member.span, diags);
            }
            CompMemberKind::Macro(_) => {}
        }
    }
}

/// Validates a top-level or component-owned state machine's `per:`, `stored_in:`, and transition triggers.
#[allow(clippy::too_many_arguments)]
pub fn check_machine_visibility(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    owner_comp: Option<&str>,
    mc: &MachineDecl,
    bracket_attrs: &[AttrItem],
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let label = owner_comp.map_or_else(
        || format!("machine `{}`", mc.name),
        |c| format!("machine `{c}.{}`", mc.name),
    );
    check_per_attr(
        catalog,
        resolved,
        ns,
        rel_path,
        span,
        &label,
        bracket_attrs,
        None,
        diags,
    );

    if let Some(stored_fp) = find_named(bracket_attrs, "stored_in").and_then(attr_val_as_field_path)
    {
        let ok = if stored_fp.fields.len() == 2 {
            let schema_fp = faro_syntax::syntax::ast::FieldPath {
                path: stored_fp.path.clone(),
                fields: vec![stored_fp.fields[0].clone()],
            };
            resolved.resolve_schema(ns, &schema_fp).is_some_and(|s| {
                is_visible(&s.effective_vis, &s.ns, ns)
                    && s.columns.contains_key(&stored_fp.fields[1])
            })
        } else {
            false
        };
        if !ok {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNRESOLVED_SYMBOL",
                    span,
                    format!(
                        "{label} `stored_in: {}` does not resolve to a visible `db.schema.col`",
                        format_field_path(&stored_fp)
                    ),
                ),
            ));
        }
    }

    if let MachineTail::Inline { members, .. } = &mc.tail {
        for mm in members {
            let MachineMember::Transition(tr) = mm else {
                continue;
            };
            match &tr.rhs {
                TransitionRhs::Normal { trigger, guard, .. } => {
                    if let TransitionTrigger::Port { port, .. } = trigger {
                        check_transition_port(
                            resolved, ns, rel_path, tr.span, &label, owner_comp, port, diags,
                        );
                    }
                    if let Some(g) = guard {
                        check_expr_visibility(resolved, ns, rel_path, tr.span, &label, g, diags);
                    }
                }
                TransitionRhs::Uncertain { port, .. } => {
                    check_transition_port(
                        resolved, ns, rel_path, tr.span, &label, owner_comp, port, diags,
                    );
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_transition_port(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    label: &str,
    owner_comp: Option<&str>,
    port_fp: &faro_syntax::syntax::ast::FieldPath,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    // Inside a component-owned machine, bare `port_name` refers to a sibling port of `owner_comp`.
    if sibling(port_fp)
        && let Some(comp) = owner_comp
    {
        let found = resolved
            .ports
            .get(ns)
            .and_then(|c| c.get(comp))
            .is_some_and(|p| p.contains_key(&port_fp.path.segments[0]));
        if !found {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNRESOLVED_SYMBOL",
                    span,
                    format!(
                        "{label} transition references unknown port `{comp}.{}`",
                        port_fp.path.segments[0]
                    ),
                ),
            ));
        }
        return;
    }
    if let Some(port) = resolved.resolve_port(ns, port_fp) {
        if !is_visible(&port.vis, &port.ns, ns) {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_VISIBILITY_VIOLATION",
                    span,
                    format!(
                        "{label} transition references inaccessible port `{}`",
                        format_field_path(port_fp)
                    ),
                ),
            ));
        }
    } else {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_UNRESOLVED_SYMBOL",
                span,
                format!(
                    "{label} transition references unresolved port `{}`",
                    format_field_path(port_fp)
                ),
            ),
        ));
    }
}

fn check_port_references(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    comp_name: &str,
    port: &PortDecl,
    span: Span,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let ctx = format!("port `{comp_name}.{}`", port.name);
    if let Some(summary) = resolved
        .ports
        .get(ns)
        .and_then(|c| c.get(comp_name))
        .and_then(|p| p.get(&port.name))
    {
        for lock_p in summary.acquires.iter().chain(summary.releases.iter()) {
            check_path_visible(resolved, ns, rel_path, span, &ctx, lock_p, diags);
            check_path_kind_resolved(
                resolved,
                ns,
                rel_path,
                span,
                &ctx,
                lock_p,
                SymbolKind::Lock,
                "lock",
                diags,
            );
        }
        match &summary.atomic {
            PortAtomic::DbTxn(ds_p) => {
                check_path_visible(resolved, ns, rel_path, span, &ctx, ds_p, diags);
                check_path_kind_resolved(
                    resolved,
                    ns,
                    rel_path,
                    span,
                    &ctx,
                    ds_p,
                    SymbolKind::Datastore,
                    "datastore",
                    diags,
                );
            }
            PortAtomic::Lock(lock_p) => {
                check_path_visible(resolved, ns, rel_path, span, &ctx, lock_p, diags);
                check_path_kind_resolved(
                    resolved,
                    ns,
                    rel_path,
                    span,
                    &ctx,
                    lock_p,
                    SymbolKind::Lock,
                    "lock",
                    diags,
                );
            }
            PortAtomic::None | PortAtomic::SingleWriter(_) => {}
        }
    }

    let Some(body) = &port.body else {
        return;
    };
    if let Some(req) = &body.requires {
        check_expr_visibility(resolved, ns, rel_path, span, &ctx, req, diags);
    }
    if let Some(ens) = &body.ensures {
        check_expr_visibility(resolved, ns, rel_path, span, &ctx, ens, diags);
    }
    if let Some(ret) = &body.returns {
        if let Some(ok) = &ret.ok {
            if let Some(g) = &ok.guard {
                check_expr_visibility(resolved, ns, rel_path, ok.span, &ctx, g, diags);
            }
            check_obl_mods(resolved, ns, rel_path, ok.span, &ctx, &ok.obl_mods, diags);
        }
        for list in [&ret.logic_err, &ret.env_err].into_iter().flatten() {
            for o in list {
                if let Some(g) = &o.guard {
                    check_expr_visibility(resolved, ns, rel_path, o.span, &ctx, g, diags);
                }
                check_obl_mods(resolved, ns, rel_path, o.span, &ctx, &o.obl_mods, diags);
            }
        }
    }
}

fn check_obl_mods(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    ctx: &str,
    mods: &[OblMod],
    diags: &mut Vec<(String, Diagnostic)>,
) {
    for m in mods {
        match m {
            OblMod::Creates(paths)
            | OblMod::Discharges(paths)
            | OblMod::DischargesIfActive(paths) => {
                for p in paths {
                    check_path_visible(resolved, ns, rel_path, span, ctx, p, diags);
                    check_path_kind_resolved(
                        resolved,
                        ns,
                        rel_path,
                        span,
                        ctx,
                        p,
                        SymbolKind::Obligation,
                        "obligation",
                        diags,
                    );
                }
            }
            OblMod::Transforms { from, to } => {
                for p in from.iter().chain(std::iter::once(to)) {
                    check_path_visible(resolved, ns, rel_path, span, ctx, p, diags);
                    check_path_kind_resolved(
                        resolved,
                        ns,
                        rel_path,
                        span,
                        ctx,
                        p,
                        SymbolKind::Obligation,
                        "obligation",
                        diags,
                    );
                }
            }
        }
    }
}

/// A transition may refer to a sibling port by one local identifier.
pub(crate) const fn sibling(path: &faro_syntax::syntax::ast::FieldPath) -> bool {
    path.fields.is_empty() && path.path.segments.len() == 1
}
