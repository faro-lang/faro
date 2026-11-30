//! Per-component implementation work-package generator (`faro_packet` `format=work_package`).
//!
//! Writes a single deterministic JSON artifact (`.faro/out/<stem>.work_package.json`) containing
//! exact guards, contracts, machines, locks, obligations, invariants, wired assumptions, D2
//! injectable-seam prerequisites, governance metadata, and linked bounded scenarios (`S1..Sn`).

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e2_interval;
use crate::fmt::render_inv_scope_summary;
use crate::json::JsonValue;
use crate::query::slice::ScopedSliceSelection;
use crate::syntax::ast::{
    AttrItem, AttrKey, AttrVal, CompMemberKind, CompensateSection, ComponentDecl, Expr, FlowBody,
    InvScope, InvariantBody, InvariantDecl, Literal, MachineDecl, NamedAttrDecl, PortDecl,
    StepDecl, TopEntryKind,
};

use super::helpers::{
    REDACTED_EXPR_SENTINEL, collect_wired_assumptions_from_attrs, exact_i128_json, fmt_simple_expr,
    is_port_visible, is_symbol_visible,
};
use super::scenarios::TrustedContractTuple;
use super::work_package_flows::build_flow_blueprints_json;
use super::work_package_members::{build_machine_json, build_port_json, render_checked_expr};
use super::{PacketScenario, ResolvedSubject};

/// Deterministic serialized output of the `work_package` builder.
pub(super) struct BuiltWorkPackages {
    pub json: JsonValue,
    pub package_count: usize,
}

pub(super) struct CatalogIndex<'a> {
    pub(super) expanded: &'a Catalog,
    pub(super) resolved: &'a ResolvedCatalog,
    pub(super) type_idx: e2_interval::TypeIndex<'a>,
    datastores: BTreeMap<String, (&'a str, &'a [AttrItem])>,
    locks: BTreeMap<String, (&'a str, &'a NamedAttrDecl)>,
    obligations: BTreeMap<String, (&'a str, &'a NamedAttrDecl)>,
    invariants: Vec<(&'a str, &'a InvariantDecl)>,
    flow_invoked_comps: BTreeMap<String, BTreeSet<String>>,
    flow_locks: BTreeMap<String, Vec<(String, String)>>,
    flow_assumptions: BTreeMap<String, BTreeSet<String>>,
    primary_flow_target_comps: BTreeSet<String>,
}

