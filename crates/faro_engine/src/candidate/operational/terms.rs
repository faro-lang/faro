//! A missing payload, a structured value and an optional scalar have
//! distinct representations. Only a literal None lacks a payload.
use super::{BTreeMap, DeclId, Op, Range, Result, THEORY};
use crate::candidate::identity::Kind;
use std::rc::Rc;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sort {
    Bool,
    Int,
    Tag,
    Void,
    Record,
    Absent,
}
#[derive(Clone)]
pub(super) struct Term {
    pub(super) sort: Sort,
    pub(super) code: String,
    pub(super) interval: Option<Range>,
    pub(super) present: Option<String>,
    pub(super) fields: Option<Rc<BTreeMap<String, Self>>>,
    pub(super) owner: Option<DeclId>,
}
impl Term {
    pub(super) fn plain(code: impl Into<String>) -> Self {
        Self {
            sort: Sort::Bool,
            code: code.into(),
            interval: None,
            present: None,
            fields: None,
            owner: None,
        }
    }
    pub(super) fn integer(code: String, range: Range) -> Self {
        Self {
            sort: Sort::Int,
            code,
            interval: Some(range),
            present: None,
            fields: None,
            owner: None,
        }
    }
    pub(super) fn scalar(&self) -> Result<&str> {
        if self.present.is_some()
            || !matches!(self.sort, Sort::Int | Sort::Bool | Sort::Tag)
            || self
                .owner
                .as_ref()
                .is_some_and(|id| id.kind() != Kind::Schema)
        {
            return Err(THEORY);
        }
        Ok(&self.code)
    }
    pub(super) fn expansion(&self) -> usize {
        let terms = |code: &str| code.split_ascii_whitespace().count();
        let base = terms(&self.code) + self.present.as_deref().map_or(0, terms);
        self.fields.as_ref().map_or(base, |fields| {
            base + 1
                + fields
                    .values()
                    .map(|field| 4 + field.expansion())
                    .sum::<usize>()
        })
    }
    pub(super) fn boolean(&self) -> Result<&str> {
        if self.sort != Sort::Bool {
            return Err(THEORY);
        }
        self.scalar()
    }
    pub(super) fn compatible(&self, rhs: &Self) -> Result<()> {
        if self.sort != rhs.sort {
            return Err(THEORY);
        }
        match (&self.owner, &rhs.owner) {
            (a, b) if a == b => Ok(()),
            (Some(id), None) | (None, Some(id)) if id.kind() == Kind::Schema => Ok(()),
            _ => Err(THEORY),
        }
    }
    fn equality(&self, rhs: &Self, ne: bool) -> Result<String> {
        let p = self.present.as_deref().unwrap_or("true");
        let q = rhs.present.as_deref().unwrap_or("true");
        let op = if ne { "distinct" } else { "=" };
        if self.sort == Sort::Absent || rhs.sort == Sort::Absent {
            return Ok(format!("({op} {p} {q})"));
        }
        self.compatible(rhs)?;
        let payload = match (&self.fields, &rhs.fields) {
            (None, None) => format!("({op} {} {})", self.code, rhs.code),
            (Some(a), Some(b)) if a.len() == b.len() => {
                let mut code = String::from(if ne { "(or false" } else { "(and true" });
                for (key, t) in a.iter() {
                    code.push(' ');
                    code.push_str(&t.equality(b.get(key).ok_or(THEORY)?, ne)?);
                }
                code.push(')');
                code
            }
            _ => return Err(THEORY),
        };
        Ok(if self.present.is_none() && rhs.present.is_none() {
            payload
        } else if ne {
            format!("(or (distinct {p} {q}) (and {p} {payload}))")
        } else {
            format!("(and (= {p} {q}) (=> {p} {payload}))")
        })
    }
    pub(super) fn fallback(mut self, other: Self) -> Result<Self> {
        if self.sort == Sort::Absent {
            return Ok(other);
        }
        if other.sort == Sort::Absent || self.present.is_none() {
            return Ok(self);
        }
        self.compatible(&other)?;
        if self.fields.is_some() || other.fields.is_some() || self.owner != other.owner {
            return Err(THEORY);
        }
        let p = self.present.take().ok_or(THEORY)?;
        self.code = format!("(ite {p} {} {})", self.code, other.code);
        self.present = other.present.map(|q| format!("(or {p} {q})"));
        self.interval = self
            .interval
            .zip(other.interval)
            .map(|((a, b), (c, d))| (a.min(c), b.max(d)));
        Ok(self)
    }
    pub(super) fn binary(self, op: Op, rhs: &Self) -> Result<Self> {
        if matches!(op, Op::Eq | Op::Ne) {
            return self.equality(rhs, op == Op::Ne).map(Self::plain);
        }
        self.compatible(rhs)?;
        self.scalar()?;
        rhs.scalar()?;
        let expected = if matches!(op, Op::And | Op::Or | Op::Implies) {
            Sort::Bool
        } else {
            Sort::Int
        };
        if self.sort != expected {
            return Err(THEORY);
        }
        let op_name = match op {
            Op::Add => "+",
            Op::Sub => "-",
            Op::Eq | Op::Ne | Op::Mul => return Err(THEORY),
            Op::Gt => ">",
            Op::Ge => ">=",
            Op::Lt => "<",
            Op::Le => "<=",
            Op::And => "and",
            Op::Or => "or",
            Op::Implies => "=>",
        };
        let code = format!("({op_name} {} {})", self.code, rhs.code);
        if matches!(op, Op::Add | Op::Sub) {
            let (a, b) = self.interval.ok_or(THEORY)?;
            let (c, d) = rhs.interval.ok_or(THEORY)?;
            let range = if op == Op::Add {
                (a.checked_add(c), b.checked_add(d))
            } else {
                (a.checked_sub(d), b.checked_sub(c))
            };
            return Ok(Self::integer(
                code,
                (range.0.ok_or(THEORY)?, range.1.ok_or(THEORY)?),
            ));
        }
        Ok(Self::plain(code))
    }
}

