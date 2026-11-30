//! Origin-deduplicated, `WildcardSet`-accurate wired-assumption site indexer and
//! namespace-visibility message sanitizers.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::{ResolvedCatalog, SymbolKind, collect_flow_steps};
use crate::expand::ExpandedCatalog;
use crate::query::{is_visible_to, narrower_vis};
use crate::syntax::ast::{
    AssumesSpec, AttrItem, AttrKey, AttrVal, CompMemberKind, Effect, Expr, MachineKind,
    MachineMember, Path, PortBodyItem, PortClause, TopEntryKind, TransitionKind, TransitionTarget,
    ViaKind, Visibility, WildcardOp, WildcardSet,
};

use super::super::what_if::assumptions::{collect_all_assumptions, collect_local_assumptions};
use super::WiredAssumptionSite;

/// Collects all wired assumption sites across `raw_catalog` and `expanded`, filtering reported
/// assumptions and sites to those visible from `viewer_ns` (or returning all when `viewer_ns` is `None`).
#[must_use]
pub fn collect_wired_assumption_sites(
    raw_catalog: &Catalog,
    expanded: &ExpandedCatalog,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
) -> BTreeMap<String, Vec<WiredAssumptionSite>> {
    collect_sites_internal(raw_catalog, expanded, resolved, viewer_ns, true)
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
                for step in collect_flow_steps(fl) {
                    if let Some(ps) = resolved.resolve_port(ns, &step.tail.callee) {
                        called_callee_ports.insert(format!("{}::{}.{}", ps.ns, ps.comp, ps.name));
                    }
                }
            }
        }
    }

    let mut map: BTreeMap<String, BTreeSet<WiredAssumptionSite>> = BTreeMap::new();

    let mut record_asm =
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

    // 1. Raw top-level macros (`std::bus::message!`, `std::http::webhook!`) recorded once at callsite.
    for (ns, cf) in &raw_catalog.files {
        let local_asms = collect_local_assumptions(&cf.file);
        for entry in &cf.file.entries {
            let TopEntryKind::Macro(mac) = &entry.kind else {
                continue;
            };
            let site_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            for item in &mac.attrs {
                if let AttrItem::Named {
                    key: AttrKey::Word(k),
                    value,
                } = item
                    && k == "assumes"
                {
                    for asm_fqn in eval_attr_val_assumes(resolved, ns, &local_asms, value) {
                        record_asm(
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
    }

    // 2. Expanded catalog constructs (skipping macro-synthesized child ports to prevent 5x inflation).
    for (ns, cf) in &expanded.catalog.files {
        let local_asms = collect_local_assumptions(&cf.file);
        for entry in &cf.file.entries {
            let entry_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            match &entry.kind {
                TopEntryKind::Datastore(ds) => {
                    for attr in &ds.attrs {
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
                            "isolation" => ("isolation", false, false),
                            "consistency" => ("consistency", false, false),
                            _ => continue,
                        };
                        for asm_fqn in eval_call_assumes(resolved, ns, &local_asms, value) {
                            record_asm(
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
                        matches!(o.library_rule, "std::bus::message" | "std::http::webhook")
                    }) {
                        continue;
                    }
                    for attr in &src.attrs {
                        let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value,
                        } = attr
                        else {
                            continue;
                        };
                        match k.as_str() {
                            "ordering" => {
                                for asm_fqn in eval_call_assumes(resolved, ns, &local_asms, value) {
                                    record_asm(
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
                            "assumes" => {
                                for asm_fqn in
                                    eval_attr_val_assumes(resolved, ns, &local_asms, value)
                                {
                                    record_asm(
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
                TopEntryKind::Component(comp) => {
                    for member in &comp.members {
                        let m_vis = member.vis.clone().unwrap_or(Visibility::Internal);
                        let eff_vis = narrower_vis(&entry_vis, &m_vis, ns);
                        match &member.kind {
                            CompMemberKind::Machine(mc) => {
                                if let MachineKind::Inline { members, .. } = &mc.kind {
                                    let mut tr_name_counts: BTreeMap<&str, usize> = BTreeMap::new();
                                    for mm in members {
                                        if let MachineMember::Transition(tr) = mm {
                                            *tr_name_counts
                                                .entry(tr.name.as_deref().unwrap_or("transition"))
                                                .or_insert(0) += 1;
                                        }
                                    }
                                    let mut tr_idx = 0usize;
                                    for mm in members {
                                        let MachineMember::Transition(tr) = mm else {
                                            continue;
                                        };
                                        let cur_tr_idx = tr_idx;
                                        tr_idx += 1;
                                        if let TransitionKind::Normal {
                                            to,
                                            via_kind,
                                            inhibited_under,
                                            ..
                                        } = &tr.kind
                                        {
                                            let raw_name =
                                                tr.name.as_deref().unwrap_or("transition");
                                            let tr_site_name = if tr.name.is_none()
                                                || tr_name_counts
                                                    .get(raw_name)
                                                    .copied()
                                                    .unwrap_or(0)
                                                    > 1
                                            {
                                                format!("{raw_name}#{cur_tr_idx}")
                                            } else {
                                                raw_name.to_owned()
                                            };
                                            let resolved_inhibs: BTreeSet<String> = inhibited_under
                                                .iter()
                                                .filter_map(|p| resolve_asm_path(resolved, ns, p))
                                                .collect();
                                            let is_auto_env = *via_kind == ViaKind::AutoEnv;
                                            let has_state_change = matches!(
                                                to,
                                                TransitionTarget::Tag(dst)
                                                    if tr.from.iter().any(|src| src != dst)
                                            );
                                            let modeled_auto_env = is_auto_env && has_state_change;
                                            // E3 `AutoEnv` uses `.any(...)` OR-inhibition, so lifting 1 of >=2
                                            // assumptions leaves the transition inhibited by its sibling.
                                            let single_ok = modeled_auto_env
                                                && inhibited_under.len() == 1
                                                && resolved_inhibs.len() == 1;
                                            let hook = if !is_auto_env {
                                                "inhibited_under_non_auto_env"
                                            } else if !has_state_change {
                                                "inhibited_under_noop"
                                            } else if single_ok {
                                                "inhibited_under"
                                            } else {
                                                "inhibited_under_multi"
                                            };
                                            for asm_fqn in resolved_inhibs {
                                                record_asm(
                                                    asm_fqn,
                                                    ns,
                                                    &eff_vis,
                                                    WiredAssumptionSite {
                                                        site_id: format!(
                                                            "machine:{ns}::{}.{tr_site_name}",
                                                            mc.name
                                                        ),
                                                        hook_kind: hook,
                                                        lift_checkable: modeled_auto_env,
                                                        runtime_e3_opt_out: modeled_auto_env,
                                                        single_lift_effective: single_ok,
                                                    },
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                            CompMemberKind::Port(port) => {
                                let comp_fqn = format!("{ns}::{}", comp.name);
                                let port_fqn = format!("{comp_fqn}.{}", port.name);
                                let is_macro_synth = expanded
                                    .origins
                                    .get(&comp_fqn)
                                    .or_else(|| expanded.origins.get(&port_fqn))
                                    .is_some_and(|o| {
                                        matches!(
                                            o.library_rule,
                                            "std::bus::message" | "std::http::webhook"
                                        )
                                    });
                                let mut has_external = false;
                                let mut has_env_clause = false;
                                let mut has_non_empty_env = false;
                                for clause in &port.tail.clauses {
                                    match clause {
                                        PortClause::Effects(effs) => {
                                            has_external = has_external
                                                || effs
                                                    .iter()
                                                    .any(|e| matches!(e, Effect::External(_)));
                                        }
                                        PortClause::Env(tags) => {
                                            has_env_clause = true;
                                            if !tags.is_empty() {
                                                has_non_empty_env = true;
                                            }
                                        }
                                        PortClause::Idempotent(attrs) => {
                                            for attr in attrs {
                                                if let AttrItem::Named {
                                                    key: AttrKey::Word(k),
                                                    value,
                                                } = attr
                                                    && k == "assumes"
                                                {
                                                    for asm_fqn in eval_attr_val_assumes(
                                                        resolved,
                                                        ns,
                                                        &local_asms,
                                                        value,
                                                    ) {
                                                        record_asm(
                                                            asm_fqn,
                                                            ns,
                                                            &eff_vis,
                                                            WiredAssumptionSite {
                                                                site_id: format!(
                                                                    "port:{port_fqn}.idempotent"
                                                                ),
                                                                hook_kind: "idempotent",
                                                                lift_checkable: true,
                                                                runtime_e3_opt_out: true,
                                                                single_lift_effective: true,
                                                            },
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                                if !is_macro_synth && let Some(body) = &port.tail.body {
                                    let is_ext_guard =
                                        has_external && has_env_clause && !has_non_empty_env;
                                    let is_reconcile_outbox =
                                        expanded.origins.get(&port_fqn).is_some_and(|o| {
                                            o.library_rule == "std::patterns::reconcile_outbox"
                                        });
                                    let is_pure_flow_entry = flow_entry_ports.contains(&port_fqn)
                                        && !is_reconcile_outbox
                                        && !called_callee_ports.contains(&port_fqn);
                                    let hook_kind = if is_ext_guard {
                                        "external_env_guard"
                                    } else if is_reconcile_outbox {
                                        "reconcile_outbox"
                                    } else if is_pure_flow_entry {
                                        "flow_entry_assumes"
                                    } else {
                                        "port_assumes"
                                    };
                                    for item in body {
                                        if let PortBodyItem::Assumes(spec) = item {
                                            for asm_fqn in
                                                eval_assumes_spec(resolved, ns, &local_asms, spec)
                                            {
                                                record_asm(
                                                    asm_fqn,
                                                    ns,
                                                    &eff_vis,
                                                    WiredAssumptionSite {
                                                        site_id: format!("port:{port_fqn}"),
                                                        hook_kind,
                                                        lift_checkable: is_ext_guard,
                                                        runtime_e3_opt_out: false,
                                                        single_lift_effective: false,
                                                    },
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                            CompMemberKind::Macro(_) => {}
                        }
                    }
                }
                TopEntryKind::Flow(flow) => {
                    let Some(conc) = &flow.concurrency else {
                        continue;
                    };
                    let flow_fqn = format!("{ns}::{}", flow.name);
                    for attr in conc {
                        let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value,
                        } = attr
                        else {
                            continue;
                        };
                        match k.as_str() {
                            "crash_model" => {
                                let modeled = is_e3_opt_out_call(value, "none");
                                let hook_kind = if modeled {
                                    "crash_model"
                                } else {
                                    "crash_model_unmodeled"
                                };
                                for asm_fqn in eval_call_assumes(resolved, ns, &local_asms, value) {
                                    record_asm(
                                        asm_fqn,
                                        ns,
                                        &entry_vis,
                                        WiredAssumptionSite {
                                            site_id: format!("flow:{flow_fqn}.crash_model"),
                                            hook_kind,
                                            lift_checkable: modeled,
                                            runtime_e3_opt_out: modeled,
                                            single_lift_effective: modeled,
                                        },
                                    );
                                }
                            }
                            "liveness" => {
                                for asm_fqn in eval_call_assumes(resolved, ns, &local_asms, value) {
                                    record_asm(
                                        asm_fqn,
                                        ns,
                                        &entry_vis,
                                        WiredAssumptionSite {
                                            site_id: format!("flow:{flow_fqn}.liveness"),
                                            hook_kind: "liveness",
                                            lift_checkable: false,
                                            runtime_e3_opt_out: false,
                                            single_lift_effective: false,
                                        },
                                    );
                                }
                            }
                            "assumes" => {
                                for asm_fqn in
                                    eval_attr_val_assumes(resolved, ns, &local_asms, value)
                                {
                                    record_asm(
                                        asm_fqn,
                                        ns,
                                        &entry_vis,
                                        WiredAssumptionSite {
                                            site_id: format!("flow:{flow_fqn}.concurrency"),
                                            hook_kind: "flow_assumes",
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
                _ => {}
            }
        }
    }

    map.into_iter()
        .map(|(k, v)| (k, v.into_iter().collect()))
        .collect()
}

pub(super) fn resolve_asm_path(
    resolved: &ResolvedCatalog,
    ns: &str,
    path: &Path,
) -> Option<String> {
    let (tns, tname) = resolved.resolve_item(ns, path)?;
    let sym = resolved.symbols.get(&tns)?.get(&tname)?;
    (sym.kind == SymbolKind::Assumption && (tns == ns || is_visible_to(&sym.vis, &tns, ns)))
        .then(|| format!("{tns}::{tname}"))
}

fn eval_wildcard_assumes(
    resolved: &ResolvedCatalog,
    ns: &str,
    local_asms: &[String],
    ws: &WildcardSet,
) -> BTreeSet<String> {
    let mut active: BTreeSet<String> = local_asms.iter().map(|a| format!("{ns}::{a}")).collect();
    for (op, paths) in &ws.ops {
        for p in paths {
            if let Some(fqn) = resolve_asm_path(resolved, ns, p) {
                match op {
                    WildcardOp::Add => {
                        active.insert(fqn);
                    }
                    WildcardOp::Sub => {
                        active.remove(&fqn);
                    }
                }
            }
        }
    }
    active
}

pub(super) fn eval_attr_val_assumes(
    resolved: &ResolvedCatalog,
    ns: &str,
    local_asms: &[String],
    val: &AttrVal,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    match val {
        AttrVal::List { items, .. } => {
            for it in items {
                out.extend(eval_attr_val_assumes(resolved, ns, local_asms, it));
            }
        }
        AttrVal::Expr(Expr::Ref(r)) if r.field_path.fields.is_empty() && r.tag.is_none() => {
            if let Some(fqn) = resolve_asm_path(resolved, ns, &r.field_path.path) {
                out.insert(fqn);
            }
        }
        AttrVal::Wildcard(ws) => {
            out.extend(eval_wildcard_assumes(resolved, ns, local_asms, ws));
        }
        _ => {}
    }
    out
}

fn attr_val_is_explicit_paths(val: &AttrVal) -> bool {
    match val {
        AttrVal::Expr(Expr::Ref(r)) => r.field_path.fields.is_empty() && r.tag.is_none(),
        AttrVal::List { items, .. } => {
            !items.is_empty() && items.iter().all(attr_val_is_explicit_paths)
        }
        _ => false,
    }
}

fn is_e3_opt_out_call(val: &AttrVal, expected_callee: &str) -> bool {
    let AttrVal::Expr(Expr::Call { callee, args }) = val else {
        return false;
    };
    if callee.field_path.path.segments.last().map(String::as_str) != Some(expected_callee) {
        return false;
    }
    let mut has_explicit_assumes = false;
    for arg in args {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = arg
            && k == "assumes"
        {
            if !attr_val_is_explicit_paths(value) {
                return false;
            }
            has_explicit_assumes = true;
        }
    }
    has_explicit_assumes
}

fn eval_call_assumes(
    resolved: &ResolvedCatalog,
    ns: &str,
    local_asms: &[String],
    val: &AttrVal,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let AttrVal::Expr(Expr::Call { args, .. }) = val else {
        return out;
    };
    for arg in args {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = arg
            && k == "assumes"
        {
            out.extend(eval_attr_val_assumes(resolved, ns, local_asms, value));
        }
    }
    out
}

pub(super) fn eval_assumes_spec(
    resolved: &ResolvedCatalog,
    ns: &str,
    local_asms: &[String],
    spec: &AssumesSpec,
) -> BTreeSet<String> {
    match spec {
        AssumesSpec::List(paths) => paths
            .iter()
            .filter_map(|p| resolve_asm_path(resolved, ns, p))
            .collect(),
        AssumesSpec::Wildcard(ws) => eval_wildcard_assumes(resolved, ns, local_asms, ws),
    }
}