/// Builds the complete deterministic `.work_package.json` payload for all visible scoped components.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn build_work_packages(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    selection: &ScopedSliceSelection,
    default_ns: Option<&str>,
    catalog_name: &str,
    subject: &ResolvedSubject,
    scenarios: &[PacketScenario],
    honesty_unknowns: &[String],
    trusted_contracts: &[TrustedContractTuple],
    smt_no_solver_scoped: bool,
) -> BuiltWorkPackages {
    let idx = build_catalog_index(expanded, resolved, selection);

    let mut packages_by_fqn: BTreeMap<String, JsonValue> = BTreeMap::new();
    let mut all_lock_fqns: BTreeSet<String> = BTreeSet::new();
    let mut all_obl_fqns: BTreeSet<String> = BTreeSet::new();
    let mut all_assumptions: BTreeSet<String> = BTreeSet::new();
    let mut all_invariants: BTreeMap<String, JsonValue> = BTreeMap::new();
    let mut linked_scenario_ids: BTreeSet<String> = BTreeSet::new();
    let mut needs_injectable_seams = false;
    let mut needs_idempotent_double_note = false;

    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Component(comp) = &entry.kind else {
                continue;
            };
            let comp_fqn = format!("{ns}::{}", comp.name);
            let mut scoped_ports: Vec<&PortDecl> = Vec::new();
            let mut scoped_machines: Vec<&MachineDecl> = Vec::new();
            let mut is_primary = idx.primary_flow_target_comps.contains(&comp_fqn);

            for member in &comp.members {
                match &member.kind {
                    CompMemberKind::Port(port) => {
                        let p_fqn = format!("{ns}::{}.{}", comp.name, port.name);
                        if selection.node_ids.contains(&p_fqn) {
                            if selection.seed_ids.contains(&p_fqn) {
                                is_primary = true;
                            }
                            scoped_ports.push(port);
                        }
                    }
                    CompMemberKind::Machine(mach) => {
                        let m_fqn = format!("{ns}::{}", mach.name);
                        if selection.node_ids.contains(&m_fqn) {
                            if selection.seed_ids.contains(&m_fqn) {
                                is_primary = true;
                            }
                            scoped_machines.push(mach);
                        }
                    }
                    CompMemberKind::Macro(_) => {}
                }
            }
            if scoped_ports.is_empty() && scoped_machines.is_empty() {
                continue;
            }
            scoped_ports.sort_by(|a, b| a.name.cmp(&b.name));
            scoped_machines.sort_by(|a, b| a.name.cmp(&b.name));

            let anchor_node_id = scoped_ports
                .first()
                .map(|p| format!("{ns}::{}.{}", comp.name, p.name))
                .or_else(|| scoped_machines.first().map(|m| format!("{ns}::{}", m.name)))
                .unwrap_or_else(|| comp_fqn.clone());

            let pkg = build_single_component_package(
                &idx,
                ns,
                comp,
                &comp_fqn,
                &anchor_node_id,
                is_primary,
                &scoped_ports,
                &scoped_machines,
                selection,
                default_ns,
                scenarios,
                trusted_contracts,
                &mut all_lock_fqns,
                &mut all_obl_fqns,
                &mut all_assumptions,
                &mut all_invariants,
                &mut linked_scenario_ids,
                &mut needs_injectable_seams,
                &mut needs_idempotent_double_note,
            );
            packages_by_fqn.insert(comp_fqn, pkg);
        }
    }

    let package_count = packages_by_fqn.len();
    let packages: Vec<JsonValue> = packages_by_fqn.into_values().collect();
    let flows_json = build_flow_blueprints_json(&idx, selection, default_ns);
    let locks_json: Vec<JsonValue> = all_lock_fqns
        .iter()
        .filter_map(|lk_fqn| {
            idx.locks
                .get(lk_fqn)
                .map(|(_, lk)| lock_to_json(lk_fqn, lk))
        })
        .collect();
    let obligations_json: Vec<JsonValue> = all_obl_fqns
        .iter()
        .filter_map(|ob_fqn| {
            idx.obligations.get(ob_fqn).map(|(ob_ns, ob)| {
                obligation_to_json(idx.resolved, ob_fqn, ob_ns, ob, default_ns, selection)
            })
        })
        .collect();
    let invariants_json: Vec<JsonValue> = all_invariants.into_values().collect();
    let scenarios_json: Vec<JsonValue> = scenarios
        .iter()
        .filter(|s| linked_scenario_ids.contains(&s.id))
        .map(scenario_to_json)
        .collect();

    let mut caveats = Vec::new();
    if !subject.approved {
        caveats.push(JsonValue::Str(
            "DRAFT: unapproved proposal; do not treat as authoritative".to_owned(),
        ));
    }
    if smt_no_solver_scoped {
        caveats.push(JsonValue::Str(
            "E2b SMT solver (z3) unavailable; realizability checks skipped".to_owned(),
        ));
    }
    caveats.push(JsonValue::Str(
        "partitions=1: cross-partition races out of scope in v0.1".to_owned(),
    ));

    let mut prerequisites = Vec::new();
    if needs_injectable_seams {
        prerequisites.push(JsonValue::Str(
            "Inject external(...) and db_txn(...) ports behind mockable/fault-injectable seams (D2) so scenarios replay deterministically.".to_owned(),
        ));
    }
    if needs_idempotent_double_note {
        prerequisites.push(JsonValue::Str(
            "IdempotentHit suppression assumes the remote service enforces the declared idempotency key; test doubles must mirror that assumption.".to_owned(),
        ));
    }

    let decision_note = subject
        .proposal_record
        .as_ref()
        .and_then(|rec| rec.decision_note.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or(JsonValue::Null, |s| JsonValue::Str(s.to_owned()));

    let removed_constructs: Vec<JsonValue> = subject
        .proposal_record
        .as_ref()
        .map(|rec| {
            rec.ops
                .iter()
                .filter_map(|op| op.trim().strip_prefix("del ").map(|r| r.trim().to_owned()))
                .collect::<BTreeSet<String>>()
                .into_iter()
                .map(JsonValue::Str)
                .collect()
        })
        .unwrap_or_default();

    let mut root = BTreeMap::new();
    root.insert("schema_version".to_owned(), JsonValue::Number(1.0));
    root.insert(
        "catalog".to_owned(),
        JsonValue::Str(catalog_name.to_owned()),
    );
    root.insert(
        "subject".to_owned(),
        JsonValue::Str(subject.subject_label.clone()),
    );
    root.insert("approved".to_owned(), JsonValue::Bool(subject.approved));
    root.insert("digest".to_owned(), JsonValue::Str(subject.digest.clone()));
    root.insert(
        "complete".to_owned(),
        JsonValue::Bool(honesty_unknowns.is_empty()),
    );
    root.insert("decision_note".to_owned(), decision_note);
    root.insert(
        "removed_constructs".to_owned(),
        JsonValue::Array(removed_constructs),
    );
    root.insert("caveats".to_owned(), JsonValue::Array(caveats));
    root.insert(
        "code_shape_prerequisites".to_owned(),
        JsonValue::Array(prerequisites),
    );
    root.insert(
        "unknowns".to_owned(),
        JsonValue::Array(
            honesty_unknowns
                .iter()
                .cloned()
                .map(JsonValue::Str)
                .collect(),
        ),
    );
    root.insert(
        "unmodeled_warnings".to_owned(),
        JsonValue::Array(
            selection
                .unknowns
                .iter()
                .cloned()
                .map(JsonValue::Str)
                .collect(),
        ),
    );
    root.insert("flows".to_owned(), JsonValue::Array(flows_json));
    if !locks_json.is_empty() {
        root.insert("locks".to_owned(), JsonValue::Array(locks_json));
    }
    if !obligations_json.is_empty() {
        root.insert("obligations".to_owned(), JsonValue::Array(obligations_json));
    }
    if !invariants_json.is_empty() {
        root.insert("invariants".to_owned(), JsonValue::Array(invariants_json));
    }
    if !all_assumptions.is_empty() {
        root.insert(
            "assumptions".to_owned(),
            JsonValue::Array(all_assumptions.into_iter().map(JsonValue::Str).collect()),
        );
    }
    root.insert("packages".to_owned(), JsonValue::Array(packages));
    if !scenarios_json.is_empty() {
        root.insert("scenarios".to_owned(), JsonValue::Array(scenarios_json));
    }

    BuiltWorkPackages {
        json: JsonValue::Object(root),
        package_count,
    }
}

