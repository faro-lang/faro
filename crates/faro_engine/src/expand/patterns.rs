//! `std::props` / `std::patterns` expansions and shared AST attribute helpers.

use crate::syntax::ast::{
    AtomicSpec, Attr, AttrItem, AttrKey, AttrVal, BinaryOp, Effect, Expr, FieldPath, Literal,
    MachineMember, Path, PatternCall, PortClause, Ref, TransitionKind, TransitionRule,
    TransitionTarget, UnaryOp, ViaKind,
};

pub(super) fn expand_stutter_on_err(attr: &Attr) -> Vec<MachineMember> {
    let mut out = Vec::new();
    for item in attr.args.as_deref().unwrap_or(&[]) {
        if let AttrItem::Named {
            key: AttrKey::Outcome(fp, tag),
            value,
        } = item
        {
            let from = attr_val_as_tags(value);
            if !from.is_empty() {
                out.push(MachineMember::Transition(TransitionRule {
                    name: None,
                    from,
                    kind: TransitionKind::Normal {
                        to: TransitionTarget::SelfState,
                        via_kind: ViaKind::Err,
                        via: Ref {
                            field_path: fp.clone(),
                            tag: Some(tag.clone()),
                        },
                        guard: None,
                        deltas: Vec::new(),
                        inhibited_under: Vec::new(),
                    },
                }));
            }
        }
    }
    out
}

pub(super) fn expand_bounded_counter(pat: &PatternCall) -> Option<Expr> {
    let AttrItem::Positional(AttrVal::Expr(counter_expr)) = pat.args.first()? else {
        return None;
    };
    let AttrItem::Positional(AttrVal::Range(range)) = pat.args.get(1)? else {
        return None;
    };
    let mut parts = Vec::new();
    if let Some(lo) = &range.lo {
        parts.push(Expr::Binary {
            op: BinaryOp::Ge,
            left: Box::new(counter_expr.clone()),
            right: Box::new(Expr::Literal(Literal::Int(lo.clone()))),
        });
    }
    if let Some(hi) = &range.hi {
        parts.push(Expr::Binary {
            op: BinaryOp::Le,
            left: Box::new(counter_expr.clone()),
            right: Box::new(Expr::Literal(Literal::Int(hi.clone()))),
        });
    }
    conjoin(parts)
}

pub(super) fn expand_no_active_obligations(pat: &PatternCall) -> Option<Expr> {
    let paths = match pat.args.first()? {
        AttrItem::Positional(val) => attr_val_as_paths(val),
        AttrItem::Named { .. } => return None,
    };
    let parts: Vec<Expr> = paths
        .into_iter()
        .map(|target| Expr::Unary {
            op: UnaryOp::Not,
            expr: Box::new(Expr::Obligation {
                any_active: false,
                target,
            }),
        })
        .collect();
    conjoin(parts)
}

pub(super) fn expand_require_states(pat: &PatternCall) -> Option<Expr> {
    let mut parts = Vec::new();
    for item in &pat.args {
        if let AttrItem::Named {
            key: AttrKey::Word(machine),
            value,
        } = item
            && let Some(tag) = attr_val_as_tag(value)
        {
            parts.push(Expr::Binary {
                op: BinaryOp::Eq,
                left: Box::new(Expr::Ref(Ref {
                    field_path: FieldPath {
                        path: simple_path(machine),
                        fields: vec!["state".to_owned()],
                    },
                    tag: None,
                })),
                right: Box::new(Expr::Literal(Literal::Tag(tag))),
            });
        }
    }
    conjoin(parts)
}

pub(super) fn expand_conservation_table(pat: &PatternCall) -> Option<Expr> {
    let cols = match find_named(&pat.args, "cols")? {
        AttrVal::List { items, .. } => items
            .iter()
            .filter_map(|v| match v {
                AttrVal::Expr(e) => Some(e.clone()),
                _ => None,
            })
            .collect::<Vec<_>>(),
        _ => return None,
    };
    let AttrVal::List { items: rows, .. } = find_named(&pat.args, "rows")? else {
        return None;
    };

    let mut row_exprs = Vec::new();
    for row in rows {
        let AttrVal::List { items: cells, .. } = row else {
            continue;
        };
        let mut cell_preds = Vec::new();
        for (col, cell) in cols.iter().zip(cells.iter()) {
            match cell {
                AttrVal::List { items, .. } => {
                    let lits: Vec<Literal> = items
                        .iter()
                        .filter_map(|v| match v {
                            AttrVal::Expr(Expr::Literal(l)) => Some(l.clone()),
                            _ => None,
                        })
                        .collect();
                    cell_preds.push(Expr::InList {
                        expr: Box::new(col.clone()),
                        items: lits,
                    });
                }
                AttrVal::Expr(e) => {
                    cell_preds.push(Expr::Binary {
                        op: BinaryOp::Eq,
                        left: Box::new(col.clone()),
                        right: Box::new(e.clone()),
                    });
                }
                _ => {}
            }
        }
        if let Some(conj) = conjoin(cell_preds) {
            row_exprs.push(Expr::Paren(Box::new(conj)));
        }
    }

    if let Some(esc) = find_named(&pat.args, "or_escalated").and_then(attr_val_as_path) {
        row_exprs.push(Expr::Obligation {
            any_active: true,
            target: esc,
        });
    }
    disjoin(row_exprs)
}

