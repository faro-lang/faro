//! Origin-deduplicated wired-relaxation site indexer for `.faro` v0.2.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, CompMemberKind, Expr, MachineMember, MachineTail, TopEntryKind,
    TransitionRhs, TransitionTrigger, Visibility,
};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e0_resolve::relaxations::resolve_effective_relaxations;
use crate::expand::ExpandedCatalog;
use crate::expand::patterns::find_named;
use crate::query::scoped::{is_visible_to, narrower_vis};
use crate::query::slice::render::flow_steps;
use crate::query::what_if::assumptions::collect_all_assumptions;

use super::WiredAssumptionSite;

/// Collects all wired relaxation sites across `raw_catalog` and `expanded`, filtering reported
/// relaxations and sites to those visible from `viewer_ns` (or returning all when `None`).
#[must_use]
pub fn collect_wired_assumption_sites(
    raw_catalog: &Catalog,
    expanded: &ExpandedCatalog,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
) -> BTreeMap<String, Vec<WiredAssumptionSite>> {
    collect_sites_internal(raw_catalog, expanded, resolved, viewer_ns, true)
}

pub(super) fn eval_attr_val_relaxations(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
) -> Vec<String> {
    let synthetic = [AttrItem::Named {
        key: AttrKey::Word("relaxed_by".to_owned()),
        value: val.clone(),
    }];
    resolve_effective_relaxations(catalog, resolved, ns, &synthetic, None)
        .into_iter()
        .map(|(dns, dname)| format!("{dns}::{dname}"))
        .collect()
}

pub(super) fn eval_call_relaxations(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
) -> Vec<String> {
    let AttrVal::Expr(Expr::Call { args, .. }) = val else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for arg in args {
        match arg {
            AttrItem::Named {
                key: AttrKey::Word(k),
                value,
            } if k == "relaxed_by" => {
                out.extend(eval_attr_val_relaxations(catalog, resolved, ns, value));
            }
            AttrItem::Positional(value) => {
                out.extend(eval_attr_val_relaxations(catalog, resolved, ns, value));
            }
            AttrItem::Named { .. } => {}
        }
    }
    out
}

fn is_e3_opt_out_call(val: &AttrVal, expected_fn: &str) -> bool {
    matches!(
        val,
        AttrVal::Expr(Expr::Call { callee, .. })
            if callee.fields.is_empty()
                && callee.path.segments.len() == 1
                && callee.path.segments[0] == expected_fn
    )
}

