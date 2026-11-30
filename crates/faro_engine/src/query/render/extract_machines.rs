//! L3 State Machine extractor with ghost `-Removed` machines for proposal diffs.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::fmt::{render_path, render_ref, render_type_expr};
use crate::query::{is_visible_to, narrower_vis};
use crate::syntax::ast::{
    BaseType, CompMemberKind, MachineDecl, MachineKind, MachineMember, SchemaMember, TopEntryKind,
    TransitionKind, TransitionTarget, ViaKind, Visibility,
};

use super::extract::{ScopeFilter, path_item_visible, sanitize_code_expr_for_viewer};
use super::extract_topology::{find_attr_ref_fqn, find_attr_ref_raw, find_attr_text};
use super::model::{DiffStatus, MachineTransitionView, MachineView};

pub(super) fn extract_machines(
    expanded: &Catalog,
    before_expanded: Option<&Catalog>,
    resolved: &ResolvedCatalog,
    before_resolved: Option<&ResolvedCatalog>,
    scope: &ScopeFilter,
    diff_map: &BTreeMap<String, DiffStatus>,
) -> Vec<MachineView> {
    let viewer_ns = scope.viewer_ns.as_deref();
    let enum_cols = collect_enum_cols(expanded);
    let mut machines = Vec::new();
    let mut seen_fqns = BTreeSet::new();

    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            let entry_vis = entry.vis.as_ref().unwrap_or(&Visibility::Internal);
            let TopEntryKind::Component(c) = &entry.kind else {
                continue;
            };
            for mem in &c.members {
                let CompMemberKind::Machine(mc) = &mem.kind else {
                    continue;
                };
                let fqn = format!("{ns}::{}", mc.name);
                if !scope.includes_node(&fqn) {
                    continue;
                }
                let eff_viewer = scope.effective_viewer_for(ns, Some(&fqn));
                let raw_vis = mem.vis.as_ref().unwrap_or(&Visibility::Internal);
                let eff_vis = narrower_vis(entry_vis, raw_vis, ns);
                if eff_viewer.is_some_and(|vns| !is_visible_to(&eff_vis, ns, vns)) {
                    continue;
                }
                let diff = diff_map.get(&fqn).copied().unwrap_or(DiffStatus::Unchanged);
                seen_fqns.insert(fqn.clone());
                machines.push(build_machine_view(
                    ns, &c.name, mc, &enum_cols, resolved, eff_viewer, scope, diff,
                ));
            }
        }
    }

    // Add ghost `-Removed` machines from `before_expanded`.
    if let Some(before_cat) = before_expanded {
        let b_res = before_resolved.unwrap_or(resolved);
        let before_enums = collect_enum_cols(before_cat);
        for (ns, cf) in &before_cat.files {
            for entry in &cf.file.entries {
                let TopEntryKind::Component(c) = &entry.kind else {
                    continue;
                };
                for mem in &c.members {
                    let CompMemberKind::Machine(mc) = &mem.kind else {
                        continue;
                    };
                    let fqn = format!("{ns}::{}", mc.name);
                    if !seen_fqns.contains(&fqn) && diff_map.get(&fqn) == Some(&DiffStatus::Removed)
                    {
                        machines.push(build_machine_view(
                            ns,
                            &c.name,
                            mc,
                            &before_enums,
                            b_res,
                            viewer_ns,
                            scope,
                            DiffStatus::Removed,
                        ));
                    }
                }
            }
        }
    }

    machines.sort_by(|a, b| a.fqn.cmp(&b.fqn));
    machines
}

