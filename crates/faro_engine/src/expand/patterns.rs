//! `std::props` expansions and shared `v0.2` AST attribute/port mutation helpers.

use faro_syntax::diag::Span;
use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BaseType, BinaryOp, Expr, FieldPath, Literal, OblMod, OkChannel,
    OutcomeSpec, Path, PatternCall, PortBody, PortDecl, ReturnsBlock, TypeExpr, UnaryOp,
};

/// Expands `bounded_counter(comp.Machine.counter, lo..hi)` into a conjunction of bounds.
#[must_use]
pub fn expand_bounded_counter(pat: &PatternCall) -> Option<Expr> {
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

/// Expands `no_active_obligations([Obl1, Obl2, ...])` into `!obligation.active(Obl1) && ...`.
#[must_use]
pub fn expand_no_active_obligations(pat: &PatternCall) -> Option<Expr> {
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

/// Expands `require_states(comp.Machine: 'State', ...)` into `comp.Machine.state == 'State' && ...`.
#[must_use]
pub fn expand_require_states_args(args: &[AttrItem]) -> Option<Expr> {
    let mut parts = Vec::new();
    for item in args {
        let AttrItem::Named { key, value } = item else {
            return None;
        };
        let tag = attr_val_as_tag(value)?;
        let mut fp = match key {
            AttrKey::Word(w) => FieldPath {
                path: simple_path(w),
                fields: Vec::new(),
            },
            AttrKey::FieldPath(fp) => fp.clone(),
        };
        fp.fields.push("state".to_owned());
        parts.push(Expr::Binary {
            op: BinaryOp::Eq,
            left: Box::new(Expr::FieldPath(fp)),
            right: Box::new(Expr::Literal(Literal::Tag(tag))),
        });
    }
    conjoin(parts)
}

/// Expands `conservation_table(cols: [...], rows: [[..., *, ...]], or_escalated: Obl?)`.
#[must_use]
pub fn expand_conservation_table(pat: &PatternCall) -> Option<Expr> {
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
                AttrVal::Wildcard | AttrVal::Spread(_) | AttrVal::Record(_) | AttrVal::Range(_) => {
                }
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

/// Joins expressions with `&&`.
#[must_use]
pub fn conjoin(parts: Vec<Expr>) -> Option<Expr> {
    parts.into_iter().reduce(|acc, rhs| Expr::Binary {
        op: BinaryOp::And,
        left: Box::new(acc),
        right: Box::new(rhs),
    })
}

/// Joins expressions with `||`.
#[must_use]
pub fn disjoin(parts: Vec<Expr>) -> Option<Expr> {
    parts.into_iter().reduce(|acc, rhs| Expr::Binary {
        op: BinaryOp::Or,
        left: Box::new(acc),
        right: Box::new(rhs),
    })
}

/// Finds a named attribute value by simple word key.
#[must_use]
pub fn find_named<'a>(items: &'a [AttrItem], key: &str) -> Option<&'a AttrVal> {
    items.iter().find_map(|item| match item {
        AttrItem::Named {
            key: AttrKey::Word(w),
            value,
        } if w == key => Some(value),
        _ => None,
    })
}

/// Extracts a [`FieldPath`] from a positional attribute item.
#[must_use]
pub fn positional_field_path(item: &AttrItem) -> Option<FieldPath> {
    match item {
        AttrItem::Positional(val) => attr_val_as_field_path(val),
        AttrItem::Named { .. } => None,
    }
}

/// Extracts a pure `Path` (no trailing `.field` projections) from an [`AttrVal`].
#[must_use]
pub fn attr_val_as_path(val: &AttrVal) -> Option<Path> {
    match val {
        AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => Some(fp.path.clone()),
        _ => None,
    }
}

/// Extracts a [`FieldPath`] from an [`AttrVal`].
#[must_use]
pub fn attr_val_as_field_path(val: &AttrVal) -> Option<FieldPath> {
    match val {
        AttrVal::Expr(Expr::FieldPath(fp)) => Some(fp.clone()),
        _ => None,
    }
}

/// Extracts a list of [`Path`]s from either a single path or a bracketed list.
#[must_use]
pub fn attr_val_as_paths(val: &AttrVal) -> Vec<Path> {
    match val {
        AttrVal::List { items, .. } => items.iter().filter_map(attr_val_as_path).collect(),
        _ => attr_val_as_path(val).into_iter().collect(),
    }
}

/// Extracts a single `'Tag'` literal from an [`AttrVal`].
#[must_use]
pub fn attr_val_as_tag(val: &AttrVal) -> Option<String> {
    match val {
        AttrVal::Expr(Expr::Literal(Literal::Tag(t))) => Some(t.clone()),
        _ => None,
    }
}

/// Extracts a single simple identifier word from an [`AttrVal`].
#[must_use]
pub fn attr_val_simple_word(val: &AttrVal) -> Option<&str> {
    if let AttrVal::Expr(Expr::FieldPath(fp)) = val
        && fp.fields.is_empty()
        && fp.path.segments.len() == 1
    {
        return Some(fp.path.segments[0].as_str());
    }
    None
}

/// Parses a `two_phase_lease` operation argument (`port` or `port(empty_err: 'T', dup_err: 'T')`).
#[must_use]
pub fn extract_lease_op(val: &AttrVal) -> Option<(FieldPath, Option<String>, Option<String>)> {
    match val {
        AttrVal::Expr(Expr::Call { callee, args }) => {
            let empty_err = find_named(args, "empty_err")
                .or_else(|| find_named(args, "expired_err"))
                .and_then(attr_val_as_tag);
            let dup_err = find_named(args, "dup_err").and_then(attr_val_as_tag);
            Some((callee.clone(), empty_err, dup_err))
        }
        AttrVal::Expr(Expr::FieldPath(fp)) => Some((fp.clone(), None, None)),
        _ => None,
    }
}

/// Appends an `env_err` tag to `port.body.returns.env_err` if not already present.
pub fn add_port_env_err(port: &mut PortDecl, tag: String, span: Span) {
    let returns = ensure_port_returns(port, span);
    let list = returns.env_err.get_or_insert_with(Vec::new);
    if !list.iter().any(|o| o.tag == tag) {
        list.push(OutcomeSpec {
            tag,
            guard: None,
            obl_mods: Vec::new(),
            span,
        });
    }
}

/// Appends an [`OblMod`] onto `port.body.returns.ok` (creating `ok: void` if absent).
pub fn add_port_ok_obl_mod(port: &mut PortDecl, obl_mod: OblMod, span: Span) {
    let returns = ensure_port_returns(port, span);
    let ok = returns.ok.get_or_insert_with(|| OkChannel {
        ty: TypeExpr {
            base: BaseType::Void,
            optional: false,
        },
        guard: None,
        obl_mods: Vec::new(),
        span,
    });
    ok.obl_mods.push(obl_mod);
}

/// Ensures `port.body.returns` exists and returns a mutable reference to it.
pub fn ensure_port_returns(port: &mut PortDecl, span: Span) -> &mut ReturnsBlock {
    let body = port.body.get_or_insert_with(|| PortBody {
        requires_comments: Vec::new(),
        requires: None,
        returns_comments: Vec::new(),
        returns: None,
        ensures_comments: Vec::new(),
        ensures: None,
        trailing_comments: Vec::new(),
        span,
    });
    body.returns.get_or_insert_with(|| ReturnsBlock {
        ok_comments: Vec::new(),
        ok: Some(OkChannel {
            ty: TypeExpr {
                base: BaseType::Void,
                optional: false,
            },
            guard: None,
            obl_mods: Vec::new(),
            span,
        }),
        logic_err_comments: Vec::new(),
        logic_err: None,
        env_err_comments: Vec::new(),
        env_err: None,
        trailing_comments: Vec::new(),
        span,
    })
}

/// Appends items to a named bracket list attribute `[key: [...]]` (or creates it if missing).
pub fn append_bracket_list_attr(attrs: &mut Vec<AttrItem>, key: &str, new_items: Vec<AttrVal>) {
    for attr in attrs.iter_mut() {
        if let AttrItem::Named {
            key: AttrKey::Word(w),
            value: AttrVal::List { items, .. },
        } = attr
            && w == key
        {
            for item in new_items {
                if !items.contains(&item) {
                    items.push(item);
                }
            }
            return;
        }
    }
    attrs.push(named_attr(
        key,
        AttrVal::List {
            items: new_items,
            fat_arrow: None,
        },
    ));
}

/// Sets or replaces a named bracket attribute `[key: value]`.
pub fn set_bracket_named_attr(attrs: &mut Vec<AttrItem>, key: &str, value: AttrVal) {
    for attr in attrs.iter_mut() {
        if let AttrItem::Named {
            key: AttrKey::Word(w),
            value: existing,
        } = attr
            && w == key
        {
            *existing = value;
            return;
        }
    }
    attrs.push(named_attr(key, value));
}

/// Adds a positional flag attribute (e.g. `[compensation]` or `[pure]`) if not already present.
pub fn add_bracket_flag_attr(attrs: &mut Vec<AttrItem>, flag: &str) {
    let exists = attrs
        .iter()
        .any(|a| matches!(a, AttrItem::Positional(val) if attr_val_simple_word(val) == Some(flag)));
    if !exists {
        attrs.push(AttrItem::Positional(AttrVal::Expr(Expr::FieldPath(
            simple_field_path(flag),
        ))));
    }
}

/// Builds a named [`AttrItem`] with a simple word key.
#[must_use]
pub fn named_attr(key: &str, value: AttrVal) -> AttrItem {
    AttrItem::Named {
        key: AttrKey::Word(key.to_owned()),
        value,
    }
}

/// Builds a single-segment [`Path`].
#[must_use]
pub fn simple_path(name: &str) -> Path {
    Path {
        segments: vec![name.to_owned()],
    }
}

/// Builds a single-segment [`FieldPath`] with no field projections.
#[must_use]
pub fn simple_field_path(name: &str) -> FieldPath {
    FieldPath {
        path: simple_path(name),
        fields: Vec::new(),
    }
}

/// Read a literal cell, including an explicitly negative integer.
#[cfg(feature = "m9-stage")]
pub(crate) fn cell_literal(value: &AttrVal) -> Option<Literal> {
    match value {
        AttrVal::Expr(Expr::Literal(l)) => Some(l.clone()),
        AttrVal::Expr(Expr::Unary {
            op: UnaryOp::Neg,
            expr,
        }) => {
            let Expr::Literal(Literal::Int(digits)) = expr.as_ref() else {
                return None;
            };
            Some(Literal::Int(format!("-{digits}")))
        }
        _ => None,
    }
}
