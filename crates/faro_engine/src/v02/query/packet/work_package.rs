//! Per-component implementation work-package generator (`faro_packet` `format=work_package`)
//! for `.faro` v0.2.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::v02::ast::{CompMemberKind, InvariantBody, TopEntryKind};
use faro_syntax::v02::fmt::render_expr;

use crate::json::JsonValue;
use crate::v02::catalog::Catalog;
use crate::v02::check::e0_resolve::ResolvedCatalog;
use crate::v02::check::e2_interval;
use crate::v02::expand::patterns::find_named;
use crate::v02::query::slice::ScopedSliceSelection;

use super::helpers::collect_wired_relaxations_from_attrs;
use super::work_package_members::{build_flow_json, build_machine_json, build_port_json};
use super::{PacketScenario, ResolvedSubject};

/// Deterministic serialized output of the `work_package` builder.
pub(super) struct BuiltWorkPackages {
    pub json: JsonValue,
    pub package_count: usize,
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn build_work_packages(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    selection: &ScopedSliceSelection,
    catalog_name: &str,
    subject: &ResolvedSubject,
    scenarios: &[PacketScenario],
    honesty_unknowns: &[String],
    smt_no_solver_scoped: bool,
) -> BuiltWorkPackages {
    let type_idx = e2_interval::build_type_index(expanded, resolved);
    let mut packages = Vec::new();
    let mut flows_json = Vec::new();
    let mut locks_json = Vec::new();
    let mut obligations_json = Vec::new();
    let mut invariants_json = Vec::new();
    let mut all_relaxations = BTreeSet::new();

    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Component(comp) => {
                    let comp_fqn = format!("{ns}::{}", comp.name);
                    let mut ports = Vec::new();
                    let mut machines = Vec::new();
                    let mut is_primary = selection.seed_ids.contains(&comp_fqn);
                    for member in &comp.members {
                        match &member.kind {
                            CompMemberKind::Port(port) => {
                                let p_fqn = format!("{ns}::{}.{}", comp.name, port.name);
                                if selection.node_ids.contains(&p_fqn) {
                                    if selection.seed_ids.contains(&p_fqn) {
                                        is_primary = true;
                                    }
                                    collect_wired_relaxations_from_attrs(
                                        expanded,
                                        resolved,
                                        &p_fqn,
                                        ns,
                                        &member.bracket_attrs,
                                        selection,
                                        &mut all_relaxations,
                                    );
                                    ports.push(build_port_json(
                                        &type_idx,
                                        ns,
                                        &p_fqn,
                                        &member.bracket_attrs,
                                        port,
                                        member.description.as_deref(),
                                    ));
                                }
                            }
                            CompMemberKind::Machine(mach) => {
                                let m_fqn = format!("{ns}::{}.{}", comp.name, mach.name);
                                if selection.node_ids.contains(&m_fqn) {
                                    if selection.seed_ids.contains(&m_fqn) {
                                        is_primary = true;
                                    }
                                    machines.push(build_machine_json(
                                        &m_fqn,
                                        &member.bracket_attrs,
                                        mach,
                                    ));
                                }
                            }
                            CompMemberKind::Macro(_) => {}
                        }
                    }
                    if ports.is_empty() && machines.is_empty() {
                        continue;
                    }
                    let mut pkg = BTreeMap::new();
                    pkg.insert("component".to_owned(), JsonValue::Str(comp_fqn));
                    pkg.insert(
                        "scope".to_owned(),
                        JsonValue::Str(if is_primary { "primary" } else { "neighbor" }.to_owned()),
                    );
                    if let Some(desc) = &entry.description {
                        pkg.insert("description".to_owned(), JsonValue::Str(desc.clone()));
                    }
                    pkg.insert("ports".to_owned(), JsonValue::Array(ports));
                    if !machines.is_empty() {
                        pkg.insert("machines".to_owned(), JsonValue::Array(machines));
                    }
                    packages.push(JsonValue::Object(pkg));
                }
                TopEntryKind::Flow(flow) => {
                    let flow_fqn = format!("{ns}::{}", flow.name);
                    if selection.node_ids.contains(&flow_fqn) {
                        collect_wired_relaxations_from_attrs(
                            expanded,
                            resolved,
                            &flow_fqn,
                            ns,
                            &entry.bracket_attrs,
                            selection,
                            &mut all_relaxations,
                        );
                        flows_json.push(build_flow_json(&flow_fqn, flow, &entry.bracket_attrs));
                    }
                }
                TopEntryKind::Lock(lk) => {
                    let fqn = format!("{ns}::{}", lk.name);
                    if selection.node_ids.contains(&fqn) {
                        let mut m = BTreeMap::new();
                        m.insert("id".to_owned(), JsonValue::Str(fqn));
                        if let Some(rank) = find_named(&entry.bracket_attrs, "rank") {
                            m.insert(
                                "rank".to_owned(),
                                JsonValue::Str(faro_syntax::v02::fmt::render_attr_val(rank)),
                            );
                        }
                        locks_json.push(JsonValue::Object(m));
                    }
                }
                TopEntryKind::Obligation(ob) => {
                    let fqn = format!("{ns}::{}", ob.name);
                    if selection.node_ids.contains(&fqn) {
                        let mut m = BTreeMap::new();
                        m.insert("id".to_owned(), JsonValue::Str(fqn));
                        obligations_json.push(JsonValue::Object(m));
                    }
                }
                TopEntryKind::Invariant(inv) => {
                    let fqn = format!("{ns}::{}", inv.name);
                    if selection.node_ids.contains(&fqn) {
                        let mut m = BTreeMap::new();
                        m.insert("id".to_owned(), JsonValue::Str(fqn));
                        if let InvariantBody::Expr(ex) = &inv.body {
                            m.insert("expr".to_owned(), JsonValue::Str(render_expr(ex)));
                        }
                        invariants_json.push(JsonValue::Object(m));
                    }
                }
                _ => {}
            }
        }
    }

    let package_count = packages.len();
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
    let decision_note = subject
        .proposal_record
        .as_ref()
        .and_then(|rec| rec.decision_note.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or(JsonValue::Null, |s| JsonValue::Str(s.to_owned()));

    let mut root = BTreeMap::new();
    root.insert("schema_version".to_owned(), JsonValue::Number(2.0));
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
    root.insert("caveats".to_owned(), JsonValue::Array(caveats));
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
    if !all_relaxations.is_empty() {
        root.insert(
            "relaxations".to_owned(),
            JsonValue::Array(all_relaxations.into_iter().map(JsonValue::Str).collect()),
        );
    }
    root.insert("packages".to_owned(), JsonValue::Array(packages));
    if !scenarios.is_empty() {
        let sc_arr: Vec<JsonValue> = scenarios
            .iter()
            .map(|s| {
                let mut m = BTreeMap::new();
                m.insert("id".to_owned(), JsonValue::Str(s.id.clone()));
                m.insert("category".to_owned(), JsonValue::Str(s.category.clone()));
                m.insert("target".to_owned(), JsonValue::Str(s.target.clone()));
                m.insert("title".to_owned(), JsonValue::Str(s.title.clone()));
                JsonValue::Object(m)
            })
            .collect();
        root.insert("scenarios".to_owned(), JsonValue::Array(sc_arr));
    }

    BuiltWorkPackages {
        json: JsonValue::Object(root),
        package_count,
    }
}
