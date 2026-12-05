//! Port, machine, and flow JSON builders for `v0.2` `faro_packet` `format=work_package`
//! (pre-split from `work_package.rs` to stay `<= 800` LOC).

use std::collections::BTreeMap;

use faro_syntax::v02::ast::{AttrItem, MachineDecl, MachineMember, MachineTail, PortDecl};
use faro_syntax::v02::ast_flow::{
    CatchAction, CompensateSection, FlowDecl, FlowStepItem, StepDecl, StepTransfer,
};
use faro_syntax::v02::fmt::{
    render_attr_item, render_attr_val, render_expr, render_field_path, render_obl_mod,
    render_terminal_transfer, render_transition, render_type_expr,
};

use crate::json::JsonValue;
use crate::v02::check::e2_interval;
use crate::v02::expand::patterns::find_named;

use super::helpers::{exact_i128_json, resolved_port_int_guards};

pub(super) fn build_port_json(
    type_idx: &e2_interval::TypeIndex<'_>,
    ns: &str,
    port_fqn: &str,
    attrs: &[AttrItem],
    port: &PortDecl,
    description: Option<&str>,
) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("id".to_owned(), JsonValue::Str(port_fqn.to_owned()));
    obj.insert("name".to_owned(), JsonValue::Str(port.name.clone()));
    if let Some(desc) = description {
        obj.insert("description".to_owned(), JsonValue::Str(desc.to_owned()));
    }
    let params: Vec<JsonValue> = port
        .params
        .iter()
        .map(|p| {
            let mut m = BTreeMap::new();
            m.insert("name".to_owned(), JsonValue::Str(p.name.clone()));
            if let Some(ty) = &p.ty {
                m.insert("type".to_owned(), JsonValue::Str(render_type_expr(ty)));
            }
            JsonValue::Object(m)
        })
        .collect();
    obj.insert("params".to_owned(), JsonValue::Array(params));

    if let Some(body) = &port.body {
        if let Some(req) = &body.requires {
            obj.insert("requires".to_owned(), JsonValue::Str(render_expr(req)));
        }
        if let Some(ret) = &body.returns {
            if let Some(ok) = &ret.ok {
                obj.insert("ok".to_owned(), JsonValue::Str(render_type_expr(&ok.ty)));
                if let Some(g) = &ok.guard {
                    obj.insert("ok_when".to_owned(), JsonValue::Str(render_expr(g)));
                }
                if !ok.obl_mods.is_empty() {
                    obj.insert(
                        "ok_obligations".to_owned(),
                        JsonValue::Array(
                            ok.obl_mods
                                .iter()
                                .map(|o| JsonValue::Str(render_obl_mod(o)))
                                .collect(),
                        ),
                    );
                }
            }
            if let Some(le) = &ret.logic_err {
                obj.insert(
                    "logic_err".to_owned(),
                    JsonValue::Array(le.iter().map(|o| JsonValue::Str(o.tag.clone())).collect()),
                );
            }
            if let Some(ee) = &ret.env_err {
                obj.insert(
                    "env_err".to_owned(),
                    JsonValue::Array(ee.iter().map(|o| JsonValue::Str(o.tag.clone())).collect()),
                );
            }
        }
        if let Some(ens) = &body.ensures {
            obj.insert("ensures".to_owned(), JsonValue::Str(render_expr(ens)));
        }
    }

    if let Some(atomic) = find_named(attrs, "atomic") {
        obj.insert("atomic".to_owned(), JsonValue::Str(render_attr_val(atomic)));
    }
    if let Some(effects) = find_named(attrs, "effects") {
        obj.insert(
            "effects".to_owned(),
            JsonValue::Str(render_attr_val(effects)),
        );
    }
    if let Some(writes) = find_named(attrs, "writes") {
        obj.insert("writes".to_owned(), JsonValue::Str(render_attr_val(writes)));
    }

    let (guards, _) = resolved_port_int_guards(type_idx, ns, port);
    if !guards.is_empty() {
        let g_arr: Vec<JsonValue> = guards
            .into_iter()
            .map(|(name, lo, hi, opt)| {
                let mut m = BTreeMap::new();
                m.insert("param".to_owned(), JsonValue::Str(name));
                m.insert("lo".to_owned(), lo.map_or(JsonValue::Null, exact_i128_json));
                m.insert("hi".to_owned(), hi.map_or(JsonValue::Null, exact_i128_json));
                m.insert("optional".to_owned(), JsonValue::Bool(opt));
                JsonValue::Object(m)
            })
            .collect();
        obj.insert("int_guards".to_owned(), JsonValue::Array(g_arr));
    }

    JsonValue::Object(obj)
}

pub(super) fn build_machine_json(
    mach_fqn: &str,
    attrs: &[AttrItem],
    mach: &MachineDecl,
) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("id".to_owned(), JsonValue::Str(mach_fqn.to_owned()));
    obj.insert("name".to_owned(), JsonValue::Str(mach.name.clone()));
    if let Some(init) = find_named(attrs, "initial") {
        obj.insert("initial".to_owned(), JsonValue::Str(render_attr_val(init)));
    }
    if let MachineTail::Inline { members, .. } = &mach.tail {
        let mut transitions = Vec::new();
        let mut counters = Vec::new();
        for mm in members {
            match mm {
                MachineMember::Transition(tr) => {
                    transitions.push(JsonValue::Str(render_transition(tr)));
                }
                MachineMember::Counter(c) => {
                    counters.push(JsonValue::Str(format!(
                        "{}: {}",
                        c.name,
                        render_type_expr(&c.ty)
                    )));
                }
            }
        }
        obj.insert("transitions".to_owned(), JsonValue::Array(transitions));
        if !counters.is_empty() {
            obj.insert("counters".to_owned(), JsonValue::Array(counters));
        }
    }
    JsonValue::Object(obj)
}