#[allow(clippy::too_many_lines)]
fn build_catalog_index<'a>(
    expanded: &'a Catalog,
    resolved: &'a ResolvedCatalog,
    selection: &ScopedSliceSelection,
) -> CatalogIndex<'a> {
    let type_idx = e2_interval::build_type_index(expanded, resolved);
    let mut datastores = BTreeMap::new();
    let mut locks = BTreeMap::new();
    let mut obligations = BTreeMap::new();
    let mut invariants = Vec::new();
    let mut flow_invoked_comps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut flow_locks: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut flow_assumptions: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut primary_flow_target_comps = BTreeSet::new();

    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Datastore(ds) => {
                    datastores.insert(
                        format!("{ns}::{}", ds.name),
                        (ns.as_str(), ds.attrs.as_slice()),
                    );
                }
                TopEntryKind::Lock(lk) => {
                    locks.insert(format!("{ns}::{}", lk.name), (ns.as_str(), lk));
                }
                TopEntryKind::Obligation(ob) => {
                    obligations.insert(format!("{ns}::{}", ob.name), (ns.as_str(), ob));
                }
                TopEntryKind::Invariant(inv) => {
                    invariants.push((ns.as_str(), inv));
                }
                TopEntryKind::Flow(flow) => {
                    let flow_fqn = format!("{ns}::{}", flow.name);
                    if !selection.node_ids.contains(&flow_fqn) {
                        continue;
                    }
                    let mut invoked = BTreeSet::new();
                    if let Some(ps) = resolved.resolve_port(ns, &flow.target) {
                        let target_comp_fqn = format!("{}::{}", ps.ns, ps.comp);
                        let target_port_fqn = format!("{target_comp_fqn}.{}", ps.name);
                        if selection.seed_ids.contains(&flow_fqn) {
                            primary_flow_target_comps.insert(target_comp_fqn.clone());
                        }
                        if selection.node_ids.contains(&target_port_fqn) {
                            invoked.insert(target_comp_fqn);
                        }
                    }
                    let steps: Vec<&StepDecl> = match &flow.body {
                        FlowBody::Explicit(items) => items.iter().map(|i| &i.step).collect(),
                        FlowBody::Sectioned { steps, compensate } => {
                            let mut v: Vec<&StepDecl> = steps.iter().collect();
                            if let Some(CompensateSection::Steps(cs)) = compensate {
                                v.extend(cs.iter());
                            }
                            v
                        }
                    };
                    for st in steps {
                        if let Some(ps) = resolved.resolve_port(ns, &st.tail.callee) {
                            let port_fqn = format!("{}::{}.{}", ps.ns, ps.comp, ps.name);
                            if selection.node_ids.contains(&port_fqn) {
                                invoked.insert(format!("{}::{}", ps.ns, ps.comp));
                            }
                        }
                    }
                    flow_invoked_comps.insert(flow_fqn.clone(), invoked);

                    let mut lks = Vec::new();
                    for span in &flow.hold_locks {
                        if let Some((l_ns, l_name)) = resolved.resolve_item(ns, &span.lock) {
                            lks.push((ns.clone(), format!("{l_ns}::{l_name}")));
                        }
                    }
                    flow_locks.insert(flow_fqn.clone(), lks);

                    let mut f_asms = BTreeSet::new();
                    collect_wired_assumptions_from_attrs(
                        expanded,
                        resolved,
                        &flow_fqn,
                        ns,
                        &flow.attrs,
                        selection,
                        &mut f_asms,
                    );
                    if let Some(conc) = &flow.concurrency {
                        collect_wired_assumptions_from_attrs(
                            expanded,
                            resolved,
                            &flow_fqn,
                            ns,
                            conc,
                            selection,
                            &mut f_asms,
                        );
                    }
                    flow_assumptions.insert(flow_fqn, f_asms);
                }
                _ => {}
            }
        }
    }

    CatalogIndex {
        expanded,
        resolved,
        type_idx,
        datastores,
        locks,
        obligations,
        invariants,
        flow_invoked_comps,
        flow_locks,
        flow_assumptions,
        primary_flow_target_comps,
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn build_single_component_package(
    idx: &CatalogIndex<'_>,
    ns: &str,
    comp: &ComponentDecl,
    comp_fqn: &str,
    anchor_node_id: &str,
    is_primary: bool,
    scoped_ports: &[&PortDecl],
    scoped_machines: &[&MachineDecl],
    selection: &ScopedSliceSelection,
    default_ns: Option<&str>,
    scenarios: &[PacketScenario],
    trusted_contracts: &[TrustedContractTuple],
    all_lock_fqns: &mut BTreeSet<String>,
    all_obl_fqns: &mut BTreeSet<String>,
    all_assumptions: &mut BTreeSet<String>,
    all_invariants: &mut BTreeMap<String, JsonValue>,
    linked_scenario_ids: &mut BTreeSet<String>,
    needs_injectable_seams: &mut bool,
    needs_idempotent_double_note: &mut bool,
) -> JsonValue {
    let filter_paths = |paths: &[crate::syntax::ast::Path]| -> Vec<String> {
        let mut out = BTreeSet::new();
        for p in paths {
            if let Some((d_ns, d_name)) = idx.resolved.resolve_item(ns, p)
                && is_symbol_visible(
                    idx.resolved,
                    anchor_node_id,
                    ns,
                    &d_ns,
                    &d_name,
                    default_ns,
                    selection,
                )
            {
                out.insert(format!("{d_ns}::{d_name}"));
            }
        }
        out.into_iter().collect()
    };

    let deps = filter_paths(&comp.deps);
    let async_deps = filter_paths(&comp.async_deps);
    let modifies = filter_paths(&comp.modifies);

    let mut comp_assumptions: BTreeSet<String> = BTreeSet::new();
    let mut comp_lock_fqns: BTreeSet<String> = BTreeSet::new();
    let mut comp_obl_fqns: BTreeSet<String> = BTreeSet::new();
    let mut scoped_datastores: BTreeSet<(String, String, String)> = BTreeSet::new();

    for schema_path in &comp.modifies {
        if let Some((s_ns, s_name)) = idx.resolved.resolve_item(ns, schema_path)
            && let Some(ds_fqn) = idx
                .resolved
                .schema_datastores
                .get(&s_ns)
                .and_then(|m| m.get(&s_name))
        {
            scoped_datastores.insert((anchor_node_id.to_owned(), ns.to_owned(), ds_fqn.clone()));
        }
    }

    let mut ports_json = Vec::with_capacity(scoped_ports.len());
    let mut port_fqns = BTreeSet::new();
    for port in scoped_ports {
        let port_fqn = format!("{ns}::{}.{}", comp.name, port.name);
        port_fqns.insert(port_fqn.clone());
        let port_js = build_port_json(
            idx,
            ns,
            &port_fqn,
            port,
            selection,
            default_ns,
            trusted_contracts,
            &mut comp_assumptions,
            &mut comp_lock_fqns,
            &mut comp_obl_fqns,
            &mut scoped_datastores,
            needs_injectable_seams,
            needs_idempotent_double_note,
        );
        ports_json.push(port_js);
    }

    let mut machines_json = Vec::with_capacity(scoped_machines.len());
    let mut machine_fqns = BTreeSet::new();
    for mach in scoped_machines {
        let mach_fqn = format!("{ns}::{}", mach.name);
        machine_fqns.insert(mach_fqn.clone());
        machines_json.push(build_machine_json(
            idx,
            ns,
            &comp.name,
            &mach_fqn,
            mach,
            selection,
            default_ns,
            &mut comp_assumptions,
        ));
    }

    let mut comp_flows: Vec<String> = Vec::new();
    for (flow_fqn, invoked) in &idx.flow_invoked_comps {
        if invoked.contains(comp_fqn) {
            comp_flows.push(flow_fqn.clone());
            if let Some(lks) = idx.flow_locks.get(flow_fqn) {
                for (f_ns, lk_fqn) in lks {
                    if selection.is_ref_visible(flow_fqn, f_ns, lk_fqn) {
                        comp_lock_fqns.insert(lk_fqn.clone());
                    }
                }
            }
            if let Some(asms) = idx.flow_assumptions.get(flow_fqn) {
                comp_assumptions.extend(asms.iter().cloned());
            }
        }
    }

    for (from_node_id, from_ns, ds_fqn) in &scoped_datastores {
        if let Some((ds_ns, attrs)) = idx.datastores.get(ds_fqn) {
            let mut ds_asms = BTreeSet::new();
            collect_wired_assumptions_from_attrs(
                idx.expanded,
                idx.resolved,
                from_node_id,
                ds_ns,
                attrs,
                selection,
                &mut ds_asms,
            );
            for asm in ds_asms {
                if selection.is_ref_visible(from_node_id, from_ns, &asm) {
                    comp_assumptions.insert(asm);
                }
            }
        }
    }

    all_lock_fqns.extend(comp_lock_fqns);
    all_obl_fqns.extend(comp_obl_fqns);
    all_assumptions.extend(comp_assumptions);

    collect_component_invariants_json(
        idx,
        comp_fqn,
        &port_fqns,
        selection,
        default_ns,
        all_invariants,
    );

    let flow_set: BTreeSet<&str> = comp_flows.iter().map(String::as_str).collect();
    let modify_set: BTreeSet<&str> = modifies.iter().map(String::as_str).collect();
    let linked_scenarios: Vec<JsonValue> = scenarios
        .iter()
        .filter(|s| {
            let matches_ref = |r: &str| -> bool {
                port_fqns.contains(r)
                    || machine_fqns.contains(r)
                    || flow_set.contains(r)
                    || modify_set.contains(r)
                    || modify_set
                        .iter()
                        .any(|m| r.strip_prefix(m).is_some_and(|rest| rest.starts_with('.')))
            };
            matches_ref(&s.target) || s.source_refs.iter().any(|r| matches_ref(r))
        })
        .map(|s| {
            linked_scenario_ids.insert(s.id.clone());
            JsonValue::Str(s.id.clone())
        })
        .collect();

    let mut pkg = BTreeMap::new();
    pkg.insert("component".to_owned(), JsonValue::Str(comp_fqn.to_owned()));
    pkg.insert(
        "scope".to_owned(),
        JsonValue::Str(if is_primary { "primary" } else { "dependency" }.to_owned()),
    );
    if let Some(d) = &comp.description {
        pkg.insert("description".to_owned(), JsonValue::Str(d.clone()));
    }
    if !deps.is_empty() {
        pkg.insert(
            "deps".to_owned(),
            JsonValue::Array(deps.into_iter().map(JsonValue::Str).collect()),
        );
    }
    if !async_deps.is_empty() {
        pkg.insert(
            "async_deps".to_owned(),
            JsonValue::Array(async_deps.into_iter().map(JsonValue::Str).collect()),
        );
    }
    if !modifies.is_empty() {
        pkg.insert(
            "modifies".to_owned(),
            JsonValue::Array(modifies.into_iter().map(JsonValue::Str).collect()),
        );
    }
    if !ports_json.is_empty() {
        pkg.insert("ports".to_owned(), JsonValue::Array(ports_json));
    }
    if !machines_json.is_empty() {
        pkg.insert("machines".to_owned(), JsonValue::Array(machines_json));
    }
    if !comp_flows.is_empty() {
        pkg.insert(
            "flows".to_owned(),
            JsonValue::Array(comp_flows.into_iter().map(JsonValue::Str).collect()),
        );
    }
    if !linked_scenarios.is_empty() {
        pkg.insert("scenarios".to_owned(), JsonValue::Array(linked_scenarios));
    }
    JsonValue::Object(pkg)
}

fn lock_to_json(fqn: &str, lk: &NamedAttrDecl) -> JsonValue {
    let mut m = BTreeMap::new();
    m.insert("id".to_owned(), JsonValue::Str(fqn.to_owned()));
    let mut partition = JsonValue::Null;
    let mut rank = JsonValue::Null;
    let mut reentrant = JsonValue::Bool(false);
    for attr in &lk.attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value: AttrVal::Expr(e),
        } = attr
        {
            match k.as_str() {
                "partition" => partition = JsonValue::Str(fmt_simple_expr(e)),
                "rank" => {
                    if let Expr::Literal(Literal::Int(s)) = e
                        && let Ok(v) = s.replace('_', "").parse::<i128>()
                    {
                        rank = exact_i128_json(v);
                    }
                }
                "reentrant" => {
                    if let Expr::Literal(Literal::Bool(b)) = e {
                        reentrant = JsonValue::Bool(*b);
                    }
                }
                _ => {}
            }
        }
    }
    m.insert("partition".to_owned(), partition);
    m.insert("rank".to_owned(), rank);
    m.insert("reentrant".to_owned(), reentrant);
    JsonValue::Object(m)
}

