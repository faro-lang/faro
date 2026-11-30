//! Compact flow-blueprint serializer for `faro_packet` `format=work_package`.
//!
//! Emits each scoped visible flow's step sequence, `hold_locks` spans, `retry(env, max_attempts)`
//! rules, `on_fail` / `on_env` / propagation routing, and `compensate` steps while respecting
//! `@boundary` and cross-namespace visibility redaction rules.

use std::collections::BTreeMap;

use crate::check::e0_resolve::ResolvedCatalog;
use crate::json::JsonValue;
use crate::query::slice::ScopedSliceSelection;
use crate::syntax::ast::{
    AttrItem, AttrKey, AttrVal, CallArg, CompensateSection, Expr, FlowBody, FlowDecl, Literal,
    SimpleTarget, StepDecl, StepOutcomeClause, StepTarget, TopEntryKind,
};

use super::helpers::{
    exact_i128_json, fmt_simple_expr, is_port_visible, is_symbol_visible, strip_tag_quotes,
};
use super::work_package::CatalogIndex;
use super::work_package_members::render_checked_expr;

/// Builds the top-level deterministic `flows` blueprint array for all scoped visible flows.
pub(super) fn build_flow_blueprints_json(
    idx: &CatalogIndex<'_>,
    selection: &ScopedSliceSelection,
    default_ns: Option<&str>,
) -> Vec<JsonValue> {
    let mut flows_by_fqn: BTreeMap<String, JsonValue> = BTreeMap::new();

    for (ns, cf) in &idx.expanded.files {
        if selection.boundary_namespaces.contains(ns) {
            continue;
        }
        for entry in &cf.file.entries {
            let TopEntryKind::Flow(flow) = &entry.kind else {
                continue;
            };
            let flow_fqn = format!("{ns}::{}", flow.name);
            if !selection.node_ids.contains(&flow_fqn)
                || selection.boundary_only_nodes.contains(&flow_fqn)
            {
                continue;
            }
            if default_ns.is_some_and(|viewer| {
                viewer != ns
                    && !is_symbol_visible(
                        idx.resolved,
                        &flow_fqn,
                        ns,
                        ns,
                        &flow.name,
                        default_ns,
                        selection,
                    )
            }) {
                continue;
            }

            let flow_js = build_single_flow_json(idx, ns, &flow_fqn, flow, selection, default_ns);
            flows_by_fqn.insert(flow_fqn, flow_js);
        }
    }

    flows_by_fqn.into_values().collect()
}