/// Presence follows only from facts required on this path. In particular,
/// one disjunct of a true disjunction proves nothing about the other.
pub(super) fn assume(expr: &Expr, truth: bool, known: &mut BTreeSet<String>) -> Vec<String> {
    let mut pending = vec![(expr, truth)];
    let mut added = vec![];
    while let Some((e, truth)) = pending.pop() {
        let mut field = match e {
            Expr::Paren(inner) => {
                pending.push((inner, truth));
                continue;
            }
            Expr::Unary {
                op: UnaryOp::Not,
                expr: inner,
            } => {
                pending.push((inner, !truth));
                continue;
            }
            Expr::Binary { op, left, right }
                if matches!((op, truth), (Op::And, true) | (Op::Or | Op::Implies, false)) =>
            {
                pending.push((left, *op != Op::Or));
                pending.push((right, truth));
                continue;
            }
            Expr::Binary { op, left, right }
                if (*op == Op::Ne && truth) || (*op == Op::Eq && !truth) =>
            {
                match (left.as_ref(), right.as_ref()) {
                    (Expr::Literal(Literal::None), x) | (x, Expr::Literal(Literal::None)) => x,
                    _ => continue,
                }
            }
            Expr::Call { callee, args }
                if callee.fields.is_empty()
                    && callee.path.segments.as_slice()
                        == [if truth { "is_some" } else { "is_none" }] =>
            {
                let Ok(args) = values::arguments(args) else {
                    continue;
                };
                let [x] = args.as_slice() else {
                    continue;
                };
                *x
            }
            _ => continue,
        };
        while let Expr::Paren(inner) = field {
            field = inner;
        }
        if let Expr::FieldPath(path) = field {
            let name = path
                .path
                .segments
                .iter()
                .chain(&path.fields)
                .cloned()
                .collect::<Vec<_>>()
                .join(".");
            if known.insert(name.clone()) {
                added.push(name);
            }
        }
    }
    added
}
use super::{Expr, Literal, UnaryOp, values};
use std::collections::BTreeSet;
