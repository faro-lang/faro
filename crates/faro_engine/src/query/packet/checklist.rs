//! Pre-implementation checklist item builder (`faro_packet` `format=checklist`) for `.faro` v0.2.

use std::collections::BTreeSet;

use faro_syntax::fmt::{render_attr_val, render_field_path};
use faro_syntax::syntax::ast::{AttrItem, AttrKey, AttrVal, CompMemberKind, Expr, TopEntryKind};
use faro_syntax::syntax::ast_flow::{CompensateSection, FlowStepItem};

use crate::catalog::Catalog;
use crate::check::e0_resolve;
use crate::check::e2_interval;
use crate::expand::patterns::find_named;
use crate::query::propose::ProposalRecord;
use crate::query::slice::ScopedSliceSelection;

use super::bindings::PacketBindingView;
use super::helpers::{
    collect_wired_relaxations_from_attrs, fmt_simple_expr, resolved_port_int_guards,
};
use super::{MAX_ITEM_TOKENS, PacketItem, PacketItemKind, PacketScenario, truncate_to_tokens};

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(super) fn build_checklist_items(
    expanded: &Catalog,
    selection: &ScopedSliceSelection,
    proposal: Option<&ProposalRecord>,
    approved: bool,
    stem: &str,
    scenarios: &[PacketScenario],
    honesty_unknowns: &[String],
    trusted_contracts: &[(String, String, String, Vec<String>)],
    smt_no_solver_scoped: bool,
    binding_view: &PacketBindingView,
) -> Vec<PacketItem> {
    let mut raw: Vec<(PacketItemKind, String, Vec<String>, Option<String>)> = Vec::new();
    let find_test_any = |target: &str, cats: &[&str]| -> Option<String> {
        for &cat in cats {
            if let Some(s) = scenarios.iter().find(|s| {
                (s.target == target || s.source_refs.iter().any(|r| r == target))
                    && s.category == cat
            }) {
                return Some(s.id.clone());
            }
        }
        scenarios
            .iter()
            .find(|s| s.target == target)
            .map(|s| s.id.clone())
    };
    let find_test = |target: &str, cat: Option<&str>| -> Option<String> {
        cat.map_or_else(
            || find_test_any(target, &[]),
            |c| find_test_any(target, &[c]),
        )
    };

    let resolved = e0_resolve::resolve_catalog(expanded);
    let type_idx = e2_interval::build_type_index(expanded, &resolved);
    let mut seen_relaxations: BTreeSet<String> = BTreeSet::new();

    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Component(comp) => {
                    for member in &comp.members {
                        let CompMemberKind::Port(port) = &member.kind else {
                            continue;
                        };
                        let port_fqn = format!("{ns}::{}.{}", comp.name, port.name);
                        if !selection.node_ids.contains(&port_fqn) {
                            continue;
                        }
                        collect_wired_relaxations_from_attrs(
                            expanded,
                            &resolved,
                            &port_fqn,
                            ns,
                            &member.bracket_attrs,
                            selection,
                            &mut seen_relaxations,
                        );
                        if let Some(atomic_val) = find_named(&member.bracket_attrs, "atomic") {
                            let atomic_s = render_attr_val(atomic_val);
                            if atomic_s != "none" {
                                raw.push((
                                    PacketItemKind::Txn,
                                    atomic_note(&comp.name, &port.name, &atomic_s),
                                    vec![port_fqn.clone()],
                                    find_test(&port_fqn, Some("crash_window")),
                                ));
                            }
                        }
                        if let Some(idem_val) = find_named(&member.bracket_attrs, "idempotent")
                            .or_else(|| find_named(&member.bracket_attrs, "idempotent_by"))
                        {
                            let key_s = extract_idempotent_key(idem_val);
                            raw.push((
                                PacketItemKind::Idem,
                                idempotent_note(&comp.name, &port.name, &key_s),
                                vec![port_fqn.clone()],
                                find_test_any(&port_fqn, &["stale_stamp", "concurrency_race"]),
                            ));
                        }
                        let (guards, _) = resolved_port_int_guards(&type_idx, ns, port);
                        for (g_name, lo, hi, _) in guards {
                            let lo_s = lo.map_or_else(|| "-inf".to_owned(), |v| v.to_string());
                            let hi_s = hi.map_or_else(|| "+inf".to_owned(), |v| v.to_string());
                            raw.push((
                                PacketItemKind::Guard,
                                format!(
                                    "{}.{}: validate {g_name} in {lo_s}..{hi_s}",
                                    comp.name, port.name
                                ),
                                vec![port_fqn.clone()],
                                find_test(&port_fqn, Some("guard_boundary")),
                            ));
                        }
                        if port.body.as_ref().is_some_and(|b| b.requires.is_some()) {
                            raw.push((
                                PacketItemKind::Guard,
                                format!(
                                    "{}.{}: enforce requires precondition",
                                    comp.name, port.name
                                ),
                                vec![port_fqn.clone()],
                                find_test(&port_fqn, Some("guard_boundary")),
                            ));
                        }
                        if port.body.as_ref().is_some_and(|b| b.ensures.is_some()) {
                            raw.push((
                                PacketItemKind::Guard,
                                format!(
                                    "{}.{}: guarantee ensures postcondition",
                                    comp.name, port.name
                                ),
                                vec![port_fqn.clone()],
                                find_test(&port_fqn, Some("happy_path")),
                            ));
                        }
                    }
                }
                TopEntryKind::Flow(flow) => {
                    let flow_fqn = format!("{ns}::{}", flow.name);
                    if !selection.node_ids.contains(&flow_fqn) {
                        continue;
                    }
                    collect_wired_relaxations_from_attrs(
                        expanded,
                        &resolved,
                        &flow_fqn,
                        ns,
                        &entry.bracket_attrs,
                        selection,
                        &mut seen_relaxations,
                    );
                    if let Some(steps) = &flow.steps {
                        collect_flow_checklist_items(
                            &flow.name,
                            &flow_fqn,
                            &steps.items,
                            &find_test,
                            &mut raw,
                        );
                    }
                    if let Some(CompensateSection::Steps(b)) = &flow.compensate {
                        collect_flow_checklist_items(
                            &flow.name, &flow_fqn, &b.items, &find_test, &mut raw,
                        );
                    }
                }
                _ => {}
            }
        }
    }

    for (port_fqn, machine, outcome, omitted) in trusted_contracts {
        raw.push((
            PacketItemKind::Guard,
            format!(
                "{port_fqn}: never return {outcome} when {machine} in [{}]",
                omitted.join(",")
            ),
            vec![port_fqn.clone(), machine.clone()],
            find_test(port_fqn, Some("trusted_contract")),
        ));
    }

    for rel_fqn in seen_relaxations {
        raw.push((
            PacketItemKind::Asm,
            format!("relaxation assumed: {rel_fqn}"),
            vec![rel_fqn],
            None,
        ));
    }

    if let Some(rec) = proposal {
        if let Some(note) = rec.decision_note.as_deref().map(str::trim)
            && !note.is_empty()
        {
            raw.push((
                PacketItemKind::Asm,
                format!("operator note: {note}"),
                vec![format!("proposal:{}", rec.id)],
                None,
            ));
        }
        for op in &rec.ops {
            if let Some(target) = op.trim().strip_prefix("del ") {
                raw.push((
                    PacketItemKind::No,
                    format!("removed: {}", target.trim()),
                    vec![format!("proposal:{}", rec.id)],
                    None,
                ));
            }
        }
    }

    if !approved {
        raw.push((
            PacketItemKind::Unk,
            "DRAFT: unapproved proposal; do not treat as authoritative".to_owned(),
            Vec::new(),
            None,
        ));
    }
    if smt_no_solver_scoped {
        raw.push((
            PacketItemKind::Unk,
            "E2b SMT solver (z3) unavailable; realizability checks skipped".to_owned(),
            Vec::new(),
            None,
        ));
    }
    for u in honesty_unknowns {
        raw.push((PacketItemKind::Unk, u.clone(), Vec::new(), None));
    }
    if !scenarios.is_empty() {
        raw.push((
            PacketItemKind::Test,
            format!(
                "verify {} scenario(s) (.faro/out/{stem}.scenarios.json)",
                scenarios.len()
            ),
            Vec::new(),
            scenarios.first().map(|s| s.id.clone()),
        ));
    }

    raw.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    raw.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);

    raw.into_iter()
        .enumerate()
        .map(|(i, (kind, text, src, test))| {
            let anchor = binding_view.anchor_for_src(&src);
            PacketItem {
                id: format!("K{}", i + 1),
                kind,
                text: truncate_to_tokens(&text, MAX_ITEM_TOKENS),
                src,
                anchor,
                test,
            }
        })
        .collect()
}

