//! Op-line `set` handlers for top-level declarations, flows, machines, and value conversion.

use std::collections::BTreeSet;

use crate::check::e0_resolve::ResolvedCatalog;
use crate::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BaseType, Expr, File, FlowDecl, MachineDecl, MachineKind,
    MachineMember, OpValue, Path, Ref, SchemaMember, SetOp, SimpleTarget, StepTarget, TopEntryKind,
    TypeExpr, WildcardOp,
};

use super::helpers::{find_flow_mut, find_machine_mut};
use super::resolve::encode_faro_str_lit;
use super::set_port::filter_wildcard_local_sub_paths;
use super::set_step::{canonical_lock_span_key, canonical_path_key};
use super::{PatchError, op_apply_err};

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(super) fn apply_set_top_level(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    file: &mut File,
    item: &str,
    field: &str,
    op: SetOp,
    value: &OpValue,
    op_index: usize,
    raw_target: &str,
) -> Result<bool, PatchError> {
    if let Some(flow) = find_flow_mut(file, item) {
        apply_set_flow(
            resolved, ns, default_ns, flow, field, op, value, op_index, raw_target,
        )?;
        return Ok(true);
    }
    if let Some(machine) = find_machine_mut(file, item) {
        apply_set_machine(machine, field, op, value, op_index, raw_target)?;
        return Ok(true);
    }
    for entry in &mut file.entries {
        match &mut entry.kind {
            TopEntryKind::Source(d) | TopEntryKind::Lock(d) | TopEntryKind::Obligation(d)
                if d.name == item =>
            {
                if op != SetOp::Assign {
                    return Err(op_apply_err(
                        op_index,
                        raw_target,
                        format!("`{field}` on `{item}` only supports `=`"),
                    ));
                }
                if field == "description"
                    && let OpValue::RawText(text) = value
                {
                    d.description = Some(encode_faro_str_lit(text));
                    return Ok(true);
                }
                set_named_attr(
                    &mut d.attrs,
                    field,
                    op_value_to_attr_val(value, op_index, raw_target)?,
                );
                return Ok(true);
            }
            TopEntryKind::Datastore(d) if d.name == item => {
                if op != SetOp::Assign {
                    return Err(op_apply_err(
                        op_index,
                        raw_target,
                        format!("`{field}` on datastore `{item}` only supports `=`"),
                    ));
                }
                if field == "description"
                    && let OpValue::RawText(text) = value
                {
                    d.description = Some(encode_faro_str_lit(text));
                    return Ok(true);
                }
                set_named_attr(
                    &mut d.attrs,
                    field,
                    op_value_to_attr_val(value, op_index, raw_target)?,
                );
                return Ok(true);
            }
            TopEntryKind::Macro(m) if m.name == item => {
                if op != SetOp::Assign {
                    return Err(op_apply_err(
                        op_index,
                        raw_target,
                        format!("`{field}` on macro `{item}` only supports `=`"),
                    ));
                }
                if field == "description"
                    && let OpValue::RawText(text) = value
                {
                    let body = m.body.get_or_insert_with(Vec::new);
                    body.retain(|i| {
                        !matches!(i, crate::syntax::ast::MacroBodyItem::Description(_))
                    });
                    body.insert(
                        0,
                        crate::syntax::ast::MacroBodyItem::Description(encode_faro_str_lit(text)),
                    );
                    return Ok(true);
                }
                if let Some(body) = &mut m.body {
                    if let Some(crate::syntax::ast::MacroBodyItem::Field { ty, .. }) =
                        body.iter_mut().find(|bi| {
                            matches!(
                                bi,
                                crate::syntax::ast::MacroBodyItem::Field { name, .. } if name == field
                            )
                        })
                    {
                        let Some(new_ty) = op_value_as_type_expr(value) else {
                            return Err(op_apply_err(
                                op_index,
                                raw_target,
                                format!("expected a valid type expression for `{item}.{field}`"),
                            ));
                        };
                        *ty = new_ty;
                        return Ok(true);
                    }
                    if let Some(crate::syntax::ast::MacroBodyItem::Assign { val, .. }) =
                        body.iter_mut().find(|bi| {
                            matches!(
                                bi,
                                crate::syntax::ast::MacroBodyItem::Assign { name, .. } if name == field
                            )
                        })
                    {
                        *val = op_value_to_attr_val(value, op_index, raw_target)?;
                        return Ok(true);
                    }
                }
                if field == "payload" {
                    let Some(new_ty) = op_value_as_type_expr(value) else {
                        return Err(op_apply_err(
                            op_index,
                            raw_target,
                            format!("expected a valid type expression for `{item}.payload`"),
                        ));
                    };
                    let body = m.body.get_or_insert_with(Vec::new);
                    body.push(crate::syntax::ast::MacroBodyItem::Field {
                        name: field.to_owned(),
                        ty: new_ty,
                    });
                    return Ok(true);
                }
                set_named_attr(
                    &mut m.attrs,
                    field,
                    op_value_to_attr_val(value, op_index, raw_target)?,
                );
                return Ok(true);
            }
            TopEntryKind::Assumption(a) if a.name == item => {
                if op == SetOp::Assign
                    && field == "description"
                    && let OpValue::RawText(text) = value
                {
                    a.text = encode_faro_str_lit(text);
                    return Ok(true);
                }
                return Err(op_apply_err(
                    op_index,
                    raw_target,
                    format!("unsupported `set` field `{field}` on assumption `{item}`"),
                ));
            }
            TopEntryKind::Assumptions(list) if list.iter().any(|a| a.name == item) => {
                if let Some(a) = list.iter_mut().find(|a| a.name == item) {
                    if op == SetOp::Assign
                        && field == "description"
                        && let OpValue::RawText(text) = value
                    {
                        a.text = encode_faro_str_lit(text);
                        return Ok(true);
                    }
                    return Err(op_apply_err(
                        op_index,
                        raw_target,
                        format!("unsupported `set` field `{field}` on assumption `{item}`"),
                    ));
                }
            }
            TopEntryKind::Schema(s) if s.name == item => {
                if op != SetOp::Assign {
                    return Err(op_apply_err(
                        op_index,
                        raw_target,
                        format!("`{field}` on schema `{item}` only supports `=`"),
                    ));
                }
                if field == "description"
                    && let OpValue::RawText(text) = value
                {
                    s.description = Some(encode_faro_str_lit(text));
                    return Ok(true);
                }
                if let Some(col) = s.members.iter_mut().find_map(|mem| match mem {
                    SchemaMember::Column(col) if col.name == field => Some(col),
                    _ => None,
                }) {
                    let Some(ty) = op_value_as_type_expr(value) else {
                        return Err(op_apply_err(
                            op_index,
                            raw_target,
                            format!("expected a valid type expression for `{item}.{field}`"),
                        ));
                    };
                    col.ty = ty;
                    return Ok(true);
                }
                return Err(op_apply_err(
                    op_index,
                    raw_target,
                    format!("unsupported `set` field `{field}` on schema `{item}`"),
                ));
            }
            TopEntryKind::Component(c) if c.name == item => {
                if op == SetOp::Assign
                    && field == "description"
                    && let OpValue::RawText(text) = value
                {
                    c.description = Some(encode_faro_str_lit(text));
                    return Ok(true);
                }
                return Err(op_apply_err(
                    op_index,
                    raw_target,
                    format!("unsupported `set` field `{field}` on component `{item}`"),
                ));
            }
            TopEntryKind::Type(t) if t.name == item => {
                if op == SetOp::Assign
                    && field == "description"
                    && let OpValue::RawText(text) = value
                {
                    t.description = Some(encode_faro_str_lit(text));
                    return Ok(true);
                }
                return Err(op_apply_err(
                    op_index,
                    raw_target,
                    format!("unsupported `set` field `{field}` on type `{item}`"),
                ));
            }
            TopEntryKind::SpecFn(sf) if sf.name == item => {
                if op == SetOp::Assign
                    && field == "description"
                    && let OpValue::RawText(text) = value
                {
                    sf.description = Some(encode_faro_str_lit(text));
                    return Ok(true);
                }
                return Err(op_apply_err(
                    op_index,
                    raw_target,
                    format!("unsupported `set` field `{field}` on spec_fn `{item}`"),
                ));
            }
            TopEntryKind::Invariant(inv) if inv.name == item => {
                if op == SetOp::Assign
                    && field == "description"
                    && let OpValue::RawText(text) = value
                {
                    inv.description = Some(encode_faro_str_lit(text));
                    return Ok(true);
                }
                return Err(op_apply_err(
                    op_index,
                    raw_target,
                    format!("unsupported `set` field `{field}` on invariant `{item}`"),
                ));
            }
            _ => {}
        }
    }
    Ok(false)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_set_flow(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    flow: &mut FlowDecl,
    field: &str,
    op: SetOp,
    value: &OpValue,
    op_index: usize,
    raw_target: &str,
) -> Result<(), PatchError> {
    match (field, value) {
        ("description", OpValue::RawText(text)) if op == SetOp::Assign => {
            flow.description = Some(encode_faro_str_lit(text));
        }
        ("hold_locks", OpValue::LockSpans(spans)) => match op {
            SetOp::Assign => flow.hold_locks.clone_from(spans),
            SetOp::AddAssign => {
                let mut existing_keys: BTreeSet<(String, String, String)> = flow
                    .hold_locks
                    .iter()
                    .map(|hl| canonical_lock_span_key(resolved, ns, default_ns, hl))
                    .collect();
                for span in spans {
                    if existing_keys.insert(canonical_lock_span_key(resolved, ns, default_ns, span))
                    {
                        flow.hold_locks.push(span.clone());
                    }
                }
            }
            SetOp::SubAssign => {
                let drop_keys: BTreeSet<(String, String, String)> = spans
                    .iter()
                    .map(|hl| canonical_lock_span_key(resolved, ns, default_ns, hl))
                    .collect();
                flow.hold_locks.retain(|hl| {
                    !drop_keys.contains(&canonical_lock_span_key(resolved, ns, default_ns, hl))
                });
            }
        },
        ("enforces", OpValue::Paths(ps)) => match op {
            SetOp::Assign => {
                flow.enforces = if ps.is_empty() {
                    None
                } else {
                    Some(ps.clone())
                };
            }
            SetOp::AddAssign => {
                let enforces = flow.enforces.get_or_insert_with(Vec::new);
                let mut existing_keys: BTreeSet<String> = enforces
                    .iter()
                    .map(|p| canonical_path_key(resolved, ns, default_ns, p))
                    .collect();
                for p in ps {
                    if existing_keys.insert(canonical_path_key(resolved, ns, default_ns, p)) {
                        enforces.push(p.clone());
                    }
                }
            }
            SetOp::SubAssign => {
                if let Some(enforces) = &mut flow.enforces {
                    let drop_keys: BTreeSet<String> = ps
                        .iter()
                        .map(|p| canonical_path_key(resolved, ns, default_ns, p))
                        .collect();
                    enforces.retain(|p| {
                        !drop_keys.contains(&canonical_path_key(resolved, ns, default_ns, p))
                    });
                    if enforces.is_empty() {
                        flow.enforces = None;
                    }
                }
            }
        },
        ("max_actors", OpValue::Int(raw)) if op == SetOp::Assign => {
            let attrs = flow.concurrency.get_or_insert_with(Vec::new);
            set_named_attr(
                attrs,
                "max_actors",
                AttrVal::Expr(Expr::Literal(crate::syntax::ast::Literal::Int(raw.clone()))),
            );
        }
        ("assumes", OpValue::Paths(ps)) => {
            let attrs = flow.concurrency.get_or_insert_with(Vec::new);
            update_flow_assumes(resolved, ns, default_ns, attrs, op, ps);
            if flow.concurrency.as_ref().is_some_and(Vec::is_empty) {
                flow.concurrency = None;
            }
        }
        ("assumes", OpValue::Wildcard(ws)) if op == SetOp::Assign => {
            let attrs = flow.concurrency.get_or_insert_with(Vec::new);
            set_named_attr(attrs, "assumes", AttrVal::Wildcard(ws.clone()));
        }
        _ => {
            return Err(op_apply_err(
                op_index,
                raw_target,
                format!(
                    "unsupported `set` field `{field}` or operator on flow `{}`",
                    flow.name
                ),
            ));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
pub(super) fn update_flow_assumes(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    attrs: &mut Vec<AttrItem>,
    op: SetOp,
    ps: &[Path],
) {
    let as_vals: Vec<AttrVal> = ps
        .iter()
        .map(|p| {
            AttrVal::Expr(Expr::Ref(Ref {
                field_path: crate::syntax::ast::FieldPath {
                    path: p.clone(),
                    fields: Vec::new(),
                },
                tag: None,
            }))
        })
        .collect();
    if let Some(AttrItem::Named { value, .. }) = attrs.iter_mut().find(|a| {
        matches!(
            a,
            AttrItem::Named {
                key: AttrKey::Word(k),
                ..
            } if k == "assumes"
        )
    }) {
        match value {
            AttrVal::Expr(Expr::Ref(r)) => match op {
                SetOp::Assign => {
                    *value = AttrVal::List {
                        items: as_vals,
                        suffix: None,
                    };
                }
                SetOp::AddAssign => {
                    let mut existing_keys = BTreeSet::new();
                    existing_keys.insert(canonical_path_key(
                        resolved,
                        ns,
                        default_ns,
                        &r.field_path.path,
                    ));
                    let mut items = vec![AttrVal::Expr(Expr::Ref(r.clone()))];
                    for (p, v) in ps.iter().zip(as_vals) {
                        if existing_keys.insert(canonical_path_key(resolved, ns, default_ns, p)) {
                            items.push(v);
                        }
                    }
                    *value = AttrVal::List {
                        items,
                        suffix: None,
                    };
                }
                SetOp::SubAssign => {
                    let existing_key =
                        canonical_path_key(resolved, ns, default_ns, &r.field_path.path);
                    if ps
                        .iter()
                        .any(|p| canonical_path_key(resolved, ns, default_ns, p) == existing_key)
                    {
                        *value = AttrVal::List {
                            items: Vec::new(),
                            suffix: None,
                        };
                    }
                }
            },
            AttrVal::List { items, .. } => {
                match op {
                    SetOp::Assign => *items = as_vals,
                    SetOp::AddAssign => {
                        let mut existing_keys: BTreeSet<String> = items
                            .iter()
                            .filter_map(|v| match v {
                                AttrVal::Expr(Expr::Ref(r)) => Some(canonical_path_key(
                                    resolved,
                                    ns,
                                    default_ns,
                                    &r.field_path.path,
                                )),
                                _ => None,
                            })
                            .collect();
                        for (p, v) in ps.iter().zip(as_vals) {
                            if existing_keys.insert(canonical_path_key(resolved, ns, default_ns, p))
                            {
                                items.push(v);
                            }
                        }
                    }
                    SetOp::SubAssign => {
                        let drop_keys: BTreeSet<String> = ps
                            .iter()
                            .map(|p| canonical_path_key(resolved, ns, default_ns, p))
                            .collect();
                        items.retain(|v| match v {
                            AttrVal::Expr(Expr::Ref(r)) => !drop_keys.contains(
                                &canonical_path_key(resolved, ns, default_ns, &r.field_path.path),
                            ),
                            _ => true,
                        });
                    }
                }
            }
            AttrVal::Wildcard(ws) => match op {
                SetOp::Assign => {
                    *value = AttrVal::List {
                        items: as_vals,
                        suffix: None,
                    };
                }
                SetOp::AddAssign => {
                    let add_keys: BTreeSet<String> = ps
                        .iter()
                        .map(|p| canonical_path_key(resolved, ns, default_ns, p))
                        .collect();
                    for (wop, paths) in &mut ws.ops {
                        if *wop == WildcardOp::Sub {
                            paths.retain(|p| {
                                !add_keys.contains(&canonical_path_key(resolved, ns, default_ns, p))
                            });
                        }
                    }
                    ws.ops.retain(|(_, paths)| !paths.is_empty());
                    if !ps.is_empty() {
                        ws.ops.push((WildcardOp::Add, ps.to_vec()));
                    }
                }
                SetOp::SubAssign => {
                    let sub_keys: BTreeSet<String> = ps
                        .iter()
                        .map(|p| canonical_path_key(resolved, ns, default_ns, p))
                        .collect();
                    for (wop, paths) in &mut ws.ops {
                        if *wop == WildcardOp::Add {
                            paths.retain(|p| {
                                !sub_keys.contains(&canonical_path_key(resolved, ns, default_ns, p))
                            });
                        }
                    }
                    ws.ops.retain(|(_, paths)| !paths.is_empty());
                    let local_subs =
                        filter_wildcard_local_sub_paths(resolved, ns, default_ns, &ws.ops, ps);
                    if !local_subs.is_empty() {
                        ws.ops.push((WildcardOp::Sub, local_subs));
                    }
                }
            },
            _ => {
                if op != SetOp::SubAssign {
                    *value = AttrVal::List {
                        items: as_vals,
                        suffix: None,
                    };
                }
            }
        }
    } else if op != SetOp::SubAssign {
        attrs.push(AttrItem::Named {
            key: AttrKey::Word("assumes".to_owned()),
            value: AttrVal::List {
                items: as_vals,
                suffix: None,
            },
        });
    }
}

pub(super) fn apply_set_machine(
    machine: &mut MachineDecl,
    field: &str,
    op: SetOp,
    value: &OpValue,
    op_index: usize,
    raw_target: &str,
) -> Result<(), PatchError> {
    if op != SetOp::Assign {
        return Err(op_apply_err(
            op_index,
            raw_target,
            format!("`{field}` on machine `{}` only supports `=`", machine.name),
        ));
    }
    match &mut machine.kind {
        MachineKind::Inline { attrs, members } => {
            if field == "description"
                && let OpValue::RawText(text) = value
            {
                members.retain(|m| !matches!(m, MachineMember::Description(_)));
                members.insert(0, MachineMember::Description(encode_faro_str_lit(text)));
                return Ok(());
            }
            set_named_attr(
                attrs,
                field,
                op_value_to_attr_val(value, op_index, raw_target)?,
            );
            Ok(())
        }
        MachineKind::Pattern(pat) => {
            set_named_attr(
                &mut pat.args,
                field,
                op_value_to_attr_val(value, op_index, raw_target)?,
            );
            Ok(())
        }
    }
}

pub(super) fn set_named_attr(attrs: &mut Vec<AttrItem>, key: &str, val: AttrVal) {
    if let Some(AttrItem::Named { value, .. }) = attrs.iter_mut().find(|a| {
        matches!(
            a,
            AttrItem::Named {
                key: AttrKey::Word(k),
                ..
            } if k == key
        )
    }) {
        *value = val;
    } else {
        attrs.push(AttrItem::Named {
            key: AttrKey::Word(key.to_owned()),
            value: val,
        });
    }
}

pub(super) fn is_reserved_builtin_type_head(name: &str) -> bool {
    matches!(
        name,
        "Int"
            | "Decimal"
            | "Text"
            | "Bytes"
            | "Instant"
            | "Enum"
            | "Id"
            | "Row"
            | "Pick"
            | "List"
            | "Map"
            | "Option"
    )
}

pub(super) fn attr_val_as_type_expr(av: &AttrVal) -> Option<TypeExpr> {
    match av {
        AttrVal::Expr(Expr::Call { callee, args })
            if callee.tag.is_none()
                && callee.field_path.path.segments.len() == 1
                && callee.field_path.path.segments[0] == "Int"
                && callee.field_path.fields.is_empty() =>
        {
            if let [AttrItem::Positional(AttrVal::Range(r))] = args.as_slice() {
                Some(TypeExpr {
                    base: BaseType::Int(Some(r.clone())),
                    optional: false,
                })
            } else {
                None
            }
        }
        AttrVal::Expr(Expr::Ref(r)) => {
            if r.tag.is_some() || r.field_path.fields.len() > 1 {
                return None;
            }
            if r.field_path.path.segments.len() == 1 {
                let head = r.field_path.path.segments[0].as_str();
                if is_reserved_builtin_type_head(head) {
                    return None;
                }
                if !r.field_path.fields.is_empty() && matches!(head, "Bool" | "Unit") {
                    return None;
                }
            }
            let base = r.field_path.fields.first().map_or_else(
                || {
                    if r.field_path.path.segments.len() == 1 {
                        match r.field_path.path.segments[0].as_str() {
                            "Bool" => BaseType::Bool,
                            "Unit" => BaseType::Unit,
                            _ => BaseType::Named {
                                path: r.field_path.path.clone(),
                                projection: None,
                            },
                        }
                    } else {
                        BaseType::Named {
                            path: r.field_path.path.clone(),
                            projection: None,
                        }
                    }
                },
                |field| BaseType::Named {
                    path: r.field_path.path.clone(),
                    projection: Some(crate::syntax::ast::NamedTypeProj::Member(field.clone())),
                },
            );
            Some(TypeExpr {
                base,
                optional: false,
            })
        }
        AttrVal::Expr(Expr::Record(fields)) if !fields.is_empty() => {
            let mut rec_fields = Vec::with_capacity(fields.len());
            for (name, expr) in fields {
                rec_fields.push(crate::syntax::ast::RecordField {
                    name: name.clone(),
                    ty: attr_val_as_type_expr(&AttrVal::Expr(expr.clone()))?,
                });
            }
            Some(TypeExpr {
                base: BaseType::Record(rec_fields),
                optional: false,
            })
        }
        AttrVal::Record(fields) if !fields.is_empty() => {
            let mut rec_fields = Vec::with_capacity(fields.len());
            for (name, val) in fields {
                rec_fields.push(crate::syntax::ast::RecordField {
                    name: name.clone(),
                    ty: attr_val_as_type_expr(val)?,
                });
            }
            Some(TypeExpr {
                base: BaseType::Record(rec_fields),
                optional: false,
            })
        }
        _ => None,
    }
}

pub(super) fn op_value_as_type_expr(value: &OpValue) -> Option<TypeExpr> {
    match value {
        OpValue::Type(ty) => Some(ty.clone()),
        OpValue::AttrVal(av) => attr_val_as_type_expr(av),
        OpValue::Expr(e) => attr_val_as_type_expr(&AttrVal::Expr(e.clone())),
        OpValue::Ref(r) => attr_val_as_type_expr(&AttrVal::Expr(Expr::Ref(r.clone()))),
        OpValue::Paths(ps) if ps.len() == 1 => {
            attr_val_as_type_expr(&AttrVal::Expr(Expr::Ref(Ref {
                field_path: crate::syntax::ast::FieldPath {
                    path: ps[0].clone(),
                    fields: Vec::new(),
                },
                tag: None,
            })))
        }
        OpValue::Attrs(attrs) if attrs.len() == 1 => match &attrs[0] {
            AttrItem::Positional(av) => attr_val_as_type_expr(av),
            AttrItem::Named { .. } => None,
        },
        OpValue::StepTarget(StepTarget::Simple(SimpleTarget::Step(name))) => {
            attr_val_as_type_expr(&AttrVal::Expr(Expr::Ref(Ref {
                field_path: crate::syntax::ast::FieldPath {
                    path: Path {
                        segments: vec![name.clone()],
                    },
                    fields: Vec::new(),
                },
                tag: None,
            })))
        }
        _ => None,
    }
}

pub(super) fn op_value_to_attr_val(
    value: &OpValue,
    op_index: usize,
    raw_target: &str,
) -> Result<AttrVal, PatchError> {
    match value {
        OpValue::AttrVal(av) => Ok(av.clone()),
        OpValue::Expr(e) => Ok(AttrVal::Expr(e.clone())),
        OpValue::Ref(r) => Ok(AttrVal::Expr(Expr::Ref(r.clone()))),
        OpValue::Paths(ps) => Ok(AttrVal::List {
            items: ps
                .iter()
                .map(|p| {
                    AttrVal::Expr(Expr::Ref(Ref {
                        field_path: crate::syntax::ast::FieldPath {
                            path: p.clone(),
                            fields: Vec::new(),
                        },
                        tag: None,
                    }))
                })
                .collect(),
            suffix: None,
        }),
        OpValue::Wildcard(ws) => Ok(AttrVal::Wildcard(ws.clone())),
        OpValue::Int(i) => Ok(AttrVal::Expr(Expr::Literal(
            crate::syntax::ast::Literal::Int(i.clone()),
        ))),
        OpValue::Tag(t) => Ok(AttrVal::Expr(Expr::Literal(
            crate::syntax::ast::Literal::Tag(t.clone()),
        ))),
        OpValue::Word(w) => Ok(AttrVal::Expr(Expr::Ref(Ref {
            field_path: crate::syntax::ast::FieldPath {
                path: Path {
                    segments: vec![w.clone()],
                },
                fields: Vec::new(),
            },
            tag: None,
        }))),
        _ => Err(op_apply_err(
            op_index,
            raw_target,
            "unsupported attribute value kind",
        )),
    }
}