#[allow(clippy::too_many_lines)]
fn build_single_flow_json(
    idx: &CatalogIndex<'_>,
    ns: &str,
    flow_fqn: &str,
    flow: &FlowDecl,
    selection: &ScopedSliceSelection,
    default_ns: Option<&str>,
) -> JsonValue {
    let mut fm = BTreeMap::new();
    fm.insert("id".to_owned(), JsonValue::Str(flow_fqn.to_owned()));

    let target_str = idx.resolved.resolve_port(ns, &flow.target).map_or_else(
        || "[redacted]".to_owned(),
        |ps| {
            if is_port_visible(
                idx.resolved,
                flow_fqn,
                ns,
                &ps.ns,
                &ps.comp,
                &ps.name,
                default_ns,
                selection,
            ) {
                format!("{}::{}.{}", ps.ns, ps.comp, ps.name)
            } else {
                "[redacted]".to_owned()
            }
        },
    );
    fm.insert("target".to_owned(), JsonValue::Str(target_str));

    if let Some(desc) = &flow.description {
        fm.insert("description".to_owned(), JsonValue::Str(desc.clone()));
    }

    if let Some(conc_attrs) = &flow.concurrency {
        let conc_obj = build_concurrency_json(
            idx.resolved,
            ns,
            flow_fqn,
            conc_attrs,
            default_ns,
            selection,
        );
        if !conc_obj.is_empty() {
            fm.insert("concurrency".to_owned(), JsonValue::Object(conc_obj));
        }
    }

    let mut hold_locks_js = Vec::new();
    for span in &flow.hold_locks {
        if let Some((l_ns, l_name)) = idx.resolved.resolve_item(ns, &span.lock) {
            let lk_fqn = format!("{l_ns}::{l_name}");
            if selection.is_ref_visible(flow_fqn, ns, &lk_fqn) {
                let mut lm = BTreeMap::new();
                lm.insert("lock".to_owned(), JsonValue::Str(lk_fqn));
                lm.insert("from".to_owned(), JsonValue::Str(span.from_step.clone()));
                lm.insert("to".to_owned(), JsonValue::Str(span.to_step.clone()));
                hold_locks_js.push(JsonValue::Object(lm));
            }
        }
    }
    if !hold_locks_js.is_empty() {
        fm.insert("hold_locks".to_owned(), JsonValue::Array(hold_locks_js));
    }

    if let Some(enforces) = &flow.enforces {
        let mut enf_js = Vec::new();
        for p in enforces {
            if let Some((i_ns, i_name)) = idx.resolved.resolve_item(ns, p)
                && is_symbol_visible(
                    idx.resolved,
                    flow_fqn,
                    ns,
                    &i_ns,
                    &i_name,
                    default_ns,
                    selection,
                )
            {
                enf_js.push(JsonValue::Str(format!("{i_ns}::{i_name}")));
            }
        }
        if !enf_js.is_empty() {
            fm.insert("enforces".to_owned(), JsonValue::Array(enf_js));
        }
    }

    let mut main_steps = Vec::new();
    let mut comp_steps = Vec::new();
    match &flow.body {
        FlowBody::Explicit(items) => {
            for item in items {
                let s = build_step_json(idx, ns, flow_fqn, &item.step, selection, default_ns);
                if item.is_compensate {
                    comp_steps.push(s);
                } else {
                    main_steps.push(s);
                }
            }
        }
        FlowBody::Sectioned { steps, compensate } => {
            for st in steps {
                main_steps.push(build_step_json(
                    idx, ns, flow_fqn, st, selection, default_ns,
                ));
            }
            if let Some(CompensateSection::Steps(cs)) = compensate {
                for st in cs {
                    comp_steps.push(build_step_json(
                        idx, ns, flow_fqn, st, selection, default_ns,
                    ));
                }
            }
        }
    }

    fm.insert("steps".to_owned(), JsonValue::Array(main_steps));
    if !comp_steps.is_empty() {
        fm.insert("compensate".to_owned(), JsonValue::Array(comp_steps));
    }

    JsonValue::Object(fm)
}

