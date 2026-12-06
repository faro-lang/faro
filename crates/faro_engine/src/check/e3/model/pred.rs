//! Sigma predicate lowering, symbol resolution, and constant-expression evaluation for `v0.2` `E3`.

use std::collections::BTreeSet;

use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BinaryOp, Expr, FieldPath, Literal, Path, RangeSpec, UnaryOp,
};

use crate::check::e0_resolve::{ResolvedCatalog, SymbolKind, visibility_helpers::is_visible};

use super::helpers::parse_i8_bound;
use super::{Builder, CmpOp, SigmaPred};

/// Extracts a top-level `input.<param>.<field> == true` (or `true == input.<param>.<field>`)
/// [`SigmaPred::InputBoolFact`] predicate.
pub(super) fn extract_input_bool_fact(expr: &Expr) -> Option<SigmaPred> {
    if let Expr::Binary {
        op: BinaryOp::Eq,
        left,
        right,
    } = strip_parens(expr)
    {
        extract_input_bool_fact_sides(left, right)
    } else {
        None
    }
}

fn extract_input_param_ref(expr: &Expr) -> Option<(String, Option<String>)> {
    if let Expr::FieldPath(fp) = strip_parens(expr)
        && fp.path.segments.as_slice() == ["input"]
        && (fp.fields.len() == 1 || fp.fields.len() == 2)
    {
        Some((fp.fields[0].clone(), fp.fields.get(1).cloned()))
    } else {
        None
    }
}

fn compile_counter_rhs(m_idx: usize, c_idx: usize, op: CmpOp, rhs: &Expr) -> SigmaPred {
    if let Some(val_i128) = eval_const_int(rhs)
        && let Ok(val) = i8::try_from(val_i128)
    {
        return SigmaPred::CounterCmp {
            machine_idx: m_idx,
            counter_idx: c_idx,
            op,
            value: val,
        };
    }
    if let Some((param, field)) = extract_input_param_ref(rhs) {
        return SigmaPred::CounterParamCmp {
            machine_idx: m_idx,
            counter_idx: c_idx,
            op,
            param,
            field,
        };
    }
    SigmaPred::Unsupported("counter_range_cap")
}