fn obligation_to_json(
    resolved: &ResolvedCatalog,
    fqn: &str,
    ns: &str,
    ob: &NamedAttrDecl,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> JsonValue {
    let mut m = BTreeMap::new();
    m.insert("id".to_owned(), JsonValue::Str(fqn.to_owned()));
    let mut scope = JsonValue::Null;
    let mut cleanup_via = JsonValue::Null;
    let mut terminal_allowed = JsonValue::Bool(false);
    for attr in &ob.attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value: AttrVal::Expr(e),
        } = attr
        {
            match k.as_str() {
                "scope" => scope = JsonValue::Str(fmt_simple_expr(e)),
                "terminal_allowed_on_err" => {
                    if let Expr::Literal(Literal::Bool(b)) = e {
                        terminal_allowed = JsonValue::Bool(*b);
                    }
                }
                "cleanup_via" => {
                    if let Expr::Ref(r) = e
                        && let Some(ps) = resolved.resolve_port(ns, r)
                        && is_port_visible(
                            resolved, fqn, ns, &ps.ns, &ps.comp, &ps.name, default_ns, selection,
                        )
                    {
                        cleanup_via = JsonValue::Str(format!("{}::{}.{}", ps.ns, ps.comp, ps.name));
                    }
                }
                _ => {}
            }
        }
    }
    m.insert("scope".to_owned(), scope);
    m.insert("cleanup_via".to_owned(), cleanup_via);
    m.insert("terminal_allowed_on_err".to_owned(), terminal_allowed);
    JsonValue::Object(m)
}