#[allow(clippy::too_many_lines)]
pub(super) fn collect_sites_internal(
    raw_catalog: &Catalog,
    expanded: &ExpandedCatalog,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
    enforce_site_visibility: bool,
) -> BTreeMap<String, Vec<WiredAssumptionSite>> {
    let all_asms = collect_all_assumptions(raw_catalog);
    let mut flow_entry_ports: BTreeSet<String> = BTreeSet::new();
    let mut called_callee_ports: BTreeSet<String> = BTreeSet::new();
    for (ns, cf) in &expanded.catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Flow(fl) = &entry.kind {
                if let Some(ps) = resolved.resolve_port(ns, &fl.target) {
                    flow_entry_ports.insert(format!("{}::{}.{}", ps.ns, ps.comp, ps.name));
                }
                for step in flow_steps(fl) {
                    if let Some(ps) = resolved.resolve_port(ns, &step.callee) {
                        called_callee_ports.insert(format!("{}::{}.{}", ps.ns, ps.comp, ps.name));
                    }
                }
            }
        }
    }

    let mut map: BTreeMap<String, BTreeSet<WiredAssumptionSite>> = BTreeMap::new();
    let mut record =
        |asm_fqn: String, site_ns: &str, site_vis: &Visibility, site: WiredAssumptionSite| {
            let Some((def_ns, _, def_vis)) = all_asms.get(&asm_fqn) else {
                return;
            };
            if let Some(v_ns) = viewer_ns {
                if !is_visible_to(def_vis, def_ns, v_ns) {
                    return;
                }
                if enforce_site_visibility && !is_visible_to(site_vis, site_ns, v_ns) {
                    return;
                }
            }
            map.entry(asm_fqn).or_default().insert(site);
        };

    // 1. Raw top-level generator macros (`@webhook`, `@message`).
    for (ns, cf) in &raw_catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Macro(mac) = &entry.kind else {
                continue;
            };
            let site_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            if let Some(val) = find_named(&mac.args, "relaxed_by") {
                for asm_fqn in eval_attr_val_relaxations(raw_catalog, resolved, ns, val) {
                    record(
                        asm_fqn,
                        ns,
                        &site_vis,
                        WiredAssumptionSite {
                            site_id: format!("macro:{ns}::{}", mac.name),
                            hook_kind: "macro_assumes",
                            lift_checkable: true,
                            runtime_e3_opt_out: false,
                            single_lift_effective: false,
                        },
                    );
                }
            }
        }
    }

    // 2. Expanded catalog constructs.
    for (ns, cf) in &expanded.catalog.files {
        for entry in &cf.file.entries {
            let entry_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            match &entry.kind {
                TopEntryKind::Datastore(ds) => {
                    for attr in &entry.bracket_attrs {
                        let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value,
                        } = attr
                        else {
                            continue;
                        };
                        let (hook_kind, lift_checkable, runtime_e3) = match k.as_str() {
                            "commit_outcome" => {
                                if is_e3_opt_out_call(value, "known_rollback") {
                                    ("commit_outcome", true, true)
                                } else {
                                    ("commit_outcome_unmodeled", false, false)
                                }
                            }
                            "isolation" => {
                                if is_e3_opt_out_call(value, "repeatable_read")
                                    || is_e3_opt_out_call(value, "snapshot")
                                    || is_e3_opt_out_call(value, "serializable")
                                {
                                    ("isolation", true, true)
                                } else {
                                    ("isolation", false, false)
                                }
                            }
                            "consistency" => ("consistency", false, false),
                            _ => continue,
                        };
                        for asm_fqn in eval_call_relaxations(&expanded.catalog, resolved, ns, value)
                        {
                            record(
                                asm_fqn,
                                ns,
                                &entry_vis,
                                WiredAssumptionSite {
                                    site_id: format!("datastore:{ns}::{}.{k}", ds.name),
                                    hook_kind,
                                    lift_checkable,
                                    runtime_e3_opt_out: runtime_e3,
                                    single_lift_effective: runtime_e3,
                                },
                            );
                        }
                    }
                }
                TopEntryKind::Source(src) => {
                    let src_fqn = format!("{ns}::{}", src.name);
                    if expanded.origins.get(&src_fqn).is_some_and(|o| {
                        matches!(
                            o.library_rule.as_str(),
                            "std::bus::message" | "std::http::webhook"
                        )
                    }) {
                        continue;
                    }
                    for attr in &entry.bracket_attrs {
                        let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value,
                        } = attr
                        else {
                            continue;
                        };
                        match k.as_str() {
                            "ordering" => {
                                for asm_fqn in
                                    eval_call_relaxations(&expanded.catalog, resolved, ns, value)
                                {
                                    record(
                                        asm_fqn,
                                        ns,
                                        &entry_vis,
                                        WiredAssumptionSite {
                                            site_id: format!("source:{src_fqn}.ordering"),
                                            hook_kind: "ordering",
                                            lift_checkable: false,
                                            runtime_e3_opt_out: false,
                                            single_lift_effective: false,
                                        },
                                    );
                                }
                            }
                            "relaxed_by" => {
                                for asm_fqn in eval_attr_val_relaxations(
                                    &expanded.catalog,
                                    resolved,
                                    ns,
                                    value,
                                ) {
                                    record(
                                        asm_fqn,
                                        ns,
                                        &entry_vis,
                                        WiredAssumptionSite {
                                            site_id: format!("source:{src_fqn}"),
                                            hook_kind: "source_assumes",
                                            lift_checkable: false,
                                            runtime_e3_opt_out: false,
                                            single_lift_effective: false,
                                        },
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                }
                TopEntryKind::Machine(mc) => {
                    record_machine_sites(
                        &expanded.catalog,
                        resolved,
                        ns,
                        None,
                        &entry_vis,
                        mc,
                        &mut record,
                    );
                }
                TopEntryKind::Component(comp) => {
                    let comp_fqn = format!("{ns}::{}", comp.name);
                    let is_macro_comp = expanded.origins.get(&comp_fqn).is_some_and(|o| {
                        matches!(
                            o.library_rule.as_str(),
                            "std::bus::message" | "std::http::webhook"
                        )
                    });
                    for member in &comp.members {
                        let m_vis = member.vis.clone().unwrap_or(Visibility::Internal);
                        let eff_vis = narrower_vis(&entry_vis, &m_vis, ns);
                        match &member.kind {
                            CompMemberKind::Machine(mc) => {
                                record_machine_sites(
                                    &expanded.catalog,
                                    resolved,
                                    ns,
                                    Some(&comp.name),
                                    &eff_vis,
                                    mc,
                                    &mut record,
                                );
                            }
                            CompMemberKind::Port(port) => {
                                if is_macro_comp {
                                    continue;
                                }
                                let p_fqn = format!("{ns}::{}.{}", comp.name, port.name);
                                let rels = resolve_effective_relaxations(
                                    &expanded.catalog,
                                    resolved,
                                    ns,
                                    &member.bracket_attrs,
                                    None,
                                );
                                let is_entry_only = flow_entry_ports.contains(&p_fqn)
                                    && !called_callee_ports.contains(&p_fqn);
                                let hook_kind = if is_entry_only {
                                    "flow_entry_assumes"
                                } else {
                                    "port_assumes"
                                };
                                for (dns, dname) in rels {
                                    record(
                                        format!("{dns}::{dname}"),
                                        ns,
                                        &eff_vis,
                                        WiredAssumptionSite {
                                            site_id: format!("port:{p_fqn}"),
                                            hook_kind,
                                            lift_checkable: false,
                                            runtime_e3_opt_out: false,
                                            single_lift_effective: false,
                                        },
                                    );
                                }
                            }
                            CompMemberKind::Macro(_) => {}
                        }
                    }
                }
                TopEntryKind::Flow(flow) => {
                    let f_fqn = format!("{ns}::{}", flow.name);
                    let conc_attrs = flow
                        .concurrency
                        .as_ref()
                        .map_or(&[][..], |c| c.attrs.as_slice());
                    if let Some(val) = find_named(conc_attrs, "crash_model") {
                        let is_none = is_e3_opt_out_call(val, "none");
                        for asm_fqn in eval_call_relaxations(&expanded.catalog, resolved, ns, val) {
                            record(
                                asm_fqn,
                                ns,
                                &entry_vis,
                                WiredAssumptionSite {
                                    site_id: format!("flow:{f_fqn}.crash_model"),
                                    hook_kind: if is_none {
                                        "crash_model"
                                    } else {
                                        "crash_model_unmodeled"
                                    },
                                    lift_checkable: is_none,
                                    runtime_e3_opt_out: is_none,
                                    single_lift_effective: is_none,
                                },
                            );
                        }
                    }
                    if let Some(val) = find_named(conc_attrs, "liveness") {
                        for asm_fqn in eval_call_relaxations(&expanded.catalog, resolved, ns, val) {
                            record(
                                asm_fqn,
                                ns,
                                &entry_vis,
                                WiredAssumptionSite {
                                    site_id: format!("flow:{f_fqn}.liveness"),
                                    hook_kind: "liveness",
                                    lift_checkable: false,
                                    runtime_e3_opt_out: false,
                                    single_lift_effective: false,
                                },
                            );
                        }
                    }
                    let mut explicit_flow_rels = resolve_effective_relaxations(
                        &expanded.catalog,
                        resolved,
                        ns,
                        conc_attrs,
                        None,
                    );
                    explicit_flow_rels.extend(resolve_effective_relaxations(
                        &expanded.catalog,
                        resolved,
                        ns,
                        &entry.bracket_attrs,
                        None,
                    ));
                    for (dns, dname) in explicit_flow_rels {
                        record(
                            format!("{dns}::{dname}"),
                            ns,
                            &entry_vis,
                            WiredAssumptionSite {
                                site_id: format!("flow:{f_fqn}"),
                                hook_kind: "flow_assumes",
                                lift_checkable: true,
                                runtime_e3_opt_out: false,
                                single_lift_effective: false,
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    }

    map.into_iter()
        .map(|(k, v)| (k, v.into_iter().collect()))
        .collect()
}

fn record_machine_sites(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    owner_comp: Option<&str>,
    eff_vis: &Visibility,
    mc: &faro_syntax::syntax::ast::MachineDecl,
    record: &mut impl FnMut(String, &str, &Visibility, WiredAssumptionSite),
) {
    let MachineTail::Inline { members, .. } = &mc.tail else {
        return;
    };
    let mc_fqn = owner_comp.map_or_else(
        || format!("{ns}::{}", mc.name),
        |c| format!("{ns}::{c}.{}", mc.name),
    );
    let mut tr_idx = 0usize;
    for mm in members {
        let MachineMember::Transition(tr) = mm else {
            continue;
        };
        let cur_idx = tr_idx;
        tr_idx += 1;
        let Some(val) = find_named(&tr.bracket_attrs, "unless_relaxed_by") else {
            continue;
        };
        let is_timer = matches!(
            &tr.rhs,
            TransitionRhs::Normal {
                trigger: TransitionTrigger::Timer(_),
                ..
            }
        );
        let rels: BTreeSet<String> = eval_attr_val_relaxations(catalog, resolved, ns, val)
            .into_iter()
            .collect();
        let single = is_timer && rels.len() == 1;
        let hook_kind = if !is_timer {
            "unless_relaxed_by_non_timer"
        } else if rels.len() > 1 {
            "unless_relaxed_by_multi"
        } else {
            "unless_relaxed_by"
        };
        let tr_name = tr
            .name
            .clone()
            .unwrap_or_else(|| format!("transition#{cur_idx}"));
        for asm_fqn in rels {
            record(
                asm_fqn,
                ns,
                eff_vis,
                WiredAssumptionSite {
                    site_id: format!("machine:{mc_fqn}.{tr_name}"),
                    hook_kind,
                    lift_checkable: is_timer,
                    runtime_e3_opt_out: is_timer,
                    single_lift_effective: single,
                },
            );
        }
    }
}