fn collect_enum_cols(catalog: &Catalog) -> BTreeMap<(String, String), Vec<String>> {
    let mut enum_cols: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Schema(s) = &entry.kind {
                for m in &s.members {
                    if let SchemaMember::Column(col) = m
                        && let BaseType::Enum(vals) = &col.ty.base
                    {
                        enum_cols.insert(
                            (format!("{ns}::{}", s.name), col.name.clone()),
                            vals.clone(),
                        );
                    }
                }
            }
        }
    }
    enum_cols
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
fn build_machine_view(
    ns: &str,
    comp_name: &str,
    mc: &MachineDecl,
    enum_cols: &BTreeMap<(String, String), Vec<String>>,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
    diff: DiffStatus,
) -> MachineView {
    let fqn = format!("{ns}::{}", mc.name);
    let MachineKind::Inline { attrs, members } = &mc.kind else {
        return MachineView {
            fqn,
            component: comp_name.to_owned(),
            stored_in: None,
            initial: None,
            counters: Vec::new(),
            states: Vec::new(),
            transitions: Vec::new(),
            diff,
        };
    };

    let raw_stored_in = find_attr_text(attrs, "stored_in");
    let stored_in = raw_stored_in.as_ref().and_then(|s| {
        let visible = find_attr_ref_raw(attrs, "stored_in").map_or_else(
            || viewer_ns.is_none_or(|vns| vns == ns),
            |r| path_item_visible(resolved, ns, &r.field_path.path, viewer_ns, scope),
        );
        visible.then(|| s.clone())
    });
    let initial = find_attr_text(attrs, "initial").map(|s| trim_single_quotes(&s));
    let absent = find_attr_text(attrs, "absent").map(|s| trim_single_quotes(&s));

    let mut states: BTreeSet<String> = BTreeSet::new();
    if let Some(ref init) = initial {
        states.insert(init.clone());
    }
    if let Some(ref abs) = absent {
        states.insert(abs.clone());
    }
    if let Some(ref st_in) = stored_in
        && let Some((tbl_raw, col_name)) = st_in.rsplit_once('.')
    {
        let tbl_fqn = find_attr_ref_fqn(attrs, "stored_in", ns, resolved)
            .unwrap_or_else(|| format!("{ns}::{tbl_raw}"));
        if let Some(vals) = enum_cols.get(&(tbl_fqn, col_name.to_owned())) {
            for v in vals {
                states.insert(v.clone());
            }
        }
    }

    let render_via = |via: &crate::syntax::ast::Ref| -> String {
        if viewer_ns.is_some_and(|vns| vns != ns) || scope.has_boundary_constraints() {
            let port_vis = resolved
                .resolve_port(ns, via)
                .map(|p| {
                    (
                        &p.vis,
                        p.ns.as_str(),
                        format!("{}::{}.{}", p.ns, p.comp, p.name),
                    )
                })
                .or_else(|| {
                    if via.field_path.fields.is_empty() && via.field_path.path.segments.len() == 1 {
                        let pname = &via.field_path.path.segments[0];
                        resolved
                            .ports
                            .get(ns)
                            .and_then(|cs| cs.get(comp_name))
                            .and_then(|ps| ps.get(pname))
                            .map(|p| (&p.vis, ns, format!("{ns}::{comp_name}.{pname}")))
                    } else {
                        None
                    }
                });
            if let Some((vis, pns, pfqn)) = port_vis
                && !scope.is_vis_allowed_for(vis, pns, Some(&pfqn), viewer_ns)
            {
                return "<internal>".to_owned();
            }
        }
        render_ref(via)
    };

    let mut counters = Vec::new();
    let mut transitions = Vec::new();
    for m in members {
        match m {
            MachineMember::GhostCounter { name, ty, init } => {
                let raw_ty = render_type_expr(ty);
                let ty_txt = sanitize_code_expr_for_viewer(&raw_ty, resolved, ns, viewer_ns, scope);
                counters.push(format!("{name}: {ty_txt} = {init}"));
            }
            MachineMember::Transition(tr) => {
                for from in &tr.from {
                    states.insert(from.clone());
                    match &tr.kind {
                        TransitionKind::Normal {
                            to,
                            via_kind,
                            via,
                            deltas,
                            inhibited_under,
                            ..
                        } => {
                            let to_state = match to {
                                TransitionTarget::Tag(s) => {
                                    states.insert(s.clone());
                                    s.clone()
                                }
                                TransitionTarget::SelfState => from.clone(),
                            };
                            let prefix = match via_kind {
                                ViaKind::Normal => "",
                                ViaKind::Err => "err:",
                                ViaKind::AutoEnv => "auto_env:",
                            };
                            let mut lbl = format!("{prefix}{}", render_via(via));
                            if !deltas.is_empty() {
                                let ds: Vec<String> = deltas
                                    .iter()
                                    .map(|d| format!("Δ{}{}{}", d.counter, d.sign, d.amount))
                                    .collect();
                                lbl.push(' ');
                                lbl.push_str(&ds.join(" "));
                            }
                            let inh: Vec<String> = inhibited_under
                                .iter()
                                .filter(|p| path_item_visible(resolved, ns, p, viewer_ns, scope))
                                .map(render_path)
                                .collect();
                            transitions.push(MachineTransitionView {
                                from: from.clone(),
                                to: to_state,
                                label: lbl,
                                is_env: *via_kind == ViaKind::AutoEnv,
                                is_err: *via_kind == ViaKind::Err,
                                inhibited_under: inh,
                            });
                        }
                        TransitionKind::Env { branches, via } => {
                            let rendered_via = render_via(via);
                            let label = if rendered_via == "<internal>" {
                                "env:<internal>".to_owned()
                            } else {
                                let b_names: Vec<&str> =
                                    branches.iter().map(|b| b.name.as_str()).collect();
                                format!("env:{rendered_via} [{}]", b_names.join("|"))
                            };
                            transitions.push(MachineTransitionView {
                                from: from.clone(),
                                to: from.clone(),
                                label,
                                is_env: true,
                                is_err: false,
                                inhibited_under: Vec::new(),
                            });
                        }
                    }
                }
            }
            MachineMember::Description(_) | MachineMember::Attr(_) => {}
        }
    }

    MachineView {
        fqn,
        component: comp_name.to_owned(),
        stored_in,
        initial,
        counters,
        states: states.into_iter().collect(),
        transitions,
        diff,
    }
}

fn trim_single_quotes(s: &str) -> String {
    s.trim_matches('\'').to_owned()
}