pub(super) fn build_flow_json(flow_fqn: &str, flow: &FlowDecl, attrs: &[AttrItem]) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("id".to_owned(), JsonValue::Str(flow_fqn.to_owned()));
    obj.insert(
        "target".to_owned(),
        JsonValue::Str(render_field_path(&flow.target)),
    );
    let mut blocks = Vec::new();
    let mut steps = Vec::new();
    if let Some(sb) = &flow.steps {
        flatten_flow_items(&sb.items, &mut steps, &mut blocks);
    }
    obj.insert("steps".to_owned(), JsonValue::Array(steps));
    if !blocks.is_empty() {
        obj.insert("block_groups".to_owned(), JsonValue::Array(blocks));
    }
    if let Some(CompensateSection::Steps(cb)) = &flow.compensate {
        let mut comp_steps = Vec::new();
        let mut comp_blocks = Vec::new();
        flatten_flow_items(&cb.items, &mut comp_steps, &mut comp_blocks);
        obj.insert("compensate".to_owned(), JsonValue::Array(comp_steps));
    }
    if !attrs.is_empty() {
        obj.insert(
            "attrs".to_owned(),
            JsonValue::Array(
                attrs
                    .iter()
                    .map(|a| JsonValue::Str(render_attr_item(a)))
                    .collect(),
            ),
        );
    }
    JsonValue::Object(obj)
}

fn flatten_flow_items(
    items: &[FlowStepItem],
    steps: &mut Vec<JsonValue>,
    blocks: &mut Vec<JsonValue>,
) {
    for it in items {
        match it {
            FlowStepItem::Step(s) => steps.push(step_to_json(s)),
            FlowStepItem::Transaction(b) => {
                let mut m = BTreeMap::new();
                m.insert("kind".to_owned(), JsonValue::Str("transaction".to_owned()));
                if let Some(lbl) = &b.label {
                    m.insert("id".to_owned(), JsonValue::Str(lbl.clone()));
                }
                m.insert(
                    "target".to_owned(),
                    JsonValue::Str(render_field_path(&b.target)),
                );
                let mut inner_names = Vec::new();
                collect_step_names(&b.items, &mut inner_names);
                m.insert(
                    "steps".to_owned(),
                    JsonValue::Array(inner_names.into_iter().map(JsonValue::Str).collect()),
                );
                blocks.push(JsonValue::Object(m));
                flatten_flow_items(&b.items, steps, blocks);
            }
            FlowStepItem::Lock(b) => {
                let mut m = BTreeMap::new();
                m.insert("kind".to_owned(), JsonValue::Str("lock".to_owned()));
                if let Some(lbl) = &b.label {
                    m.insert("id".to_owned(), JsonValue::Str(lbl.clone()));
                }
                m.insert(
                    "target".to_owned(),
                    JsonValue::Str(render_field_path(&b.target)),
                );
                let mut inner_names = Vec::new();
                collect_step_names(&b.items, &mut inner_names);
                m.insert(
                    "steps".to_owned(),
                    JsonValue::Array(inner_names.into_iter().map(JsonValue::Str).collect()),
                );
                blocks.push(JsonValue::Object(m));
                flatten_flow_items(&b.items, steps, blocks);
            }
        }
    }
}

fn collect_step_names(items: &[FlowStepItem], out: &mut Vec<String>) {
    for it in items {
        match it {
            FlowStepItem::Step(s) => out.push(s.name.clone()),
            FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                collect_step_names(&b.items, out);
            }
        }
    }
}

fn step_to_json(s: &StepDecl) -> JsonValue {
    let mut m = BTreeMap::new();
    m.insert("name".to_owned(), JsonValue::Str(s.name.clone()));
    if let Some(bind) = &s.bind {
        m.insert("bind".to_owned(), JsonValue::Str(bind.clone()));
    }
    m.insert(
        "callee".to_owned(),
        JsonValue::Str(render_field_path(&s.callee)),
    );
    if let Some(retry) = &s.retry {
        let items: Vec<String> = retry.iter().map(render_attr_item).collect();
        m.insert("retry".to_owned(), JsonValue::Str(items.join(", ")));
    }
    if let Some(catch) = &s.catch {
        let arms: Vec<JsonValue> = catch
            .arms
            .iter()
            .map(|a| {
                let act = match &a.action {
                    CatchAction::Rethrow => "rethrow".to_owned(),
                    CatchAction::Transfer(t) => render_terminal_transfer(t),
                };
                JsonValue::Str(format!("{} => {act}", a.tags.join(" | ")))
            })
            .collect();
        m.insert("catch".to_owned(), JsonValue::Array(arms));
    }
    if let Some(tr) = &s.transfer {
        let tr_s = match tr {
            StepTransfer::Terminal(t) => render_terminal_transfer(t),
            StepTransfer::IfElse {
                branches,
                else_branch,
            } => {
                let mut parts: Vec<String> = branches
                    .iter()
                    .map(|(c, t)| {
                        format!("if {} -> {}", render_expr(c), render_terminal_transfer(t))
                    })
                    .collect();
                parts.push(format!("else -> {}", render_terminal_transfer(else_branch)));
                parts.join(" ")
            }
        };
        m.insert("next".to_owned(), JsonValue::Str(tr_s));
    }
    JsonValue::Object(m)
}