fn extract_input_bool_fact_sides(left: &Expr, right: &Expr) -> Option<SigmaPred> {
    let extract_fact = |path_side: &Expr, lit_side: &Expr| -> Option<SigmaPred> {
        if matches!(unwrap_const_lit(lit_side), Some(Literal::Bool(true)))
            && let Expr::FieldPath(fp) = strip_parens(path_side)
            && fp.path.segments.as_slice() == ["input"]
            && fp.fields.len() == 2
        {
            Some(SigmaPred::InputBoolFact {
                param: fp.fields[0].clone(),
                field: fp.fields[1].clone(),
            })
        } else {
            None
        }
    };
    extract_fact(left, right).or_else(|| extract_fact(right, left))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PredRole {
    Assertion,
    GuardPos,
    GuardNeg,
}

impl PredRole {
    const fn flip(self) -> Self {
        match self {
            Self::Assertion => Self::Assertion,
            Self::GuardPos => Self::GuardNeg,
            Self::GuardNeg => Self::GuardPos,
        }
    }

    fn abstract_data_leaf(self) -> SigmaPred {
        match self {
            Self::GuardPos => SigmaPred::True,
            Self::GuardNeg => SigmaPred::Not(Box::new(SigmaPred::True)),
            Self::Assertion => SigmaPred::Unsupported("unsupported_predicate"),
        }
    }
}

impl Builder<'_> {
    pub(super) fn compile_pred(
        &self,
        ns: &str,
        owner_comp: Option<&str>,
        default_machine: Option<usize>,
        expr: &Expr,
        role: PredRole,
    ) -> SigmaPred {
        match expr {
            Expr::Paren(inner) => self.compile_pred(ns, owner_comp, default_machine, inner, role),
            Expr::Unary {
                op: UnaryOp::Not,
                expr: inner,
            } => SigmaPred::Not(Box::new(self.compile_pred(
                ns,
                owner_comp,
                default_machine,
                inner,
                role.flip(),
            ))),
            Expr::Binary {
                op: BinaryOp::And,
                left,
                right,
            } => SigmaPred::And(
                Box::new(self.compile_pred(ns, owner_comp, default_machine, left, role)),
                Box::new(self.compile_pred(ns, owner_comp, default_machine, right, role)),
            ),
            Expr::Binary {
                op: BinaryOp::Or,
                left,
                right,
            } => SigmaPred::Or(
                Box::new(self.compile_pred(ns, owner_comp, default_machine, left, role)),
                Box::new(self.compile_pred(ns, owner_comp, default_machine, right, role)),
            ),
            Expr::Binary {
                op: BinaryOp::Implies,
                left,
                right,
            } => SigmaPred::Implies(
                Box::new(self.compile_pred(ns, owner_comp, default_machine, left, role.flip())),
                Box::new(self.compile_pred(ns, owner_comp, default_machine, right, role)),
            ),
            Expr::Obligation { any_active, target } => self.resolve_obligation(ns, target).map_or(
                SigmaPred::Unsupported("unresolved_obligation"),
                |o_idx| SigmaPred::ObligationActive {
                    obligation_idx: o_idx,
                    any_actor: *any_active,
                },
            ),
            Expr::InRange { expr: lhs, range } => {
                self.compile_in_range(ns, owner_comp, default_machine, lhs, range, role)
            }
            Expr::InList { expr: lhs, items } => {
                self.compile_in_list(ns, owner_comp, lhs, items, role)
            }
            Expr::Binary { op, left, right } => {
                self.compile_comparison(ns, owner_comp, default_machine, *op, left, right, role)
            }
            Expr::Literal(Literal::Bool(true)) => SigmaPred::True,
            Expr::Literal(Literal::Bool(false)) => SigmaPred::Not(Box::new(SigmaPred::True)),
            other => {
                if role != PredRole::Assertion && self.is_abstract_data_plane_expr(ns, other) {
                    role.abstract_data_leaf()
                } else {
                    SigmaPred::Unsupported("unsupported_predicate")
                }
            }
        }
    }

    fn compile_in_range(
        &self,
        ns: &str,
        owner_comp: Option<&str>,
        default_machine: Option<usize>,
        lhs: &Expr,
        range: &RangeSpec,
        role: PredRole,
    ) -> SigmaPred {
        if let Some((m_idx, c_idx)) = self.resolve_counter_ref(ns, owner_comp, default_machine, lhs)
        {
            let mut cap = None;
            let lo = parse_i8_bound(range.lo.as_deref(), 0, &mut cap);
            let hi = parse_i8_bound(range.hi.as_deref(), i8::MAX, &mut cap);
            if let Some(reason) = cap {
                return SigmaPred::Unsupported(reason);
            }
            return SigmaPred::CounterInRange {
                machine_idx: m_idx,
                counter_idx: c_idx,
                lo,
                hi,
            };
        }
        if let Some(v) = eval_const_in_range(lhs, range) {
            return if v {
                SigmaPred::True
            } else {
                SigmaPred::Not(Box::new(SigmaPred::True))
            };
        }
        if role != PredRole::Assertion && self.is_abstract_data_plane_expr(ns, lhs) {
            role.abstract_data_leaf()
        } else {
            SigmaPred::Unsupported("unsupported_predicate")
        }
    }

    fn compile_in_list(
        &self,
        ns: &str,
        owner_comp: Option<&str>,
        lhs: &Expr,
        items: &[Literal],
        role: PredRole,
    ) -> SigmaPred {
        if let Some(m_idx) = self.resolve_machine_state_ref(ns, owner_comp, lhs) {
            let mut states = Vec::new();
            for lit in items {
                if let Literal::Tag(t) = lit
                    && let Some(pos) = self.machines[m_idx]
                        .states
                        .iter()
                        .position(|s| s == t)
                        .and_then(|i| u8::try_from(i).ok())
                {
                    states.push(pos);
                } else {
                    return SigmaPred::Unsupported("unresolved_state_tag");
                }
            }
            return SigmaPred::MachineStateIn {
                machine_idx: m_idx,
                states,
            };
        }
        if let Some(v) = eval_const_in_list(lhs, items) {
            return if v {
                SigmaPred::True
            } else {
                SigmaPred::Not(Box::new(SigmaPred::True))
            };
        }
        if role != PredRole::Assertion && self.is_abstract_data_plane_expr(ns, lhs) {
            role.abstract_data_leaf()
        } else {
            SigmaPred::Unsupported("unsupported_predicate")
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn compile_comparison(
        &self,
        ns: &str,
        owner_comp: Option<&str>,
        default_machine: Option<usize>,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        role: PredRole,
    ) -> SigmaPred {
        let cmp = match op {
            BinaryOp::Eq => CmpOp::Eq,
            BinaryOp::Ne => CmpOp::Ne,
            BinaryOp::Lt => CmpOp::Lt,
            BinaryOp::Le => CmpOp::Le,
            BinaryOp::Gt => CmpOp::Gt,
            BinaryOp::Ge => CmpOp::Ge,
            _ => {
                return if role != PredRole::Assertion
                    && self.is_data_plane_expr(ns, left)
                    && self.is_data_plane_expr(ns, right)
                    && (self.has_data_plane_ref(ns, left) || self.has_data_plane_ref(ns, right))
                {
                    role.abstract_data_leaf()
                } else {
                    SigmaPred::Unsupported("unsupported_predicate")
                };
            }
        };
        if let Some(m_idx) = self.resolve_machine_state_ref(ns, owner_comp, left) {
            if let Some(Literal::Tag(tag)) = unwrap_const_lit(right)
                && let Some(st) = self.machines[m_idx]
                    .states
                    .iter()
                    .position(|s| s == tag)
                    .and_then(|i| u8::try_from(i).ok())
            {
                let pred = SigmaPred::MachineStateEq {
                    machine_idx: m_idx,
                    state: st,
                };
                return match cmp {
                    CmpOp::Eq => pred,
                    CmpOp::Ne => SigmaPred::Not(Box::new(pred)),
                    _ => SigmaPred::Unsupported("unsupported_predicate"),
                };
            }
            return SigmaPred::Unsupported("unresolved_state_tag");
        }
        if let Some((m_idx, c_idx)) =
            self.resolve_counter_ref(ns, owner_comp, default_machine, left)
        {
            return compile_counter_rhs(m_idx, c_idx, cmp, right);
        }
        if let Some((m_idx, c_idx)) =
            self.resolve_counter_ref(ns, owner_comp, default_machine, right)
        {
            return compile_counter_rhs(m_idx, c_idx, cmp.flip(), left);
        }
        // Generic data-plane verified guards: `input.<param>.<field> == true`.
        if cmp == CmpOp::Eq
            && let Some(fact) = extract_input_bool_fact_sides(left, right)
        {
            return fact;
        }
        if let Some(v) = eval_const_cmp(cmp, left, right) {
            return if v {
                SigmaPred::True
            } else {
                SigmaPred::Not(Box::new(SigmaPred::True))
            };
        }
        if role != PredRole::Assertion
            && self.is_data_plane_expr(ns, left)
            && self.is_data_plane_expr(ns, right)
            && (self.has_data_plane_ref(ns, left) || self.has_data_plane_ref(ns, right))
        {
            role.abstract_data_leaf()
        } else {
            SigmaPred::Unsupported("unsupported_predicate")
        }
    }

    fn is_abstract_data_plane_expr(&self, ns: &str, expr: &Expr) -> bool {
        self.is_data_plane_expr(ns, expr) && self.has_data_plane_ref(ns, expr)
    }

    fn has_data_plane_ref(&self, ns: &str, expr: &Expr) -> bool {
        match expr {
            Expr::Literal(_) | Expr::Obligation { .. } | Expr::Record(_) => false,
            Expr::Paren(inner)
            | Expr::Some(inner)
            | Expr::Unary { expr: inner, .. }
            | Expr::InRange { expr: inner, .. }
            | Expr::InList { expr: inner, .. } => self.has_data_plane_ref(ns, inner),
            Expr::Binary { left, right, .. } => {
                self.has_data_plane_ref(ns, left) || self.has_data_plane_ref(ns, right)
            }
            Expr::FieldPath(fp) => matches!(
                fp.path.segments.first().map(String::as_str),
                Some("input" | "result")
            ),
            Expr::Call { callee, args } => {
                let is_root = matches!(
                    callee.path.segments.first().map(String::as_str),
                    Some("input" | "result")
                );
                let is_extern_fn = resolve_visible_item(self.resolved, ns, &callee.path)
                    .and_then(|(tns, tname)| {
                        self.resolved
                            .symbols
                            .get(&tns)
                            .and_then(|tbl| tbl.get(&tname))
                    })
                    .is_some_and(|sym| sym.kind == SymbolKind::ExternFn);
                is_root
                    || is_extern_fn
                    || args.iter().any(|a| match a {
                        AttrItem::Positional(AttrVal::Expr(e))
                        | AttrItem::Named {
                            value: AttrVal::Expr(e),
                            ..
                        } => self.has_data_plane_ref(ns, e),
                        _ => false,
                    })
            }
        }
    }

    fn is_data_plane_expr(&self, ns: &str, expr: &Expr) -> bool {
        match expr {
            Expr::Literal(_) => true,
            Expr::Paren(inner) | Expr::Some(inner) | Expr::Unary { expr: inner, .. } => {
                self.is_data_plane_expr(ns, inner)
            }
            Expr::Binary { left, right, .. } => {
                self.is_data_plane_expr(ns, left) && self.is_data_plane_expr(ns, right)
            }
            Expr::InRange { expr, .. } | Expr::InList { expr, .. } => {
                self.is_data_plane_expr(ns, expr)
            }
            Expr::FieldPath(fp) => matches!(
                fp.path.segments.first().map(String::as_str),
                Some("input" | "result")
            ),
            Expr::Call { callee, args } => {
                let is_builtin = callee.fields.is_empty()
                    && callee.path.segments.len() == 1
                    && matches!(
                        callee.path.segments[0].as_str(),
                        "min"
                            | "max"
                            | "abs"
                            | "len"
                            | "len_bytes"
                            | "len_codepoints"
                            | "unwrap_or"
                            | "is_some"
                            | "is_none"
                            | "div_floor"
                            | "div_trunc"
                            | "mod_euclid"
                    );
                let is_extern_fn = resolve_visible_item(self.resolved, ns, &callee.path)
                    .and_then(|(tns, tname)| {
                        self.resolved
                            .symbols
                            .get(&tns)
                            .and_then(|tbl| tbl.get(&tname))
                    })
                    .is_some_and(|sym| sym.kind == SymbolKind::ExternFn);
                (is_builtin || is_extern_fn)
                    && args.iter().all(|a| match a {
                        AttrItem::Positional(AttrVal::Expr(e))
                        | AttrItem::Named {
                            value: AttrVal::Expr(e),
                            ..
                        } => self.is_data_plane_expr(ns, e),
                        _ => false,
                    })
            }
            Expr::Obligation { .. } | Expr::Record(_) => false,
        }
    }

    pub(super) fn resolve_via_port(
        &self,
        ns: &str,
        owner_comp: Option<&str>,
        via: &FieldPath,
    ) -> Option<usize> {
        if let Some(ps) = self.resolved.resolve_port(ns, via)
            && (ps.ns == ns || is_visible(&ps.vis, &ps.ns, ns))
            && let Some(&idx) = self
                .port_idx
                .get(&format!("{}::{}.{}", ps.ns, ps.comp, ps.name))
        {
            return Some(idx);
        }
        if let Some(comp_name) = owner_comp
            && via.fields.is_empty()
            && via.path.segments.len() == 1
        {
            let pname = &via.path.segments[0];
            return self
                .port_idx
                .get(&format!("{ns}::{comp_name}.{pname}"))
                .copied();
        }
        None
    }

    pub(super) fn resolve_machine_fp(&self, ns: &str, fp: &FieldPath) -> Option<usize> {
        self.resolve_machine_fp_in_comp(ns, None, fp)
    }

    pub(super) fn resolve_machine_fp_in_comp(
        &self,
        ns: &str,
        owner_comp: Option<&str>,
        fp: &FieldPath,
    ) -> Option<usize> {
        if let Some(sum) = self.resolved.resolve_machine(ns, fp)
            && (sum.ns == ns || is_visible(&sum.effective_vis, &sum.ns, ns))
        {
            let fqn = sum.owner_comp.as_ref().map_or_else(
                || format!("{}::{}", sum.ns, sum.name),
                |c| format!("{}::{c}.{}", sum.ns, sum.name),
            );
            if let Some(&idx) = self.machine_idx.get(&fqn) {
                return Some(idx);
            }
        }
        if let Some(comp_name) = owner_comp
            && fp.fields.is_empty()
            && fp.path.segments.len() == 1
        {
            let mname = &fp.path.segments[0];
            return self
                .machine_idx
                .get(&format!("{ns}::{comp_name}.{mname}"))
                .copied();
        }
        None
    }

    pub(super) fn resolve_machine_state_ref(
        &self,
        ns: &str,
        owner_comp: Option<&str>,
        expr: &Expr,
    ) -> Option<usize> {
        let Expr::FieldPath(fp) = strip_parens(expr) else {
            return None;
        };
        if fp.fields.last().map(String::as_str) != Some("state") {
            return None;
        }
        let machine_fp = FieldPath {
            path: fp.path.clone(),
            fields: fp.fields[..fp.fields.len() - 1].to_vec(),
        };
        self.resolve_machine_fp_in_comp(ns, owner_comp, &machine_fp)
    }

    pub(super) fn resolve_counter_ref(
        &self,
        ns: &str,
        owner_comp: Option<&str>,
        default_machine: Option<usize>,
        expr: &Expr,
    ) -> Option<(usize, usize)> {
        let Expr::FieldPath(fp) = strip_parens(expr) else {
            return None;
        };
        if !fp.fields.is_empty() {
            let cname = fp.fields.last()?;
            let machine_fp = FieldPath {
                path: fp.path.clone(),
                fields: fp.fields[..fp.fields.len() - 1].to_vec(),
            };
            if let Some(m_idx) = self.resolve_machine_fp_in_comp(ns, owner_comp, &machine_fp)
                && let Some(c_idx) = self.machines[m_idx]
                    .counters
                    .iter()
                    .position(|c| &c.name == cname)
            {
                return Some((m_idx, c_idx));
            }
        }
        if fp.fields.is_empty()
            && fp.path.segments.len() == 1
            && let Some(m_idx) = default_machine
        {
            let cname = &fp.path.segments[0];
            let c_idx = self.machines[m_idx]
                .counters
                .iter()
                .position(|c| &c.name == cname)?;
            return Some((m_idx, c_idx));
        }
        None
    }

    pub(super) fn resolve_lock(&self, ns: &str, path: &Path) -> Option<usize> {
        let (lns, lname) = resolve_visible_item(self.resolved, ns, path)?;
        self.lock_idx.get(&format!("{lns}::{lname}")).copied()
    }

    pub(super) fn resolve_obligation(&self, ns: &str, path: &Path) -> Option<usize> {
        let (ons, oname) = resolve_visible_item(self.resolved, ns, path)?;
        self.obl_idx.get(&format!("{ons}::{oname}")).copied()
    }

    pub(super) fn resolve_obligations_checked(
        &self,
        ns: &str,
        paths: &[Path],
        unsupported: &mut Option<&'static str>,
    ) -> Vec<usize> {
        let mut out = Vec::new();
        for p in paths {
            if let Some(id) = self.resolve_obligation(ns, p) {
                out.push(id);
            } else {
                unsupported.get_or_insert("unresolved_obligation");
            }
        }
        out
    }

    pub(super) fn resolve_fqn(&self, ns: &str, path: &Path) -> String {
        if let Some((tns, tname)) = self.resolved.resolve_item(ns, path) {
            format!("{tns}::{tname}")
        } else {
            format!("{ns}::{}", path.segments.join("::"))
        }
    }
}

pub(super) fn resolve_visible_item(
    resolved: &ResolvedCatalog,
    ns: &str,
    path: &Path,
) -> Option<(String, String)> {
    let (tns, tname) = resolved.resolve_item(ns, path)?;
    if tns == ns
        || resolved
            .item_visibility(&tns, &tname)
            .is_some_and(|dv| is_visible(dv, &tns, ns))
    {
        Some((tns, tname))
    } else {
        None
    }
}

fn strip_parens(mut expr: &Expr) -> &Expr {
    while let Expr::Paren(inner) = expr {
        expr = inner;
    }
    expr
}

fn unwrap_const_lit(expr: &Expr) -> Option<&Literal> {
    match strip_parens(expr) {
        Expr::Literal(lit) => Some(lit),
        _ => None,
    }
}

fn parse_const_i128(raw: &str) -> Option<i128> {
    raw.replace('_', "").parse::<i128>().ok()
}

fn eval_const_int(expr: &Expr) -> Option<i128> {
    match expr {
        Expr::Literal(Literal::Int(raw)) => parse_const_i128(raw),
        Expr::Paren(inner) => eval_const_int(inner),
        Expr::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => eval_const_int(inner)?.checked_neg(),
        _ => None,
    }
}

fn eval_const_cmp(op: CmpOp, left: &Expr, right: &Expr) -> Option<bool> {
    if let (Some(av), Some(bv)) = (eval_const_int(left), eval_const_int(right)) {
        return Some(match op {
            CmpOp::Eq => av == bv,
            CmpOp::Ne => av != bv,
            CmpOp::Lt => av < bv,
            CmpOp::Le => av <= bv,
            CmpOp::Gt => av > bv,
            CmpOp::Ge => av >= bv,
        });
    }
    let (l, r) = (unwrap_const_lit(left)?, unwrap_const_lit(right)?);
    match (l, r) {
        (Literal::Bool(a), Literal::Bool(b)) => match op {
            CmpOp::Eq => Some(a == b),
            CmpOp::Ne => Some(a != b),
            _ => None,
        },
        (Literal::Tag(a), Literal::Tag(b)) | (Literal::Str(a), Literal::Str(b)) => match op {
            CmpOp::Eq => Some(a == b),
            CmpOp::Ne => Some(a != b),
            _ => None,
        },
        _ => None,
    }
}

fn eval_const_in_list(lhs: &Expr, items: &[Literal]) -> Option<bool> {
    if let Some(av) = eval_const_int(lhs) {
        return Some(items.iter().any(|it| match it {
            Literal::Int(b) => parse_const_i128(b) == Some(av),
            _ => false,
        }));
    }
    let l = unwrap_const_lit(lhs)?;
    Some(items.iter().any(|it| l == it))
}

fn eval_const_in_range(lhs: &Expr, range: &RangeSpec) -> Option<bool> {
    let val = eval_const_int(lhs)?;
    let lo_ok = match range.lo.as_deref() {
        Some(lo) => val >= parse_const_i128(lo)?,
        None => true,
    };
    let hi_ok = match range.hi.as_deref() {
        Some(hi) => val <= parse_const_i128(hi)?,
        None => true,
    };
    Some(lo_ok && hi_ok)
}

/// Parses `retry(on: ['Tag', ...], max_attempts: N)` (`max_attempts` defaults to `2` per `03` §4).
pub(super) fn parse_step_retry(retry: Option<&[AttrItem]>) -> (BTreeSet<String>, u8) {
    let mut retry_env = BTreeSet::new();
    let Some(retry_attrs) = retry else {
        return (retry_env, 1);
    };
    let mut max_attempts = 2u8;
    for item in retry_attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = item
        {
            if k == "on" {
                if let AttrVal::List { items, .. } = value {
                    for v in items {
                        if let AttrVal::Expr(Expr::Literal(Literal::Tag(t))) = v {
                            retry_env.insert(t.clone());
                        }
                    }
                }
            } else if k == "max_attempts"
                && let AttrVal::Expr(Expr::Literal(Literal::Int(raw))) = value
            {
                max_attempts = raw.replace('_', "").parse::<u8>().unwrap_or(2).max(1);
            }
        }
    }
    (retry_env, max_attempts)
}
