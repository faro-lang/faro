//! Pre-implementation checklist item builder (`faro_packet` format=checklist).

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::{self};
use crate::check::e2_interval;
use crate::query::propose::ProposalRecord;
use crate::query::slice::ScopedSliceSelection;
use crate::syntax::ast::{
    AssumesSpec, AtomicSpec, AttrItem, AttrKey, AttrVal, CompMemberKind, CompensateSection, Effect,
    FlowBody, MachineKind, MachineMember, PortBodyItem, PortClause, SchemaMember, StepDecl,
    StepOutcomeClause, TopEntryKind, TransitionKind,
};

use super::helpers::{
    collect_wired_assumptions_from_attrs, collect_wired_assumptions_from_wildcard, fmt_simple_expr,
    insert_scoped_assumption, is_datastore_visible, render_resolved_symbol,
    resolved_port_int_guards,
};
use super::{MAX_ITEM_TOKENS, PacketItem, PacketItemKind, PacketScenario, truncate_to_tokens};

#[allow(clippy::too_many_lines)]
#[allow(clippy::too_many_arguments)]
pub(super) fn build_checklist_items(
    expanded: &Catalog,
    selection: &ScopedSliceSelection,
    default_ns: Option<&str>,
    proposal: Option<&ProposalRecord>,
    approved: bool,
    stem: &str,
    scenarios: &[PacketScenario],
    honesty_unknowns: &[String],
    trusted_contracts: &[(String, String, String, Vec<String>)],
    smt_no_solver_scoped: bool,
) -> Vec<PacketItem> {
    let mut raw: Vec<(PacketItemKind, String, Vec<String>, Option<String>)> = Vec::new();
    let find_test = |target: &str, cat: Option<&str>| -> Option<String> {
        scenarios
            .iter()
            .find(|s| {
                (s.target == target || s.source_refs.iter().any(|r| r == target))
                    && cat.is_none_or(|c| s.category == c)
            })
            .or_else(|| scenarios.iter().find(|s| s.target == target))
            .map(|s| s.id.clone())
    };

    let resolved = e0_resolve::resolve_catalog(expanded);
    let type_idx = e2_interval::build_type_index(expanded, &resolved);
    let mut seen_assumptions: BTreeSet<String> = BTreeSet::new();
    let mut scoped_datastores: BTreeSet<(String, String, String)> = BTreeSet::new();
    let mut datastore_decls: BTreeMap<String, (&str, &[AttrItem])> = BTreeMap::new();

    let record_datastore_ref =
        |from_node_id: &str,
         ns: &str,
         ds_path: &crate::syntax::ast::Path,
         out: &mut BTreeSet<(String, String, String)>| {
            if let Some((d_ns, d_name)) = resolved.resolve_item(ns, ds_path) {
                out.insert((
                    from_node_id.to_owned(),
                    ns.to_owned(),
                    format!("{d_ns}::{d_name}"),
                ));
            }
        };

    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Component(comp) => {
                    for member in &comp.members {
                        match &member.kind {
                            CompMemberKind::Machine(machine) => {
                                let mach_fqn = format!("{ns}::{}", machine.name);
                                if !selection.node_ids.contains(&mach_fqn) {
                                    continue;
                                }
                                if let MachineKind::Inline { members, .. } = &machine.kind {
                                    for mm in members {
                                        if let MachineMember::Transition(tr) = mm
                                            && let TransitionKind::Normal {
                                                inhibited_under, ..
                                            } = &tr.kind
                                        {
                                            for p in inhibited_under {
                                                insert_scoped_assumption(
                                                    &resolved,
                                                    &mach_fqn,
                                                    ns,
                                                    p,
                                                    selection,
                                                    &mut seen_assumptions,
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                            CompMemberKind::Port(port) => {
                                let port_fqn = format!("{ns}::{}.{}", comp.name, port.name);
                                if !selection.node_ids.contains(&port_fqn) {
                                    continue;
                                }
                                let port_boundary_only =
                                    selection.boundary_only_nodes.contains(&port_fqn);
                                let mut is_txn = false;
                                let mut atomic_label = String::new();
                                let mut idem_keys: Vec<String> = Vec::new();
                                let mut has_guarded_fail = false;
                                for clause in &port.tail.clauses {
                                    match clause {
                                        PortClause::Atomic(AtomicSpec::DbTxn(ds)) => {
                                            is_txn = true;
                                            let resolved_ds = resolved.resolve_item(ns, ds);
                                            let ds_label =
                                                resolved_ds.as_ref().and_then(|(d_ns, d_name)| {
                                                    is_datastore_visible(
                                                        expanded,
                                                        port_boundary_only,
                                                        ns,
                                                        d_ns,
                                                        d_name,
                                                        default_ns,
                                                        &selection.boundary_namespaces,
                                                    )
                                                    .then(|| {
                                                        render_resolved_symbol(
                                                            &port_fqn, ns, d_ns, d_name, ds,
                                                            default_ns, selection,
                                                        )
                                                    })
                                                });
                                            atomic_label = ds_label.map_or_else(
                                                || "db_txn".to_owned(),
                                                |lbl| format!("db_txn({lbl})"),
                                            );
                                            record_datastore_ref(
                                                &port_fqn,
                                                ns,
                                                ds,
                                                &mut scoped_datastores,
                                            );
                                        }
                                        PortClause::Atomic(AtomicSpec::Lock(p)) => {
                                            if let Some((l_ns, l_name)) =
                                                resolved.resolve_item(ns, p)
                                            {
                                                let lock_fqn = format!("{l_ns}::{l_name}");
                                                if selection
                                                    .is_ref_visible(&port_fqn, ns, &lock_fqn)
                                                {
                                                    let lock_label = render_resolved_symbol(
                                                        &port_fqn, ns, &l_ns, &l_name, p,
                                                        default_ns, selection,
                                                    );
                                                    raw.push((
                                                        PacketItemKind::Lock,
                                                        format!(
                                                            "{}.{}: acquire lock {lock_label} atomically",
                                                            comp.name, port.name
                                                        ),
                                                        vec![port_fqn.clone()],
                                                        find_test(
                                                            &port_fqn,
                                                            Some("concurrency_race"),
                                                        ),
                                                    ));
                                                }
                                            }
                                        }
                                        PortClause::Effects(effs) => {
                                            for eff in effs {
                                                match eff {
                                                    Effect::External(ds) => {
                                                        record_datastore_ref(
                                                            &port_fqn,
                                                            ns,
                                                            ds,
                                                            &mut scoped_datastores,
                                                        );
                                                    }
                                                    Effect::Acquires(p) | Effect::Releases(p) => {
                                                        if let Some((l_ns, l_name)) =
                                                            resolved.resolve_item(ns, p)
                                                        {
                                                            let lock_fqn =
                                                                format!("{l_ns}::{l_name}");
                                                            if selection.is_ref_visible(
                                                                &port_fqn, ns, &lock_fqn,
                                                            ) {
                                                                let verb = if matches!(
                                                                    eff,
                                                                    Effect::Acquires(_)
                                                                ) {
                                                                    "acquire"
                                                                } else {
                                                                    "release"
                                                                };
                                                                let lock_label =
                                                                    render_resolved_symbol(
                                                                        &port_fqn, ns, &l_ns,
                                                                        &l_name, p, default_ns,
                                                                        selection,
                                                                    );
                                                                raw.push((
                                                                    PacketItemKind::Lock,
                                                                    format!(
                                                                        "{}.{}: {verb} lock {lock_label}",
                                                                        comp.name, port.name
                                                                    ),
                                                                    vec![port_fqn.clone()],
                                                                    find_test(
                                                                        &port_fqn,
                                                                        Some("concurrency_race"),
                                                                    ),
                                                                ));
                                                            }
                                                        }
                                                    }
                                                    _ => {}
                                                }
                                            }
                                        }
                                        PortClause::Atomic(AtomicSpec::SingleWriter(p)) => {
                                            is_txn = true;
                                            let resolved_sw = resolved.resolve_item(ns, p);
                                            if let Some((s_ns, s_name)) = &resolved_sw
                                                && let Some(ds_fqn) = resolved
                                                    .schema_datastores
                                                    .get(s_ns)
                                                    .and_then(|m| m.get(s_name))
                                            {
                                                scoped_datastores.insert((
                                                    port_fqn.clone(),
                                                    ns.to_owned(),
                                                    ds_fqn.clone(),
                                                ));
                                            }
                                            let sw_label =
                                                resolved_sw.as_ref().and_then(|(s_ns, s_name)| {
                                                    selection
                                                        .is_ref_visible(
                                                            &port_fqn,
                                                            ns,
                                                            &format!("{s_ns}::{s_name}"),
                                                        )
                                                        .then(|| {
                                                            render_resolved_symbol(
                                                                &port_fqn, ns, s_ns, s_name, p,
                                                                default_ns, selection,
                                                            )
                                                        })
                                                });
                                            atomic_label = sw_label.map_or_else(
                                                || "single_writer".to_owned(),
                                                |lbl| format!("single_writer({lbl})"),
                                            );
                                        }
                                        PortClause::Idempotent(attrs) => {
                                            collect_wired_assumptions_from_attrs(
                                                expanded,
                                                &resolved,
                                                &port_fqn,
                                                ns,
                                                attrs,
                                                selection,
                                                &mut seen_assumptions,
                                            );
                                            for attr in attrs {
                                                if let AttrItem::Named {
                                                    key: AttrKey::Word(k),
                                                    value,
                                                } = attr
                                                    && k == "key"
                                                {
                                                    match value {
                                                        AttrVal::List { items, .. } => {
                                                            for it in items {
                                                                if let AttrVal::Expr(e) = it {
                                                                    idem_keys
                                                                        .push(fmt_simple_expr(e));
                                                                }
                                                            }
                                                        }
                                                        AttrVal::Expr(e) => {
                                                            idem_keys.push(fmt_simple_expr(e));
                                                        }
                                                        _ => {}
                                                    }
                                                }
                                            }
                                            if idem_keys.is_empty() {
                                                idem_keys.push("idem_key".to_owned());
                                            }
                                        }
                                        PortClause::Fails(fs)
                                            if fs.iter().any(|f| f.guard.is_some()) =>
                                        {
                                            has_guarded_fail = true;
                                        }
                                        _ => {}
                                    }
                                }
                                if is_txn {
                                    let test = find_test(&port_fqn, None);
                                    raw.push((
                                        PacketItemKind::Txn,
                                        format!(
                                            "{}.{}: execute atomically via {atomic_label}",
                                            comp.name, port.name
                                        ),
                                        vec![port_fqn.clone()],
                                        test,
                                    ));
                                }
                                if !idem_keys.is_empty() {
                                    let test = find_test(&port_fqn, Some("concurrency_race"));
                                    raw.push((
                                        PacketItemKind::Idem,
                                        format!(
                                            "{}.{}: enforce idempotency on key [{}]",
                                            comp.name,
                                            port.name,
                                            idem_keys.join(",")
                                        ),
                                        vec![port_fqn.clone()],
                                        test,
                                    ));
                                }
                                let mut has_guard = has_guarded_fail;
                                let (guards, _) = resolved_port_int_guards(&type_idx, ns, port);
                                for (name, lo_opt, hi_opt, is_opt) in guards {
                                    let lo =
                                        lo_opt.map_or_else(|| "-inf".to_owned(), |v| v.to_string());
                                    let hi =
                                        hi_opt.map_or_else(|| "+inf".to_owned(), |v| v.to_string());
                                    let test = find_test(&port_fqn, Some("guard_boundary"));
                                    let guard_desc = if is_opt {
                                        format!(
                                            "{}.{}: validate {name} (allow None or {lo}..{hi})",
                                            comp.name, port.name
                                        )
                                    } else {
                                        format!(
                                            "{}.{}: validate {name} in {lo}..{hi}",
                                            comp.name, port.name
                                        )
                                    };
                                    raw.push((
                                        PacketItemKind::Guard,
                                        guard_desc,
                                        vec![port_fqn.clone()],
                                        test,
                                    ));
                                }
                                if let Some(items) = &port.tail.body {
                                    for item in items {
                                        match item {
                                            PortBodyItem::Requires(_) | PortBodyItem::OkWhen(_) => {
                                                has_guard = true;
                                            }
                                            PortBodyItem::Assumes(AssumesSpec::List(paths)) => {
                                                for p in paths {
                                                    insert_scoped_assumption(
                                                        &resolved,
                                                        &port_fqn,
                                                        ns,
                                                        p,
                                                        selection,
                                                        &mut seen_assumptions,
                                                    );
                                                }
                                            }
                                            PortBodyItem::Assumes(AssumesSpec::Wildcard(ws)) => {
                                                collect_wired_assumptions_from_wildcard(
                                                    expanded,
                                                    &resolved,
                                                    &port_fqn,
                                                    ns,
                                                    ws,
                                                    selection,
                                                    &mut seen_assumptions,
                                                );
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                                if has_guard {
                                    let test = find_test(&port_fqn, Some("guard_boundary"));
                                    raw.push((
                                        PacketItemKind::Guard,
                                        format!(
                                            "{}.{}: enforce requires/ok_when and guarded fails",
                                            comp.name, port.name
                                        ),
                                        vec![port_fqn.clone()],
                                        test,
                                    ));
                                }
                            }
                            CompMemberKind::Macro(_) => {}
                        }
                    }
                }
                TopEntryKind::Schema(schema) => {
                    let schema_fqn = format!("{ns}::{}", schema.name);
                    if !selection.node_ids.contains(&schema_fqn) {
                        continue;
                    }
                    if let Some(ds) = &schema.datastore {
                        record_datastore_ref(&schema_fqn, ns, ds, &mut scoped_datastores);
                    }
                    for m in &schema.members {
                        if let SchemaMember::Column(col) = m {
                            let info = type_idx.resolve_type_expr(ns, &col.ty, 0);
                            if !e2_interval::type_info_has_int_overflow(&info)
                                && let Some(iv) = info.int_range
                                && (iv.lo.is_some() || iv.hi.is_some())
                            {
                                let (lo_opt, hi_opt) = (iv.lo, iv.hi);
                                let is_opt = info.optional;
                                let lo =
                                    lo_opt.map_or_else(|| "-inf".to_owned(), |v| v.to_string());
                                let hi =
                                    hi_opt.map_or_else(|| "+inf".to_owned(), |v| v.to_string());
                                let col_fqn = format!("{schema_fqn}.{}", col.name);
                                let test = find_test(&col_fqn, Some("guard_boundary"));
                                let col_desc = if is_opt {
                                    format!(
                                        "{}.{}: constrain column (allow None or {lo}..{hi})",
                                        schema.name, col.name
                                    )
                                } else {
                                    format!(
                                        "{}.{}: constrain column to {lo}..{hi}",
                                        schema.name, col.name
                                    )
                                };
                                raw.push((
                                    PacketItemKind::Guard,
                                    col_desc,
                                    vec![schema_fqn.clone()],
                                    test,
                                ));
                            }
                        }
                    }
                }
                TopEntryKind::Datastore(ds) => {
                    datastore_decls.insert(format!("{ns}::{}", ds.name), (ns.as_str(), &ds.attrs));
                }
                TopEntryKind::Source(src) => {
                    let src_fqn = format!("{ns}::{}", src.name);
                    if selection.node_ids.contains(&src_fqn) {
                        collect_wired_assumptions_from_attrs(
                            expanded,
                            &resolved,
                            &src_fqn,
                            ns,
                            &src.attrs,
                            selection,
                            &mut seen_assumptions,
                        );
                    }
                }
                TopEntryKind::Flow(flow) => {
                    let flow_fqn = format!("{ns}::{}", flow.name);
                    if !selection.node_ids.contains(&flow_fqn) {
                        continue;
                    }
                    collect_wired_assumptions_from_attrs(
                        expanded,
                        &resolved,
                        &flow_fqn,
                        ns,
                        &flow.attrs,
                        selection,
                        &mut seen_assumptions,
                    );
                    if let Some(conc) = &flow.concurrency {
                        collect_wired_assumptions_from_attrs(
                            expanded,
                            &resolved,
                            &flow_fqn,
                            ns,
                            conc,
                            selection,
                            &mut seen_assumptions,
                        );
                    }
                    for span in &flow.hold_locks {
                        let Some((l_ns, l_name)) = resolved.resolve_item(ns, &span.lock) else {
                            continue;
                        };
                        if !selection.is_ref_visible(&flow_fqn, ns, &format!("{l_ns}::{l_name}")) {
                            continue;
                        }
                        let lock_label = render_resolved_symbol(
                            &flow_fqn, ns, &l_ns, &l_name, &span.lock, default_ns, selection,
                        );
                        raw.push((
                            PacketItemKind::Lock,
                            format!(
                                "{}: hold {lock_label} from {} to {}; never across external I/O",
                                flow.name, span.from_step, span.to_step
                            ),
                            vec![flow_fqn.clone()],
                            find_test(&flow_fqn, Some("concurrency_race")),
                        ));
                    }
                    let all_steps: Vec<&StepDecl> = match &flow.body {
                        FlowBody::Explicit(items) => items.iter().map(|i| &i.step).collect(),
                        FlowBody::Sectioned { steps, compensate } => {
                            let mut v: Vec<&StepDecl> = steps.iter().collect();
                            if let Some(CompensateSection::Steps(cs)) = compensate {
                                v.extend(cs.iter());
                            }
                            v
                        }
                    };
                    for step in all_steps {
                        let has_env = step.tail.outcomes.iter().any(|c| {
                            matches!(
                                c,
                                StepOutcomeClause::OnEnv(_) | StepOutcomeClause::PropagateEnv(_)
                            )
                        });
                        let has_fail = step.tail.outcomes.iter().any(|c| {
                            matches!(
                                c,
                                StepOutcomeClause::OnFail(_) | StepOutcomeClause::PropagateFail(_)
                            )
                        });
                        if has_env || has_fail {
                            let cat = if has_env {
                                "env_recovery"
                            } else {
                                "fail_branch"
                            };
                            raw.push((
                                PacketItemKind::Branch,
                                format!(
                                    "{}.{}: route fail/env branches and cleanup paths explicitly",
                                    flow.name, step.name
                                ),
                                vec![flow_fqn.clone()],
                                find_test(&flow_fqn, Some(cat)),
                            ));
                        }
                        let callee_visible = resolved
                            .resolve_port(ns, &step.tail.callee)
                            .is_some_and(|ps| {
                                selection.is_ref_visible(
                                    &flow_fqn,
                                    ns,
                                    &format!("{}::{}.{}", ps.ns, ps.comp, ps.name),
                                )
                            });
                        if callee_visible && !step.tail.args.is_empty() {
                            let arg_names: Vec<&str> = step
                                .tail
                                .args
                                .iter()
                                .filter_map(|a| a.name.as_deref())
                                .collect();
                            if !arg_names.is_empty() {
                                raw.push((
                                    PacketItemKind::Call,
                                    format!(
                                        "{}.{}: pass mapped args [{}]",
                                        flow.name,
                                        step.name,
                                        arg_names.join(",")
                                    ),
                                    vec![flow_fqn.clone()],
                                    find_test(&flow_fqn, Some("happy_path")),
                                ));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    for (from_node_id, from_ns, ds_fqn) in &scoped_datastores {
        if let Some((ds_ns, attrs)) = datastore_decls.get(ds_fqn) {
            let mut ds_asms = BTreeSet::new();
            collect_wired_assumptions_from_attrs(
                expanded,
                &resolved,
                from_node_id,
                ds_ns,
                attrs,
                selection,
                &mut ds_asms,
            );
            for asm in ds_asms {
                if selection.is_ref_visible(from_node_id, from_ns, &asm) {
                    seen_assumptions.insert(asm);
                }
            }
        }
    }

    for asm in seen_assumptions {
        raw.push((
            PacketItemKind::Asm,
            format!("uphold wired assumption {asm}"),
            vec![asm],
            None,
        ));
    }

    if let Some(rec) = proposal {
        if let Some(note) = &rec.decision_note
            && !note.trim().is_empty()
        {
            raw.push((
                PacketItemKind::Asm,
                format!("operator note: {}", note.trim()),
                vec![rec.id.clone()],
                None,
            ));
        }
        for op in &rec.ops {
            if let Some(rest) = op.trim().strip_prefix("del ") {
                raw.push((
                    PacketItemKind::No,
                    format!("do not execute removed construct {}", rest.trim()),
                    vec![rec.id.clone()],
                    None,
                ));
            }
        }
    }

    for (port_fqn, machine, outcome, omitted) in trusted_contracts {
        raw.push((
            PacketItemKind::No,
            format!(
                "{port_fqn}: never return {outcome} in {machine}[{}]",
                omitted.join(",")
            ),
            vec![port_fqn.clone()],
            find_test(port_fqn, Some("trusted_contract")),
        ));
    }

    let preview_ids: Vec<&str> = scenarios.iter().take(4).map(|s| s.id.as_str()).collect();
    let test_text = if scenarios.is_empty() {
        format!("0 scenarios; run format=scenarios to write .faro/out/{stem}.scenarios.json")
    } else {
        format!(
            "{} scenarios ({}); run format=scenarios to write .faro/out/{stem}.scenarios.json",
            scenarios.len(),
            preview_ids.join(",")
        )
    };
    raw.push((
        PacketItemKind::Test,
        test_text,
        vec![format!(".faro/out/{stem}.scenarios.json")],
        scenarios.first().map(|s| s.id.clone()),
    ));

    for unk in &selection.unknowns {
        raw.push((PacketItemKind::Unk, unk.clone(), Vec::new(), None));
    }
    for unk in honesty_unknowns {
        raw.push((PacketItemKind::Unk, unk.clone(), Vec::new(), None));
    }
    if smt_no_solver_scoped {
        raw.push((
            PacketItemKind::Unk,
            "E2b SMT solver (z3) unavailable; realizability checks skipped".to_owned(),
            Vec::new(),
            None,
        ));
    }
    raw.push((
        PacketItemKind::Unk,
        "partitions=1: cross-partition races out of scope in v0.1".to_owned(),
        Vec::new(),
        None,
    ));

    // Deterministic sort & dedup before assigning K1..Kn.
    raw.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    raw.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);

    raw.into_iter()
        .enumerate()
        .map(|(idx, (kind, text, src, test))| {
            let prefixed = if approved {
                text
            } else {
                format!("DRAFT {text}")
            };
            let capped = truncate_to_tokens(&prefixed, MAX_ITEM_TOKENS);
            PacketItem {
                id: format!("K{}", idx + 1),
                kind,
                text: capped,
                src,
                anchor: "unbound".to_owned(),
                test,
            }
        })
        .collect()
}
