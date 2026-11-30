//! Component member, port, and state-machine cross-namespace visibility checks for `E0`.

use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{
    AssumesSpec, AtomicSpec, AttrItem, AttrKey, CompMemberKind, ComponentDecl, Effect, MachineKind,
    MachineMember, PortBodyItem, PortClause, TransitionKind,
};

use super::assumptions::check_assumes_attr_val;
use super::ports::collect_type_paths;
use super::visibility_helpers::{
    check_expr_visible, check_path_kind_resolved, check_path_visible, check_port_ref_visible,
    check_transition_via_resolved, collect_attr_val_paths, collect_declared_machine_states,
};
use super::{ItemLookup, ResolvedCatalog, SymbolKind};

#[allow(clippy::too_many_lines)]
pub(super) fn check_component_visibility(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    comp: &ComponentDecl,
    new_diags: &mut Vec<(String, Diagnostic)>,
) {
    let comp_ctx = format!("component `{}`", comp.name);
    for p in comp
        .deps
        .iter()
        .chain(comp.async_deps.iter())
        .chain(comp.modifies.iter())
    {
        check_path_visible(resolved, ns, rel_path, span, &comp_ctx, p, new_diags);
    }
    for member in &comp.members {
        if let CompMemberKind::Port(port) = &member.kind {
            let port_ctx = format!("port `{}.{}`", comp.name, port.name);
            for clause in &port.tail.clauses {
                match clause {
                    PortClause::Effects(effs) => {
                        for e in effs {
                            match e {
                                Effect::Reads(p) | Effect::External(p) => {
                                    check_path_visible(
                                        resolved, ns, rel_path, span, &port_ctx, p, new_diags,
                                    );
                                }
                                Effect::Writes(p) => {
                                    check_path_visible(
                                        resolved, ns, rel_path, span, &port_ctx, p, new_diags,
                                    );
                                    match resolved.lookup_item(ns, p) {
                                        ItemLookup::Found(tns, tname) => {
                                            let kind_ok = resolved
                                                .symbols
                                                .get(&tns)
                                                .and_then(|t| t.get(&tname))
                                                .is_some_and(|s| {
                                                    matches!(
                                                        s.kind,
                                                        SymbolKind::Schema | SymbolKind::Datastore
                                                    )
                                                });
                                            if !kind_ok {
                                                new_diags.push((
                                                                    rel_path.to_owned(),
                                                                    Diagnostic::error(
                                                                        "E_UNRESOLVED_SYMBOL",
                                                                        span,
                                                                        format!(
                                                                            "{port_ctx} writes `{}` which is not a schema or datastore",
                                                                            p.segments.join("::")
                                                                        ),
                                                                    ),
                                                                ));
                                            }
                                        }
                                        ItemLookup::NotFound => {
                                            new_diags.push((
                                                                rel_path.to_owned(),
                                                                Diagnostic::error(
                                                                    "E_UNRESOLVED_SYMBOL",
                                                                    span,
                                                                    format!(
                                                                        "{port_ctx} references unknown schema or datastore `{}`",
                                                                        p.segments.join("::")
                                                                    ),
                                                                ),
                                                            ));
                                        }
                                        ItemLookup::InaccessibleReexport => {}
                                    }
                                }
                                Effect::Acquires(p) | Effect::Releases(p) => {
                                    check_path_visible(
                                        resolved, ns, rel_path, span, &port_ctx, p, new_diags,
                                    );
                                    check_path_kind_resolved(
                                        resolved,
                                        ns,
                                        rel_path,
                                        span,
                                        &port_ctx,
                                        p,
                                        SymbolKind::Lock,
                                        "lock",
                                        new_diags,
                                    );
                                }
                                Effect::Pure | Effect::Nondet => {}
                            }
                        }
                    }
                    PortClause::Atomic(AtomicSpec::DbTxn(p)) => {
                        check_path_visible(resolved, ns, rel_path, span, &port_ctx, p, new_diags);
                        check_path_kind_resolved(
                            resolved,
                            ns,
                            rel_path,
                            span,
                            &port_ctx,
                            p,
                            SymbolKind::Datastore,
                            "datastore",
                            new_diags,
                        );
                    }
                    PortClause::Atomic(AtomicSpec::SingleWriter(p)) => {
                        check_path_visible(resolved, ns, rel_path, span, &port_ctx, p, new_diags);
                        check_path_kind_resolved(
                            resolved,
                            ns,
                            rel_path,
                            span,
                            &port_ctx,
                            p,
                            SymbolKind::Schema,
                            "schema",
                            new_diags,
                        );
                    }
                    PortClause::Atomic(AtomicSpec::Lock(p)) => {
                        check_path_visible(resolved, ns, rel_path, span, &port_ctx, p, new_diags);
                        check_path_kind_resolved(
                            resolved,
                            ns,
                            rel_path,
                            span,
                            &port_ctx,
                            p,
                            SymbolKind::Lock,
                            "lock",
                            new_diags,
                        );
                    }
                    PortClause::Idempotent(attrs) => {
                        for a in attrs {
                            if let AttrItem::Named {
                                key: AttrKey::Word(k),
                                value,
                            } = a
                                && k == "assumes"
                            {
                                check_assumes_attr_val(
                                    resolved, ns, rel_path, span, &port_ctx, value, new_diags,
                                );
                            }
                        }
                    }
                    PortClause::Fails(specs) => {
                        for spec in specs {
                            if let Some(g) = &spec.guard {
                                check_expr_visible(
                                    resolved, ns, rel_path, span, &port_ctx, g, new_diags,
                                );
                            }
                        }
                    }
                    PortClause::Atomic(AtomicSpec::None) | PortClause::Env(_) => {}
                }
            }
            if let Some(body) = &port.tail.body {
                for item in body {
                    match item {
                        PortBodyItem::CreatesOnOk(ps)
                        | PortBodyItem::DischargesOnOk(ps)
                        | PortBodyItem::DischargesIfActiveOnOk(ps) => {
                            for p in ps {
                                check_path_visible(
                                    resolved, ns, rel_path, span, &port_ctx, p, new_diags,
                                );
                                check_path_kind_resolved(
                                    resolved,
                                    ns,
                                    rel_path,
                                    span,
                                    &port_ctx,
                                    p,
                                    SymbolKind::Obligation,
                                    "obligation",
                                    new_diags,
                                );
                            }
                        }
                        PortBodyItem::Assumes(AssumesSpec::List(ps)) => {
                            for p in ps {
                                check_path_visible(
                                    resolved, ns, rel_path, span, &port_ctx, p, new_diags,
                                );
                                check_path_kind_resolved(
                                    resolved,
                                    ns,
                                    rel_path,
                                    span,
                                    &port_ctx,
                                    p,
                                    SymbolKind::Assumption,
                                    "assumption",
                                    new_diags,
                                );
                            }
                        }
                        PortBodyItem::CreatesOnFail(arms)
                        | PortBodyItem::CreatesOnEnv(arms)
                        | PortBodyItem::DischargesOnFail(arms) => {
                            for arm in arms {
                                for p in &arm.obligations {
                                    check_path_visible(
                                        resolved, ns, rel_path, span, &port_ctx, p, new_diags,
                                    );
                                    check_path_kind_resolved(
                                        resolved,
                                        ns,
                                        rel_path,
                                        span,
                                        &port_ctx,
                                        p,
                                        SymbolKind::Obligation,
                                        "obligation",
                                        new_diags,
                                    );
                                }
                            }
                        }
                        PortBodyItem::Assumes(AssumesSpec::Wildcard(ws)) => {
                            for (_, ps) in &ws.ops {
                                for p in ps {
                                    check_path_visible(
                                        resolved, ns, rel_path, span, &port_ctx, p, new_diags,
                                    );
                                    check_path_kind_resolved(
                                        resolved,
                                        ns,
                                        rel_path,
                                        span,
                                        &port_ctx,
                                        p,
                                        SymbolKind::Assumption,
                                        "assumption",
                                        new_diags,
                                    );
                                }
                            }
                        }
                        PortBodyItem::TransformsOnOk { from, to } => {
                            for p in from.iter().chain(std::iter::once(to)) {
                                check_path_visible(
                                    resolved, ns, rel_path, span, &port_ctx, p, new_diags,
                                );
                                check_path_kind_resolved(
                                    resolved,
                                    ns,
                                    rel_path,
                                    span,
                                    &port_ctx,
                                    p,
                                    SymbolKind::Obligation,
                                    "obligation",
                                    new_diags,
                                );
                            }
                        }
                        PortBodyItem::Requires(e)
                        | PortBodyItem::OkWhen(e)
                        | PortBodyItem::EnsuresOk(e) => {
                            check_expr_visible(
                                resolved, ns, rel_path, span, &port_ctx, e, new_diags,
                            );
                        }
                        PortBodyItem::Description(_) => {}
                    }
                }
            }
        } else if let CompMemberKind::Machine(mc) = &member.kind {
            let mc_ctx = format!("machine `{}.{}`", comp.name, mc.name);
            if let MachineKind::Inline { attrs, members } = &mc.kind {
                for a in attrs {
                    if let AttrItem::Named {
                        key: AttrKey::Word(k),
                        value,
                    } = a
                        && k == "stored_in"
                    {
                        let mut paths = Vec::new();
                        collect_attr_val_paths(value, &mut paths);
                        for p in &paths {
                            check_path_visible(resolved, ns, rel_path, span, &mc_ctx, p, new_diags);
                            check_path_kind_resolved(
                                resolved,
                                ns,
                                rel_path,
                                span,
                                &mc_ctx,
                                p,
                                SymbolKind::Schema,
                                "schema",
                                new_diags,
                            );
                        }
                    }
                }
                let declared_states = collect_declared_machine_states(attrs);
                for mm in members {
                    match mm {
                        MachineMember::GhostCounter { ty, .. } => {
                            let mut paths = Vec::new();
                            collect_type_paths(ty, &mut paths);
                            for p in &paths {
                                check_path_visible(
                                    resolved, ns, rel_path, span, &mc_ctx, p, new_diags,
                                );
                            }
                        }
                        MachineMember::Transition(tr) => {
                            if let Some(allowed) = &declared_states {
                                for tag in &tr.from {
                                    if !allowed.contains(tag) {
                                        new_diags.push((
                                                            rel_path.to_owned(),
                                                            Diagnostic::error(
                                                                "E_UNRESOLVED_SYMBOL",
                                                                span,
                                                                format!(
                                                                    "{mc_ctx} transition references undeclared state {tag}"
                                                                ),
                                                            ),
                                                        ));
                                    }
                                }
                                if let TransitionKind::Normal {
                                    to: crate::syntax::ast::TransitionTarget::Tag(t),
                                    ..
                                } = &tr.kind
                                    && !allowed.contains(t)
                                {
                                    new_diags.push((
                                        rel_path.to_owned(),
                                        Diagnostic::error(
                                            "E_UNRESOLVED_SYMBOL",
                                            span,
                                            format!(
                                                "{mc_ctx} transition targets undeclared state {t}"
                                            ),
                                        ),
                                    ));
                                }
                            }
                            match &tr.kind {
                                TransitionKind::Normal {
                                    via_kind,
                                    via,
                                    guard,
                                    inhibited_under,
                                    ..
                                } => {
                                    if via.field_path.fields.is_empty() {
                                        check_path_visible(
                                            resolved,
                                            ns,
                                            rel_path,
                                            span,
                                            &mc_ctx,
                                            &via.field_path.path,
                                            new_diags,
                                        );
                                    } else {
                                        check_port_ref_visible(
                                            resolved, ns, rel_path, span, &mc_ctx, via, new_diags,
                                        );
                                    }
                                    if !matches!(via_kind, crate::syntax::ast::ViaKind::AutoEnv) {
                                        check_transition_via_resolved(
                                            resolved, ns, rel_path, span, &mc_ctx, &comp.name, via,
                                            new_diags,
                                        );
                                    }
                                    if let Some(g) = guard {
                                        check_expr_visible(
                                            resolved, ns, rel_path, span, &mc_ctx, g, new_diags,
                                        );
                                    }
                                    for p in inhibited_under {
                                        check_path_visible(
                                            resolved, ns, rel_path, span, &mc_ctx, p, new_diags,
                                        );
                                    }
                                }
                                TransitionKind::Env { via, .. } => {
                                    if via.field_path.fields.is_empty() {
                                        check_path_visible(
                                            resolved,
                                            ns,
                                            rel_path,
                                            span,
                                            &mc_ctx,
                                            &via.field_path.path,
                                            new_diags,
                                        );
                                    } else {
                                        check_port_ref_visible(
                                            resolved, ns, rel_path, span, &mc_ctx, via, new_diags,
                                        );
                                    }
                                    check_transition_via_resolved(
                                        resolved, ns, rel_path, span, &mc_ctx, &comp.name, via,
                                        new_diags,
                                    );
                                }
                            }
                        }
                        MachineMember::Description(_) | MachineMember::Attr(_) => {}
                    }
                }
            }
        }
    }
}