fn collect_flow_checklist_items(
    flow_name: &str,
    flow_fqn: &str,
    items: &[FlowStepItem],
    find_test: &impl Fn(&str, Option<&str>) -> Option<String>,
    raw: &mut Vec<(PacketItemKind, String, Vec<String>, Option<String>)>,
) {
    for it in items {
        match it {
            FlowStepItem::Transaction(b) => {
                let target = render_field_path(&b.target);
                raw.push((
                    PacketItemKind::Txn,
                    format!("{flow_name}: wrap steps in transaction({target})"),
                    vec![flow_fqn.to_owned()],
                    find_test(flow_fqn, Some("crash_window")),
                ));
                collect_flow_checklist_items(flow_name, flow_fqn, &b.items, find_test, raw);
            }
            FlowStepItem::Lock(b) => {
                let target = render_field_path(&b.target);
                raw.push((
                    PacketItemKind::Lock,
                    format!("{flow_name}: hold scoped lock({target}) across block"),
                    vec![flow_fqn.to_owned()],
                    find_test(flow_fqn, Some("concurrency_race")),
                ));
                collect_flow_checklist_items(flow_name, flow_fqn, &b.items, find_test, raw);
            }
            FlowStepItem::Step(s) => {
                let callee = render_field_path(&s.callee);
                raw.push((
                    PacketItemKind::Call,
                    format!("{flow_name}.{}: invoke {callee}", s.name),
                    vec![flow_fqn.to_owned()],
                    find_test(flow_fqn, Some("happy_path")),
                ));
                if let Some(catch) = &s.catch
                    && !catch.arms.is_empty()
                {
                    let tags: Vec<String> = catch
                        .arms
                        .iter()
                        .flat_map(|a| a.tags.iter().cloned())
                        .collect();
                    raw.push((
                        PacketItemKind::Branch,
                        format!("{flow_name}.{}: handle catch [{}]", s.name, tags.join(", ")),
                        vec![flow_fqn.to_owned()],
                        find_test(flow_fqn, Some("fail_branch")),
                    ));
                }
            }
        }
    }
}

fn extract_idempotent_key(val: &AttrVal) -> String {
    if let AttrVal::Expr(Expr::Call { args, .. }) = val {
        for a in args {
            if let AttrItem::Named {
                key: AttrKey::Word(k),
                value,
            } = a
                && k == "key"
            {
                return match value {
                    AttrVal::Expr(e) => fmt_simple_expr(e),
                    other => render_attr_val(other),
                };
            }
        }
    }
    let rendered = render_attr_val(val);
    if rendered.is_empty() {
        "idem_key".to_owned()
    } else {
        rendered
    }
}

/// Checklist text for checked atomicity.
pub fn atomic_note(component: &str, port: &str, mode: &str) -> String {
    format!("{component}.{port}: execute atomically via {mode}")
}

/// Checklist text for checked idempotency keys.
pub fn idempotent_note(component: &str, port: &str, keys: &str) -> String {
    format!("{component}.{port}: enforce idempotency key ({keys})")
}