fn build_concurrency_json(
    resolved: &ResolvedCatalog,
    ns: &str,
    flow_fqn: &str,
    attrs: &[AttrItem],
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> BTreeMap<String, JsonValue> {
    let mut cm = BTreeMap::new();
    for attr in attrs {
        let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
        else {
            continue;
        };
        match k.as_str() {
            "partition_key" => {
                if let AttrVal::Expr(e) = value {
                    cm.insert(
                        "partition_key".to_owned(),
                        JsonValue::Str(fmt_simple_expr(e)),
                    );
                }
            }
            "max_actors" => {
                if let AttrVal::Expr(Expr::Literal(Literal::Int(s))) = value
                    && let Ok(v) = s.replace('_', "").parse::<i128>()
                {
                    cm.insert("max_actors".to_owned(), exact_i128_json(v));
                }
            }
            "crash_model" | "liveness" => {
                if let AttrVal::Expr(e) = value {
                    let rendered = match e {
                        Expr::Call { callee, .. } => callee.field_path.path.segments.join("::"),
                        other => fmt_simple_expr(other),
                    };
                    cm.insert(k.clone(), JsonValue::Str(rendered));
                }
            }
            "conflicts" => {
                if let AttrVal::List { items, .. } = value {
                    let mut list = Vec::new();
                    for it in items {
                        if let AttrVal::Expr(Expr::Ref(r)) = it
                            && let Some((c_ns, c_name)) =
                                resolved.resolve_item(ns, &r.field_path.path)
                            && is_symbol_visible(
                                resolved, flow_fqn, ns, &c_ns, &c_name, default_ns, selection,
                            )
                        {
                            list.push(JsonValue::Str(format!("{c_ns}::{c_name}")));
                        }
                    }
                    if !list.is_empty() {
                        cm.insert("conflicts".to_owned(), JsonValue::Array(list));
                    }
                }
            }
            _ => {}
        }
    }
    cm
}

#[allow(clippy::too_many_lines)]
fn build_step_json(
    idx: &CatalogIndex<'_>,
    ns: &str,
    flow_fqn: &str,
    step: &StepDecl,
    selection: &ScopedSliceSelection,
    default_ns: Option<&str>,
) -> JsonValue {
    let mut sm = BTreeMap::new();
    sm.insert("name".to_owned(), JsonValue::Str(step.name.clone()));

    if let Some(bind) = &step.tail.bind {
        sm.insert("bind".to_owned(), JsonValue::Str(bind.clone()));
    }

    let callee_str = idx
        .resolved
        .resolve_port(ns, &step.tail.callee)
        .map_or_else(
            || "[redacted]".to_owned(),
            |ps| {
                if is_port_visible(
                    idx.resolved,
                    flow_fqn,
                    ns,
                    &ps.ns,
                    &ps.comp,
                    &ps.name,
                    default_ns,
                    selection,
                ) {
                    format!("{}::{}.{}", ps.ns, ps.comp, ps.name)
                } else {
                    "[redacted]".to_owned()
                }
            },
        );
    let args_str = render_checked_call_args(
        &step.tail.args,
        idx.resolved,
        flow_fqn,
        ns,
        default_ns,
        selection,
    );
    sm.insert(
        "call".to_owned(),
        JsonValue::Str(format!("{callee_str}({args_str})")),
    );

    if let Some(retry_attrs) = &step.tail.retry {
        let retry_obj = build_retry_json(retry_attrs);
        if !retry_obj.is_empty() {
            sm.insert("retry".to_owned(), JsonValue::Object(retry_obj));
        }
    }

    if let Some(next) = &step.tail.next {
        let next_str =
            render_checked_step_target(next, idx.resolved, flow_fqn, ns, default_ns, selection);
        sm.insert("next".to_owned(), JsonValue::Str(next_str));
    }

    let mut prop_fail = Vec::new();
    let mut prop_env = Vec::new();
    let mut on_fail = BTreeMap::new();
    let mut on_env = BTreeMap::new();
    for clause in &step.tail.outcomes {
        match clause {
            StepOutcomeClause::PropagateFail(tags) => {
                for t in tags {
                    prop_fail.push(JsonValue::Str(strip_tag_quotes(t).to_owned()));
                }
            }
            StepOutcomeClause::PropagateEnv(tags) => {
                for t in tags {
                    prop_env.push(JsonValue::Str(strip_tag_quotes(t).to_owned()));
                }
            }
            StepOutcomeClause::OnFail(arms) => {
                for arm in arms {
                    on_fail.insert(
                        strip_tag_quotes(&arm.tag).to_owned(),
                        JsonValue::Str(render_checked_simple_target(
                            &arm.target,
                            idx.resolved,
                            flow_fqn,
                            ns,
                            default_ns,
                            selection,
                        )),
                    );
                }
            }
            StepOutcomeClause::OnEnv(arms) => {
                for arm in arms {
                    on_env.insert(
                        strip_tag_quotes(&arm.tag).to_owned(),
                        JsonValue::Str(render_checked_simple_target(
                            &arm.target,
                            idx.resolved,
                            flow_fqn,
                            ns,
                            default_ns,
                            selection,
                        )),
                    );
                }
            }
        }
    }

    if !prop_fail.is_empty() {
        sm.insert("propagate_fail".to_owned(), JsonValue::Array(prop_fail));
    }
    if !prop_env.is_empty() {
        sm.insert("propagate_env".to_owned(), JsonValue::Array(prop_env));
    }
    if !on_fail.is_empty() {
        sm.insert("on_fail".to_owned(), JsonValue::Object(on_fail));
    }
    if !on_env.is_empty() {
        sm.insert("on_env".to_owned(), JsonValue::Object(on_env));
    }

    JsonValue::Object(sm)
}

fn build_retry_json(attrs: &[AttrItem]) -> BTreeMap<String, JsonValue> {
    let mut rm = BTreeMap::new();
    for attr in attrs {
        let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
        else {
            continue;
        };
        match k.as_str() {
            "env" => match value {
                AttrVal::List { items, .. } => {
                    let mut tags = Vec::new();
                    for it in items {
                        if let AttrVal::Expr(e) = it {
                            tags.push(JsonValue::Str(
                                strip_tag_quotes(&fmt_simple_expr(e)).to_owned(),
                            ));
                        }
                    }
                    rm.insert("env".to_owned(), JsonValue::Array(tags));
                }
                AttrVal::Expr(e) => {
                    rm.insert(
                        "env".to_owned(),
                        JsonValue::Array(vec![JsonValue::Str(
                            strip_tag_quotes(&fmt_simple_expr(e)).to_owned(),
                        )]),
                    );
                }
                _ => {}
            },
            "max_attempts" => {
                if let AttrVal::Expr(Expr::Literal(Literal::Int(s))) = value
                    && let Ok(v) = s.replace('_', "").parse::<i128>()
                {
                    rm.insert("max_attempts".to_owned(), exact_i128_json(v));
                }
            }
            _ => {}
        }
    }
    rm
}

fn render_checked_call_args(
    args: &[CallArg],
    resolved: &ResolvedCatalog,
    owner_node_id: &str,
    ns: &str,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> String {
    args.iter()
        .map(|arg| {
            let val = render_checked_expr(
                &arg.value,
                resolved,
                owner_node_id,
                ns,
                default_ns,
                selection,
            );
            arg.name
                .as_ref()
                .map_or_else(|| val.clone(), |n| format!("{n}: {val}"))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn render_checked_step_target(
    target: &StepTarget,
    resolved: &ResolvedCatalog,
    owner_node_id: &str,
    ns: &str,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> String {
    match target {
        StepTarget::Simple(s) => {
            render_checked_simple_target(s, resolved, owner_node_id, ns, default_ns, selection)
        }
        StepTarget::Conditional { arms, else_target } => {
            let mut parts: Vec<String> = arms
                .iter()
                .map(|(cond, tgt)| {
                    format!(
                        "when {} => {}",
                        render_checked_expr(
                            cond,
                            resolved,
                            owner_node_id,
                            ns,
                            default_ns,
                            selection
                        ),
                        render_checked_simple_target(
                            tgt,
                            resolved,
                            owner_node_id,
                            ns,
                            default_ns,
                            selection,
                        )
                    )
                })
                .collect();
            parts.push(format!(
                "else => {}",
                render_checked_simple_target(
                    else_target,
                    resolved,
                    owner_node_id,
                    ns,
                    default_ns,
                    selection,
                )
            ));
            parts.join(" | ")
        }
    }
}

fn render_checked_simple_target(
    target: &SimpleTarget,
    resolved: &ResolvedCatalog,
    owner_node_id: &str,
    ns: &str,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> String {
    match target {
        SimpleTarget::Step(name) => name.clone(),
        SimpleTarget::Ok(None) => "ok()".to_owned(),
        SimpleTarget::Ok(Some(e)) => format!(
            "ok({})",
            render_checked_expr(e, resolved, owner_node_id, ns, default_ns, selection)
        ),
        SimpleTarget::Err(tag) => format!("err({})", strip_tag_quotes(tag)),
        SimpleTarget::Env(tag) => format!("env({})", strip_tag_quotes(tag)),
    }
}
