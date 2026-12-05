//! L3 State machine extractor for `.faro` v0.2 `faro_render`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::v02::ast::{
    AttrItem, CompMemberKind, ErrChannel, MachineDecl, MachineMember, MachineTail, TopEntryKind,
    TransitionRhs, TransitionTarget, TransitionTrigger,
};
use faro_syntax::v02::fmt::{render_attr_val, render_expr, render_field_path, render_type_expr};

use crate::v02::catalog::Catalog;
use crate::v02::check::e0_resolve::ResolvedCatalog;
use crate::v02::check::e0_resolve::relaxations::resolve_effective_relaxations;
use crate::v02::expand::patterns::find_named;

use super::extract_scope::RenderScope;
use super::model::{DiffStatus, MachineTransitionView, MachineView};

pub(super) fn extract_machines(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    scope: &RenderScope,
    diff_map: &BTreeMap<String, DiffStatus>,
) -> Vec<MachineView> {
    let mut out = Vec::new();
    for (ns, cf) in &expanded.files {
        if !scope.includes_ns(ns) {
            continue;
        }
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Machine(mc) => {
                    let fqn = format!("{ns}::{}", mc.name);
                    if scope.includes_node(&fqn, ns) {
                        out.push(build_machine_view(
                            expanded,
                            resolved,
                            ns,
                            &fqn,
                            "shared",
                            &entry.bracket_attrs,
                            mc,
                            diff_map,
                        ));
                    }
                }
                TopEntryKind::Component(comp) => {
                    let comp_fqn = format!("{ns}::{}", comp.name);
                    for member in &comp.members {
                        if let CompMemberKind::Machine(mc) = &member.kind {
                            let fqn = format!("{ns}::{}.{}", comp.name, mc.name);
                            if scope.includes_node(&fqn, ns) {
                                out.push(build_machine_view(
                                    expanded,
                                    resolved,
                                    ns,
                                    &fqn,
                                    &comp_fqn,
                                    &member.bracket_attrs,
                                    mc,
                                    diff_map,
                                ));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn build_machine_view(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    fqn: &str,
    component: &str,
    attrs: &[AttrItem],
    mc: &MachineDecl,
    diff_map: &BTreeMap<String, DiffStatus>,
) -> MachineView {
    let stored_in = find_named(attrs, "stored_in").map(render_attr_val);
    let initial = find_named(attrs, "initial").map(render_attr_val);
    let mut states_set: BTreeSet<String> = BTreeSet::new();
    let mut counters = Vec::new();
    let mut transitions = Vec::new();

    if let Some(init) = &initial {
        states_set.insert(init.clone());
    }

    if let MachineTail::Inline { members, .. } = &mc.tail {
        for mm in members {
            match mm {
                MachineMember::Counter(c) => {
                    counters.push(format!("{}: {}", c.name, render_type_expr(&c.ty)));
                }
                MachineMember::Transition(tr) => {
                    let inhibited_under: Vec<String> = find_named(
                        &tr.bracket_attrs,
                        "unless_relaxed_by",
                    )
                    .map_or_else(Vec::new, |val| {
                        let synthetic = [AttrItem::Named {
                            key: faro_syntax::v02::ast::AttrKey::Word("relaxed_by".to_owned()),
                            value: val.clone(),
                        }];
                        resolve_effective_relaxations(expanded, resolved, ns, &synthetic, None)
                            .into_iter()
                            .map(|(rns, rn)| format!("{rns}::{rn}"))
                            .collect()
                    });

                    match &tr.rhs {
                        TransitionRhs::Normal {
                            to, trigger, guard, ..
                        } => {
                            let (to_s, is_self) = match to {
                                TransitionTarget::Tag(t) => (t.clone(), false),
                                TransitionTarget::SelfState => ("self".to_owned(), true),
                            };
                            let (trig_lbl, is_env, is_err) = match trigger {
                                TransitionTrigger::Timer(ev) => {
                                    (format!("timer({ev})"), true, false)
                                }
                                TransitionTrigger::Port { port, err } => {
                                    let p = render_field_path(port);
                                    match err {
                                        None => (p, false, false),
                                        Some((ErrChannel::LogicErr, tag)) => {
                                            (format!("{p}.logic_err({tag})"), false, true)
                                        }
                                        Some((ErrChannel::EnvErr, tag)) => {
                                            (format!("{p}.env_err({tag})"), true, false)
                                        }
                                    }
                                }
                            };
                            let label = guard.as_ref().map_or_else(
                                || trig_lbl.clone(),
                                |g| format!("{trig_lbl} when {}", render_expr(g)),
                            );
                            for from in &tr.from {
                                states_set.insert(from.clone());
                                let dst = if is_self { from.clone() } else { to_s.clone() };
                                states_set.insert(dst.clone());
                                transitions.push(MachineTransitionView {
                                    from: from.clone(),
                                    to: dst,
                                    label: label.clone(),
                                    is_env,
                                    is_err,
                                    inhibited_under: inhibited_under.clone(),
                                });
                            }
                        }
                        TransitionRhs::Uncertain {
                            outcomes,
                            port,
                            env_tag,
                        } => {
                            let lbl = format!(
                                "{}.env_err({env_tag}) [uncertain]",
                                render_field_path(port)
                            );
                            for from in &tr.from {
                                states_set.insert(from.clone());
                                for dst in outcomes {
                                    states_set.insert(dst.clone());
                                    transitions.push(MachineTransitionView {
                                        from: from.clone(),
                                        to: dst.clone(),
                                        label: lbl.clone(),
                                        is_env: true,
                                        is_err: false,
                                        inhibited_under: inhibited_under.clone(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    MachineView {
        fqn: fqn.to_owned(),
        component: component.to_owned(),
        stored_in,
        initial,
        counters,
        states: states_set.into_iter().collect(),
        transitions,
        diff: diff_map.get(fqn).copied().unwrap_or_default(),
    }
}
