//! L3 State machine extractor for `.faro` v0.2 `faro_render`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::fmt::{render_attr_val, render_expr, render_field_path, render_type_expr};
use faro_syntax::syntax::ast::{
    AttrItem, CompMemberKind, ErrChannel, MachineDecl, MachineMember, MachineTail, TopEntryKind,
    TransitionRhs, TransitionTarget, TransitionTrigger,
};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e0_resolve::relaxations::resolve_effective_relaxations;
use crate::expand::patterns::find_named;
use crate::query::scoped::{is_visible_to, narrower_vis};

use super::extract_sanitize::sanitize_text;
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
            let entry_vis = entry
                .vis
                .clone()
                .unwrap_or(faro_syntax::syntax::ast::Visibility::Internal);
            match &entry.kind {
                TopEntryKind::Machine(mc) => {
                    let fqn = format!("{ns}::{}", mc.name);
                    let m_viewer = scope.effective_viewer_for(ns, Some(&fqn));
                    if scope.includes_node(&fqn, ns)
                        && scope.is_item_visible_to(resolved, ns, &mc.name, m_viewer)
                    {
                        out.push(build_machine_view(
                            expanded,
                            resolved,
                            scope,
                            m_viewer,
                            ns,
                            None,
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
                            if !scope.includes_node(&fqn, ns) {
                                continue;
                            }
                            let m_vis = member
                                .vis
                                .clone()
                                .unwrap_or(faro_syntax::syntax::ast::Visibility::Internal);
                            let eff_vis = narrower_vis(&entry_vis, &m_vis, ns);
                            let m_viewer = scope.effective_viewer_for(ns, Some(&fqn));
                            if m_viewer.is_some_and(|v| !is_visible_to(&eff_vis, ns, v)) {
                                continue;
                            }
                            out.push(build_machine_view(
                                expanded,
                                resolved,
                                scope,
                                m_viewer,
                                ns,
                                Some(comp.name.as_str()),
                                &fqn,
                                &comp_fqn,
                                &member.bracket_attrs,
                                mc,
                                diff_map,
                            ));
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
    scope: &RenderScope,
    viewer: Option<&str>,
    ns: &str,
    owner_comp: Option<&str>,
    fqn: &str,
    component: &str,
    attrs: &[AttrItem],
    mc: &MachineDecl,
    diff_map: &BTreeMap<String, DiffStatus>,
) -> MachineView {
    let stored_in = find_named(attrs, "stored_in")
        .map(|v| sanitize_text(&render_attr_val(v), resolved, Some(ns), viewer));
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
                            key: faro_syntax::syntax::ast::AttrKey::Word("relaxed_by".to_owned()),
                            value: val.clone(),
                        }];
                        resolve_effective_relaxations(expanded, resolved, ns, &synthetic, None)
                            .into_iter()
                            .filter(|(rns, rn)| scope.is_item_visible_to(resolved, rns, rn, viewer))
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
                                    let p_redacted =
                                        resolve_trigger_port(resolved, ns, owner_comp, port)
                                            .is_some_and(|ps| {
                                                !scope.is_port_visible_to(resolved, ps, viewer)
                                            });
                                    let p = if p_redacted {
                                        "<internal>".to_owned()
                                    } else {
                                        render_field_path(port)
                                    };
                                    match err {
                                        None => (p, false, false),
                                        Some((ErrChannel::LogicErr, tag)) => {
                                            if p_redacted {
                                                (
                                                    format!("{p}.logic_err(<internal_err>)"),
                                                    false,
                                                    true,
                                                )
                                            } else {
                                                (format!("{p}.logic_err({tag})"), false, true)
                                            }
                                        }
                                        Some((ErrChannel::EnvErr, tag)) => {
                                            if p_redacted {
                                                (
                                                    format!("{p}.env_err(<internal_err>)"),
                                                    true,
                                                    false,
                                                )
                                            } else {
                                                (format!("{p}.env_err({tag})"), true, false)
                                            }
                                        }
                                    }
                                }
                            };
                            let label = guard.as_ref().map_or_else(
                                || trig_lbl.clone(),
                                |g| {
                                    format!(
                                        "{trig_lbl} when {}",
                                        sanitize_text(&render_expr(g), resolved, Some(ns), viewer)
                                    )
                                },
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
                            let p_redacted = resolve_trigger_port(resolved, ns, owner_comp, port)
                                .is_some_and(|ps| !scope.is_port_visible_to(resolved, ps, viewer));
                            let lbl = if p_redacted {
                                "<internal>.env_err(<internal_err>) [uncertain]".to_owned()
                            } else {
                                format!(
                                    "{}.env_err({env_tag}) [uncertain]",
                                    render_field_path(port)
                                )
                            };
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

fn resolve_trigger_port<'a>(
    resolved: &'a ResolvedCatalog,
    ns: &str,
    owner_comp: Option<&str>,
    fp: &faro_syntax::syntax::ast::FieldPath,
) -> Option<&'a crate::check::e0_resolve::PortSummary> {
    if let Some(ps) = resolved.resolve_port(ns, fp) {
        return Some(ps);
    }
    if let Some(comp) = owner_comp
        && fp.fields.is_empty()
        && fp.path.segments.len() == 1
    {
        return resolved
            .ports
            .get(ns)
            .and_then(|c| c.get(comp))
            .and_then(|p| p.get(&fp.path.segments[0]));
    }
    None
}
