//! Op-line `set` handlers for `v0.2` top-level declarations, flows, machines, nested schemas,
//! and value conversion.

use std::collections::BTreeSet;

use faro_syntax::diag::Span;
use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BaseType, Expr, FieldDecl, FieldPath, File, Literal, MachineDecl,
    MachineTail, MacroBodyItem, MacroBodyKind, Path, SchemaMemberKind, TopEntryKind, TypeExpr,
};
use faro_syntax::syntax::ast_flow::{ConcurrencyBlock, FlowDecl};
use faro_syntax::syntax::opline::{OpValue, SetOp};

use crate::check::e0_resolve::ResolvedCatalog;

use super::helpers::find_schema_mut;
use super::set_step::canonical_path_key;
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
    for entry in &mut file.entries {
        match &mut entry.kind {
            TopEntryKind::Flow(flow) if flow.name == item => {
                apply_set_flow(
                    resolved,
                    ns,
                    default_ns,
                    &mut entry.description,
                    &mut entry.bracket_attrs,
                    flow,
                    field,
                    op,
                    value,
                    op_index,
                    raw_target,
                )?;
                return Ok(true);
            }
            TopEntryKind::Machine(machine) if machine.name == item => {
                apply_set_machine(
                    &mut entry.description,
                    &mut entry.bracket_attrs,
                    machine,
                    field,
                    op,
                    value,
                    op_index,
                    raw_target,
                )?;
                return Ok(true);
            }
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
                    entry.description = Some(text.clone());
                    return Ok(true);
                }
                set_named_attr(
                    &mut entry.bracket_attrs,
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
                    entry.description = Some(text.clone());
                    return Ok(true);
                }
                set_named_attr(
                    &mut entry.bracket_attrs,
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
                    entry.description = Some(text.clone());
                    return Ok(true);
                }
                if let Some(body) = &mut m.body
                    && let Some(bi) = body.iter_mut().find(|bi| bi.name == field)
                {
                    match &mut bi.kind {
                        MacroBodyKind::Field(ty) => {
                            let Some(new_ty) = op_value_as_type_expr(value) else {
                                return Err(op_apply_err(
                                    op_index,
                                    raw_target,
                                    format!(
                                        "expected a valid type expression for `{item}.{field}`"
                                    ),
                                ));
                            };
                            *ty = new_ty;
                            return Ok(true);
                        }
                        MacroBodyKind::Assign(val) => {
                            *val = op_value_to_attr_val(value, op_index, raw_target)?;
                            return Ok(true);
                        }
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
                    body.push(MacroBodyItem {
                        comments: Vec::new(),
                        description: None,
                        name: field.to_owned(),
                        kind: MacroBodyKind::Field(new_ty),
                        span: Span::default(),
                    });
                    return Ok(true);
                }
                set_named_attr(
                    &mut m.args,
                    field,
                    op_value_to_attr_val(value, op_index, raw_target)?,
                );
                return Ok(true);
            }
            TopEntryKind::Relaxations(rel) if rel.entries.iter().any(|a| a.name == item) => {
                if let Some(a) = rel.entries.iter_mut().find(|a| a.name == item) {
                    if op == SetOp::Assign
                        && field == "description"
                        && let OpValue::RawText(text) = value
                    {
                        a.text.clone_from(text);
                        return Ok(true);
                    }
                    return Err(op_apply_err(
                        op_index,
                        raw_target,
                        format!("unsupported `set` field `{field}` on relaxation `{item}`"),
                    ));
                }
            }
            TopEntryKind::Struct(st) if st.name == item => {
                if op != SetOp::Assign {
                    return Err(op_apply_err(
                        op_index,
                        raw_target,
                        format!("`{field}` on struct `{item}` only supports `=`"),
                    ));
                }
                if field == "description"
                    && let OpValue::RawText(text) = value
                {
                    entry.description = Some(text.clone());
                    return Ok(true);
                }
                if let Some(f) = st.fields.iter_mut().find(|f| f.name == field) {
                    let Some(ty) = op_value_as_type_expr(value) else {
                        return Err(op_apply_err(
                            op_index,
                            raw_target,
                            format!("expected a valid type expression for `{item}.{field}`"),
                        ));
                    };
                    f.ty = ty;
                    return Ok(true);
                }
                return Err(op_apply_err(
                    op_index,
                    raw_target,
                    format!("unsupported `set` field `{field}` on struct `{item}`"),
                ));
            }
            TopEntryKind::Component(c) if c.name == item => {
                if op == SetOp::Assign
                    && field == "description"
                    && let OpValue::RawText(text) = value
                {
                    entry.description = Some(text.clone());
                    return Ok(true);
                }
                if op == SetOp::Assign && matches!(field, "deps" | "async_deps") {
                    set_named_attr(
                        &mut entry.bracket_attrs,
                        field,
                        op_value_to_attr_val(value, op_index, raw_target)?,
                    );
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
                    entry.description = Some(text.clone());
                    return Ok(true);
                }
                return Err(op_apply_err(
                    op_index,
                    raw_target,
                    format!("unsupported `set` field `{field}` on type `{item}`"),
                ));
            }
            TopEntryKind::ExternFn(ef) if ef.name == item => {
                if op == SetOp::Assign
                    && field == "description"
                    && let OpValue::RawText(text) = value
                {
                    entry.description = Some(text.clone());
                    return Ok(true);
                }
                return Err(op_apply_err(
                    op_index,
                    raw_target,
                    format!("unsupported `set` field `{field}` on extern fn `{item}`"),
                ));
            }
            TopEntryKind::Invariant(inv) if inv.name == item => {
                if op == SetOp::Assign
                    && field == "description"
                    && let OpValue::RawText(text) = value
                {
                    entry.description = Some(text.clone());
                    return Ok(true);
                }
                if op == SetOp::Assign && field == "check" {
                    set_named_attr(
                        &mut entry.bracket_attrs,
                        field,
                        op_value_to_attr_val(value, op_index, raw_target)?,
                    );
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
pub(super) fn apply_set_schema(
    file: &mut File,
    ds_name: &str,
    schema_name: &str,
    field: &str,
    op: SetOp,
    value: &OpValue,
    op_index: usize,
    raw_target: &str,
) -> Result<bool, PatchError> {
    let Some(schema) = find_schema_mut(file, ds_name, schema_name) else {
        return Ok(false);
    };
    if op != SetOp::Assign {
        return Err(op_apply_err(
            op_index,
            raw_target,
            format!("`{field}` on schema `{ds_name}.{schema_name}` only supports `=`"),
        ));
    }
    if field == "description"
        && let OpValue::RawText(text) = value
    {
        schema.description = Some(text.clone());
        return Ok(true);
    }
    if field == "writable_by_components" {
        set_named_attr(
            &mut schema.bracket_attrs,
            field,
            op_value_to_attr_val(value, op_index, raw_target)?,
        );
        return Ok(true);
    }
    if let Some(col) = schema.members.iter_mut().find_map(|m| match &mut m.kind {
        SchemaMemberKind::Column(c) if c.name == field => Some(c),
        _ => None,
    }) {
        let Some(ty) = op_value_as_type_expr(value) else {
            return Err(op_apply_err(
                op_index,
                raw_target,
                format!("expected a valid type expression for `{ds_name}.{schema_name}.{field}`"),
            ));
        };
        col.ty = ty;
        return Ok(true);
    }
    Err(op_apply_err(
        op_index,
        raw_target,
        format!("unsupported `set` field `{field}` on schema `{ds_name}.{schema_name}`"),
    ))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_set_flow(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    description: &mut Option<String>,
    bracket_attrs: &mut Vec<AttrItem>,
    flow: &mut FlowDecl,
    field: &str,
    op: SetOp,
    value: &OpValue,
    op_index: usize,
    raw_target: &str,
) -> Result<(), PatchError> {
    if field == "description"
        && op == SetOp::Assign
        && let OpValue::RawText(text) = value
    {
        *description = Some(text.clone());
        return Ok(());
    }
    if field == "enforces" {
        let av = op_value_to_attr_val(value, op_index, raw_target)?;
        update_attr_list(resolved, ns, default_ns, bracket_attrs, "enforces", op, &av);
        return Ok(());
    }
    if matches!(
        field,
        "relaxed_by"
            | "without_relaxations"
            | "max_actors"
            | "crash_model"
            | "liveness"
            | "per"
            | "conflicts"
    ) {
        let conc = flow.concurrency.get_or_insert_with(|| ConcurrencyBlock {
            comments: Vec::new(),
            inner_comments: Vec::new(),
            attrs: Vec::new(),
            trailing_comments: Vec::new(),
            span: Span::default(),
        });
        let av = op_value_to_attr_val(value, op_index, raw_target)?;
        if matches!(field, "relaxed_by" | "without_relaxations" | "conflicts") {
            update_attr_list(resolved, ns, default_ns, &mut conc.attrs, field, op, &av);
        } else if op == SetOp::Assign {
            set_named_attr(&mut conc.attrs, field, av);
        } else {
            return Err(op_apply_err(
                op_index,
                raw_target,
                format!("`{field}` on flow `{}` only supports `=`", flow.name),
            ));
        }
        if conc.attrs.is_empty() {
            flow.concurrency = None;
        }
        return Ok(());
    }
    Err(op_apply_err(
        op_index,
        raw_target,
        format!(
            "unsupported `set` field `{field}` or operator on flow `{}`",
            flow.name
        ),
    ))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_set_machine(
    description: &mut Option<String>,
    bracket_attrs: &mut Vec<AttrItem>,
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
    if field == "description"
        && let OpValue::RawText(text) = value
    {
        *description = Some(text.clone());
        return Ok(());
    }
    let val = op_value_to_attr_val(value, op_index, raw_target)?;
    match &mut machine.tail {
        MachineTail::Inline { .. } => set_named_attr(bracket_attrs, field, val),
        MachineTail::Pattern(pat) => set_named_attr(&mut pat.args, field, val),
    }
    Ok(())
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

pub(super) fn update_attr_list(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    attrs: &mut Vec<AttrItem>,
    key: &str,
    op: SetOp,
    val: &AttrVal,
) {
    let incoming: Vec<AttrVal> = match val {
        AttrVal::List { items, .. } => items.clone(),
        other => vec![other.clone()],
    };
    let item_key = |v: &AttrVal| -> String {
        match v {
            AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => {
                canonical_path_key(resolved, ns, default_ns, &fp.path)
            }
            AttrVal::Expr(Expr::FieldPath(fp)) => format!(
                "{}.{}",
                canonical_path_key(resolved, ns, default_ns, &fp.path),
                fp.fields.join(".")
            ),
            AttrVal::Spread(fp) => format!("...{}", super::resolve::format_fp(fp)),
            other => format!("{other:?}"),
        }
    };
    if let Some(AttrItem::Named { value, .. }) = attrs.iter_mut().find(|a| {
        matches!(
            a,
            AttrItem::Named {
                key: AttrKey::Word(k),
                ..
            } if k == key
        )
    }) {
        let mut current: Vec<AttrVal> = match &*value {
            AttrVal::List { items, .. } => items.clone(),
            other => vec![other.clone()],
        };
        match op {
            SetOp::Assign => current = incoming,
            SetOp::AddAssign => {
                let mut seen: BTreeSet<String> = current.iter().map(item_key).collect();
                for item in incoming {
                    if seen.insert(item_key(&item)) {
                        current.push(item);
                    }
                }
            }
            SetOp::SubAssign => {
                let drop: BTreeSet<String> = incoming.iter().map(item_key).collect();
                current.retain(|it| !drop.contains(&item_key(it)));
            }
        }
        *value = AttrVal::List {
            items: current,
            fat_arrow: None,
        };
    } else if op != SetOp::SubAssign && !incoming.is_empty() {
        attrs.push(AttrItem::Named {
            key: AttrKey::Word(key.to_owned()),
            value: AttrVal::List {
                items: incoming,
                fat_arrow: None,
            },
        });
    }
    attrs.retain(|a| {
        !matches!(
            a,
            AttrItem::Named {
                key: AttrKey::Word(k),
                value: AttrVal::List { items, .. }
            } if k == key && items.is_empty()
        )
    });
}

fn is_reserved_builtin_type_head(name: &str) -> bool {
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
            | "Fk"
            | "List"
            | "Map"
            | "Option"
    )
}

pub(super) fn attr_val_as_type_expr(av: &AttrVal) -> Option<TypeExpr> {
    match av {
        AttrVal::Expr(Expr::Call { callee, args })
            if callee.path.segments.len() == 1
                && callee.path.segments[0] == "Int"
                && callee.fields.is_empty() =>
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
        AttrVal::Expr(Expr::FieldPath(fp)) => {
            if fp.path.segments.len() == 1 {
                let head = fp.path.segments[0].as_str();
                if is_reserved_builtin_type_head(head) {
                    return None;
                }
                if fp.fields.is_empty() {
                    let base = match head {
                        "Bool" => BaseType::Bool,
                        "Uuid" => BaseType::Uuid,
                        "void" => BaseType::Void,
                        _ => BaseType::Named(fp.clone()),
                    };
                    return Some(TypeExpr {
                        base,
                        optional: false,
                    });
                }
            }
            Some(TypeExpr {
                base: BaseType::Named(fp.clone()),
                optional: false,
            })
        }
        AttrVal::Expr(Expr::Record(fields)) if !fields.is_empty() => {
            let mut rec_fields = Vec::with_capacity(fields.len());
            for (name, expr) in fields {
                rec_fields.push(FieldDecl {
                    comments: Vec::new(),
                    description: None,
                    name: name.clone(),
                    ty: attr_val_as_type_expr(&AttrVal::Expr(expr.clone()))?,
                    span: Span::default(),
                });
            }
            Some(TypeExpr {
                base: BaseType::Record {
                    fields: rec_fields,
                    trailing_comments: Vec::new(),
                },
                optional: false,
            })
        }
        AttrVal::Record(fields) if !fields.is_empty() => {
            let mut rec_fields = Vec::with_capacity(fields.len());
            for (name, val) in fields {
                rec_fields.push(FieldDecl {
                    comments: Vec::new(),
                    description: None,
                    name: name.clone(),
                    ty: attr_val_as_type_expr(val)?,
                    span: Span::default(),
                });
            }
            Some(TypeExpr {
                base: BaseType::Record {
                    fields: rec_fields,
                    trailing_comments: Vec::new(),
                },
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
        OpValue::Paths(ps) if ps.len() == 1 => {
            attr_val_as_type_expr(&AttrVal::Expr(Expr::FieldPath(FieldPath {
                path: ps[0].clone(),
                fields: Vec::new(),
            })))
        }
        OpValue::Attrs(attrs) if attrs.len() == 1 => match &attrs[0] {
            AttrItem::Positional(av) => attr_val_as_type_expr(av),
            AttrItem::Named { .. } => None,
        },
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
        OpValue::Paths(ps) => Ok(AttrVal::List {
            items: ps
                .iter()
                .map(|p| {
                    AttrVal::Expr(Expr::FieldPath(FieldPath {
                        path: p.clone(),
                        fields: Vec::new(),
                    }))
                })
                .collect(),
            fat_arrow: None,
        }),
        OpValue::Word(w) => Ok(AttrVal::Expr(Expr::FieldPath(FieldPath {
            path: Path {
                segments: vec![w.clone()],
            },
            fields: Vec::new(),
        }))),
        OpValue::RawText(s) => Ok(AttrVal::Expr(Expr::Literal(Literal::Str(s.clone())))),
        _ => Err(op_apply_err(
            op_index,
            raw_target,
            "cannot convert `set` value to attribute expression",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use faro_syntax::syntax::ast::RangeSpec;

    fn fp1(s: &str) -> FieldPath {
        FieldPath {
            path: Path {
                segments: vec![s.to_owned()],
            },
            fields: Vec::new(),
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn attr_val_and_op_value_type_and_attr_conversions_cover_all_arms() {
        // Reserved builtin heads return None as bare field paths.
        for head in [
            "Int", "Decimal", "Text", "Bytes", "Instant", "Enum", "Id", "Row", "Pick", "Fk",
            "List", "Map", "Option",
        ] {
            assert!(is_reserved_builtin_type_head(head));
            assert!(attr_val_as_type_expr(&AttrVal::Expr(Expr::FieldPath(fp1(head)))).is_none());
        }
        assert!(!is_reserved_builtin_type_head("CustomType"));

        // `Int(range)` call -> Int(Some(range)), bad args -> None.
        let r = RangeSpec {
            lo: Some("1".to_owned()),
            hi: Some("10".to_owned()),
        };
        let int_call = AttrVal::Expr(Expr::Call {
            callee: fp1("Int"),
            args: vec![AttrItem::Positional(AttrVal::Range(r))],
        });
        assert!(matches!(
            attr_val_as_type_expr(&int_call).map(|t| t.base),
            Some(BaseType::Int(Some(_)))
        ));
        let bad_int_call = AttrVal::Expr(Expr::Call {
            callee: fp1("Int"),
            args: Vec::new(),
        });
        assert!(attr_val_as_type_expr(&bad_int_call).is_none());

        // Builtin bare types + named + qualified path + Expr::Record + AttrVal::Record + fallback.
        assert!(matches!(
            attr_val_as_type_expr(&AttrVal::Expr(Expr::FieldPath(fp1("Bool")))).map(|t| t.base),
            Some(BaseType::Bool)
        ));
        assert!(matches!(
            attr_val_as_type_expr(&AttrVal::Expr(Expr::FieldPath(fp1("Uuid")))).map(|t| t.base),
            Some(BaseType::Uuid)
        ));
        assert!(matches!(
            attr_val_as_type_expr(&AttrVal::Expr(Expr::FieldPath(fp1("void")))).map(|t| t.base),
            Some(BaseType::Void)
        ));
        assert!(matches!(
            attr_val_as_type_expr(&AttrVal::Expr(Expr::FieldPath(fp1("MyAlias")))).map(|t| t.base),
            Some(BaseType::Named(_))
        ));
        let qual_fp = FieldPath {
            path: Path {
                segments: vec!["App".to_owned(), "Alias".to_owned()],
            },
            fields: vec!["col".to_owned()],
        };
        assert!(matches!(
            attr_val_as_type_expr(&AttrVal::Expr(Expr::FieldPath(qual_fp))).map(|t| t.base),
            Some(BaseType::Named(_))
        ));
        let expr_rec = AttrVal::Expr(Expr::Record(vec![(
            "a".to_owned(),
            Expr::FieldPath(fp1("Bool")),
        )]));
        assert!(matches!(
            attr_val_as_type_expr(&expr_rec).map(|t| t.base),
            Some(BaseType::Record { .. })
        ));
        let attr_rec = AttrVal::Record(vec![(
            "b".to_owned(),
            AttrVal::Expr(Expr::FieldPath(fp1("Uuid"))),
        )]);
        assert!(matches!(
            attr_val_as_type_expr(&attr_rec).map(|t| t.base),
            Some(BaseType::Record { .. })
        ));
        assert!(
            attr_val_as_type_expr(&AttrVal::Expr(Expr::Literal(Literal::Bool(true)))).is_none()
        );

        // `op_value_as_type_expr` across all OpValue arms.
        let ty = TypeExpr {
            base: BaseType::Bool,
            optional: false,
        };
        assert!(op_value_as_type_expr(&OpValue::Type(ty)).is_some());
        assert!(op_value_as_type_expr(&OpValue::AttrVal(attr_rec.clone())).is_some());
        assert!(op_value_as_type_expr(&OpValue::Expr(Expr::FieldPath(fp1("Uuid")))).is_some());
        assert!(
            op_value_as_type_expr(&OpValue::Paths(vec![Path {
                segments: vec!["Bool".to_owned()],
            }]))
            .is_some()
        );
        assert!(
            op_value_as_type_expr(&OpValue::Attrs(vec![AttrItem::Positional(
                attr_rec.clone()
            )]))
            .is_some()
        );
        assert!(
            op_value_as_type_expr(&OpValue::Attrs(vec![AttrItem::Named {
                key: AttrKey::Word("k".to_owned()),
                value: attr_rec.clone(),
            }]))
            .is_none()
        );
        assert!(op_value_as_type_expr(&OpValue::Word("x".to_owned())).is_none());

        // `op_value_to_attr_val` across all OpValue arms.
        assert!(op_value_to_attr_val(&OpValue::AttrVal(attr_rec), 0, "t").is_ok());
        assert!(op_value_to_attr_val(&OpValue::Expr(Expr::FieldPath(fp1("x"))), 0, "t").is_ok());
        assert!(
            op_value_to_attr_val(
                &OpValue::Paths(vec![Path {
                    segments: vec!["a".to_owned()],
                }]),
                0,
                "t",
            )
            .is_ok()
        );
        assert!(op_value_to_attr_val(&OpValue::Word("w".to_owned()), 0, "t").is_ok());
        assert!(op_value_to_attr_val(&OpValue::RawText("hi".to_owned()), 0, "t").is_ok());
        assert!(
            op_value_to_attr_val(
                &OpValue::Type(TypeExpr {
                    base: BaseType::Bool,
                    optional: false,
                }),
                0,
                "t",
            )
            .is_err()
        );
    }
}