fn collect_component_invariants_json(
    idx: &CatalogIndex<'_>,
    comp_fqn: &str,
    port_fqns: &BTreeSet<String>,
    selection: &ScopedSliceSelection,
    default_ns: Option<&str>,
    invs_by_id: &mut BTreeMap<String, JsonValue>,
) {
    for (inv_ns, inv) in &idx.invariants {
        let inv_fqn = format!("{inv_ns}::{}", inv.name);
        if invs_by_id.contains_key(&inv_fqn) || !selection.node_ids.contains(&inv_fqn) {
            continue;
        }
        let by_matches = inv.by.iter().any(|p| {
            idx.resolved
                .resolve_item(inv_ns, p)
                .is_some_and(|(c_ns, c_name)| format!("{c_ns}::{c_name}") == comp_fqn)
        });
        let scope_matches = match &inv.scope {
            InvScope::OnInvoke(r) => idx.resolved.resolve_port(inv_ns, r).is_some_and(|ps| {
                port_fqns.contains(&format!("{}::{}.{}", ps.ns, ps.comp, ps.name))
            }),
            _ => false,
        };
        if !by_matches && !scope_matches {
            continue;
        }
        let mut by_vis = BTreeSet::new();
        for p in &inv.by {
            if let Some((c_ns, c_name)) = idx.resolved.resolve_item(inv_ns, p)
                && is_symbol_visible(
                    idx.resolved,
                    &inv_fqn,
                    inv_ns,
                    &c_ns,
                    &c_name,
                    default_ns,
                    selection,
                )
            {
                by_vis.insert(format!("{c_ns}::{c_name}"));
            }
        }
        let scope_str = match &inv.scope {
            InvScope::OnInvoke(r) => {
                let port_ok = idx.resolved.resolve_port(inv_ns, r).is_some_and(|ps| {
                    is_port_visible(
                        idx.resolved,
                        &inv_fqn,
                        inv_ns,
                        &ps.ns,
                        &ps.comp,
                        &ps.name,
                        default_ns,
                        selection,
                    )
                });
                if port_ok {
                    render_inv_scope_summary(&inv.scope)
                } else {
                    "on invoke [redacted]".to_owned()
                }
            }
            _ => render_inv_scope_summary(&inv.scope),
        };
        let expr_str = match &inv.body {
            InvariantBody::Expr(e) => {
                render_checked_expr(e, idx.resolved, &inv_fqn, inv_ns, default_ns, selection)
            }
            InvariantBody::Pattern(_) => REDACTED_EXPR_SENTINEL.to_owned(),
        };
        let mut im = BTreeMap::new();
        im.insert("id".to_owned(), JsonValue::Str(inv_fqn.clone()));
        im.insert("scope".to_owned(), JsonValue::Str(scope_str));
        im.insert(
            "by".to_owned(),
            JsonValue::Array(by_vis.into_iter().map(JsonValue::Str).collect()),
        );
        im.insert("expr".to_owned(), JsonValue::Str(expr_str));
        invs_by_id.insert(inv_fqn, JsonValue::Object(im));
    }
}

fn scenario_to_json(s: &PacketScenario) -> JsonValue {
    let mut m = BTreeMap::new();
    m.insert("id".to_owned(), JsonValue::Str(s.id.clone()));
    m.insert("category".to_owned(), JsonValue::Str(s.category.clone()));
    m.insert("target".to_owned(), JsonValue::Str(s.target.clone()));
    m.insert("title".to_owned(), JsonValue::Str(s.title.clone()));
    m.insert(
        "expected_outcome".to_owned(),
        JsonValue::Str(s.expected_outcome.clone()),
    );
    m.insert(
        "source_refs".to_owned(),
        JsonValue::Array(s.source_refs.iter().cloned().map(JsonValue::Str).collect()),
    );
    m.insert(
        "steps".to_owned(),
        JsonValue::Array(s.steps.iter().cloned().map(JsonValue::Str).collect()),
    );
    JsonValue::Object(m)
}