pub(super) fn conjoin(parts: Vec<Expr>) -> Option<Expr> {
    parts.into_iter().reduce(|acc, rhs| Expr::Binary {
        op: BinaryOp::And,
        left: Box::new(acc),
        right: Box::new(rhs),
    })
}

pub(super) fn disjoin(parts: Vec<Expr>) -> Option<Expr> {
    parts.into_iter().reduce(|acc, rhs| Expr::Binary {
        op: BinaryOp::Or,
        left: Box::new(acc),
        right: Box::new(rhs),
    })
}

pub(super) fn find_named<'a>(items: &'a [AttrItem], key: &str) -> Option<&'a AttrVal> {
    items.iter().find_map(|item| match item {
        AttrItem::Named {
            key: AttrKey::Word(w),
            value,
        } if w == key => Some(value),
        _ => None,
    })
}

pub(super) fn positional_path(item: &AttrItem) -> Option<Path> {
    match item {
        AttrItem::Positional(val) => attr_val_as_path(val),
        AttrItem::Named { .. } => None,
    }
}

pub(super) fn attr_val_as_path(val: &AttrVal) -> Option<Path> {
    match val {
        AttrVal::Expr(Expr::Ref(r)) if r.field_path.fields.is_empty() && r.tag.is_none() => {
            Some(r.field_path.path.clone())
        }
        _ => None,
    }
}

pub(super) fn attr_val_as_ref(val: &AttrVal) -> Option<Ref> {
    match val {
        AttrVal::Expr(Expr::Ref(r)) => Some(r.clone()),
        _ => None,
    }
}

pub(super) fn attr_val_as_paths(val: &AttrVal) -> Vec<Path> {
    match val {
        AttrVal::List { items, .. } => items.iter().filter_map(attr_val_as_path).collect(),
        _ => attr_val_as_path(val).into_iter().collect(),
    }
}

pub(super) fn attr_val_as_tag(val: &AttrVal) -> Option<String> {
    match val {
        AttrVal::Expr(Expr::Literal(Literal::Tag(t))) => Some(t.clone()),
        _ => None,
    }
}

pub(super) fn attr_val_as_tags(val: &AttrVal) -> Vec<String> {
    match val {
        AttrVal::List { items, .. } => items.iter().filter_map(attr_val_as_tag).collect(),
        _ => attr_val_as_tag(val).into_iter().collect(),
    }
}

pub(super) fn extract_lease_op(val: &AttrVal) -> Option<(Ref, Option<String>, Option<String>)> {
    match val {
        AttrVal::Expr(Expr::Call { callee, args }) => {
            let empty_err = find_named(args, "empty_err")
                .or_else(|| find_named(args, "expired_err"))
                .and_then(attr_val_as_tag);
            let dup_err = find_named(args, "dup_err").and_then(attr_val_as_tag);
            Some((callee.clone(), empty_err, dup_err))
        }
        AttrVal::Expr(Expr::Ref(r)) => Some((r.clone(), None, None)),
        _ => None,
    }
}

pub(super) fn add_env_tag(clauses: &mut Vec<PortClause>, tag: String) {
    for clause in clauses.iter_mut() {
        if let PortClause::Env(tags) = clause {
            if !tags.contains(&tag) {
                tags.push(tag);
            }
            return;
        }
    }
    clauses.push(PortClause::Env(vec![tag]));
}

pub(super) fn add_effects(clauses: &mut Vec<PortClause>, new_effs: Vec<Effect>) {
    for clause in clauses.iter_mut() {
        if let PortClause::Effects(effs) = clause {
            for e in new_effs {
                if !effs.contains(&e) {
                    effs.push(e);
                }
            }
            return;
        }
    }
    clauses.push(PortClause::Effects(new_effs));
}

pub(super) fn set_atomic(clauses: &mut Vec<PortClause>, spec: AtomicSpec) {
    for clause in clauses.iter_mut() {
        if let PortClause::Atomic(existing) = clause {
            *existing = spec;
            return;
        }
    }
    clauses.push(PortClause::Atomic(spec));
}

pub(super) fn simple_path(name: &str) -> Path {
    Path {
        segments: vec![name.to_owned()],
    }
}

pub(super) fn simple_ref(name: &str) -> Ref {
    Ref {
        field_path: FieldPath {
            path: simple_path(name),
            fields: Vec::new(),
        },
        tag: None,
    }
}

pub(super) fn with_tag(r: &Ref, tag: &str) -> Ref {
    Ref {
        field_path: r.field_path.clone(),
        tag: Some(tag.to_owned()),
    }
}
