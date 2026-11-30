//! Sigma predicate lowering, symbol resolution, and constant-expression evaluation for `E3`.

use std::collections::BTreeSet;

use crate::check::e0_resolve::{ResolvedCatalog, SymbolKind};
use crate::syntax::ast::{AttrItem, AttrKey, AttrVal, BinaryOp, Expr, Literal, UnaryOp};

use super::helpers::parse_i8_bound;
use super::{Builder, CmpOp, SigmaPred};

impl Builder<'_> {
    pub(super) fn compile_pred(
        &self,
        ns: &str,
        default_machine: Option<usize>,
        expr: &Expr,
    ) -> SigmaPred {
        match expr {
            Expr::Paren(inner) => self.compile_pred(ns, default_machine, inner),
            Expr::Unary {
                op: UnaryOp::Not,
                expr: inner,
            } => SigmaPred::Not(Box::new(self.compile_pred(ns, default_machine, inner))),
            Expr::Binary {
                op: BinaryOp::And,
                left,
                right,
            } => SigmaPred::And(
                Box::new(self.compile_pred(ns, default_machine, left)),
                Box::new(self.compile_pred(ns, default_machine, right)),
            ),
            Expr::Binary {
                op: BinaryOp::Or,
                left,
                right,
            } => SigmaPred::Or(
                Box::new(self.compile_pred(ns, default_machine, left)),
                Box::new(self.compile_pred(ns, default_machine, right)),
            ),
            Expr::Binary {
                op: BinaryOp::Implies,
                left,
                right,
            } => SigmaPred::Implies(
                Box::new(self.compile_pred(ns, default_machine, left)),
                Box::new(self.compile_pred(ns, default_machine, right)),
            ),
            Expr::Obligation { any_active, target } => self.resolve_obligation(ns, target).map_or(
                SigmaPred::Unsupported("unresolved_obligation"),
                |o_idx| SigmaPred::ObligationActive {
                    obligation_idx: o_idx,
                    any_actor: *any_active,
                },
            ),
            Expr::InRange { expr: lhs, range } => {
                self.compile_in_range(ns, default_machine, lhs, range)
            }
            Expr::InList { expr: lhs, items } => self.compile_in_list(ns, lhs, items),
            Expr::Binary { op, left, right } => {
                self.compile_comparison(ns, default_machine, *op, left, right)
            }
            Expr::Literal(Literal::Bool(true)) => SigmaPred::True,
            Expr::Literal(Literal::Bool(false)) => SigmaPred::Not(Box::new(SigmaPred::True)),
            other => {
                if self.is_abstract_data_plane_expr(ns, other) {
                    SigmaPred::True
                } else {
                    SigmaPred::Unsupported("unsupported_predicate")
                }
            }
        }
    }

    pub(super) fn compile_in_range(
        &self,
        ns: &str,
        default_machine: Option<usize>,
        lhs: &Expr,
        range: &crate::syntax::ast::RangeSpec,
    ) -> SigmaPred {
        if let Some((m_idx, c_idx)) = self.resolve_counter_ref(ns, default_machine, lhs) {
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
        if self.is_abstract_data_plane_expr(ns, lhs) {
            SigmaPred::True
        } else {
            SigmaPred::Unsupported("unsupported_predicate")
        }
    }

    pub(super) fn compile_in_list(&self, ns: &str, lhs: &Expr, items: &[Literal]) -> SigmaPred {
        if let Some(m_idx) = self.resolve_machine_state_ref(ns, lhs) {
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
        if self.is_abstract_data_plane_expr(ns, lhs) {
            SigmaPred::True
        } else {
            SigmaPred::Unsupported("unsupported_predicate")
        }
    }

    pub(super) fn compile_comparison(
        &self,
        ns: &str,
        default_machine: Option<usize>,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
    ) -> SigmaPred {
        let cmp = match op {
            BinaryOp::Eq => CmpOp::Eq,
            BinaryOp::Ne => CmpOp::Ne,
            BinaryOp::Lt => CmpOp::Lt,
            BinaryOp::Le => CmpOp::Le,
            BinaryOp::Gt => CmpOp::Gt,
            BinaryOp::Ge => CmpOp::Ge,
            _ => {
                return if self.is_data_plane_expr(ns, left)
                    && self.is_data_plane_expr(ns, right)
                    && (self.has_data_plane_ref(ns, left) || self.has_data_plane_ref(ns, right))
                {
                    SigmaPred::True
                } else {
                    SigmaPred::Unsupported("unsupported_predicate")
                };
            }
        };
        if let Some(m_idx) = self.resolve_machine_state_ref(ns, left) {
            if let Expr::Literal(Literal::Tag(tag)) = right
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
        if let Some((m_idx, c_idx)) = self.resolve_counter_ref(ns, default_machine, left) {
            if let Expr::Literal(Literal::Int(raw)) = right
                && let Ok(val) = raw.replace('_', "").parse::<i8>()
            {
                return SigmaPred::CounterCmp {
                    machine_idx: m_idx,
                    counter_idx: c_idx,
                    op: cmp,
                    value: val,
                };
            }
            return SigmaPred::Unsupported("counter_range_cap");
        }
        // Generic data-plane verified guards: `in.<param>.<field> == true`.
        if cmp == CmpOp::Eq
            && let Expr::Ref(r) = left
            && r.field_path.path.segments.first().map(String::as_str) == Some("in")
            && r.field_path.fields.len() == 2
            && matches!(right, Expr::Literal(Literal::Bool(true)))
        {
            return SigmaPred::InputBoolFact {
                param: r.field_path.fields[0].clone(),
                field: r.field_path.fields[1].clone(),
            };
        }
        if let Some(v) = eval_const_cmp(cmp, left, right) {
            return if v {
                SigmaPred::True
            } else {
                SigmaPred::Not(Box::new(SigmaPred::True))
            };
        }
        if self.is_data_plane_expr(ns, left)
            && self.is_data_plane_expr(ns, right)
            && (self.has_data_plane_ref(ns, left) || self.has_data_plane_ref(ns, right))
        {
            SigmaPred::True
        } else {
            SigmaPred::Unsupported("unsupported_predicate")
        }
    }

    pub(super) fn is_abstract_data_plane_expr(&self, ns: &str, expr: &Expr) -> bool {
        self.is_data_plane_expr(ns, expr) && self.has_data_plane_ref(ns, expr)
    }

    pub(super) fn has_data_plane_ref(&self, ns: &str, expr: &Expr) -> bool {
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
            Expr::Ref(r) => matches!(
                r.field_path.path.segments.first().map(String::as_str),
                Some("in" | "out" | "req")
            ),
            Expr::Call { callee, args } => {
                let is_root = matches!(
                    callee.field_path.path.segments.first().map(String::as_str),
                    Some("in" | "out" | "req")
                );
                let is_spec_fn = resolve_visible_item(self.resolved, ns, &callee.field_path.path)
                    .and_then(|(tns, tname)| {
                        self.resolved
                            .symbols
                            .get(&tns)
                            .and_then(|tbl| tbl.get(&tname))
                    })
                    .is_some_and(|sym| sym.kind == SymbolKind::SpecFn);
                is_root
                    || is_spec_fn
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

    pub(super) fn is_data_plane_expr(&self, ns: &str, expr: &Expr) -> bool {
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
            Expr::Ref(r) => matches!(
                r.field_path.path.segments.first().map(String::as_str),
                Some("in" | "out" | "req")
            ),
            Expr::Call { callee, args } => {
                let is_builtin = matches!(
                    callee.field_path.path.segments.first().map(String::as_str),
                    Some(
                        "in" | "out"
                            | "req"
                            | "min"
                            | "max"
                            | "abs"
                            | "len"
                            | "len_bytes"
                            | "len_chars"
                            | "unwrap_or"
                    )
                );
                let is_spec_fn = resolve_visible_item(self.resolved, ns, &callee.field_path.path)
                    .and_then(|(tns, tname)| {
                        self.resolved
                            .symbols
                            .get(&tns)
                            .and_then(|tbl| tbl.get(&tname))
                    })
                    .is_some_and(|sym| sym.kind == SymbolKind::SpecFn);
                (is_builtin || is_spec_fn)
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
        comp_name: &str,
        via: &crate::syntax::ast::Ref,
    ) -> Option<usize> {
        if let Some(ps) = self.resolved.resolve_port(ns, via)
            && (ps.ns == ns || crate::query::is_visible_to(&ps.vis, &ps.ns, ns))
            && let Some(&idx) = self
                .port_idx
                .get(&format!("{}::{}.{}", ps.ns, ps.comp, ps.name))
        {
            return Some(idx);
        }
        if via.field_path.fields.is_empty() && via.field_path.path.segments.len() == 1 {
            let pname = &via.field_path.path.segments[0];
            return self
                .port_idx
                .get(&format!("{ns}::{comp_name}.{pname}"))
                .copied();
        }
        None
    }

    pub(super) fn resolve_machine(
        &self,
        ns: &str,
        path: &crate::syntax::ast::Path,
    ) -> Option<usize> {
        let (m_ns, m_name) = resolve_visible_item(self.resolved, ns, path)?;
        self.machine_idx.get(&format!("{m_ns}::{m_name}")).copied()
    }

    pub(super) fn resolve_comp_machine(
        &self,
        ns: &str,
        comp_path: &crate::syntax::ast::Path,
        mname: &str,
    ) -> Option<usize> {
        let (cns, cname) = resolve_visible_item(self.resolved, ns, comp_path)?;
        if !self
            .resolved
            .symbols
            .get(&cns)
            .and_then(|t| t.get(&cname))
            .is_some_and(|s| s.kind == SymbolKind::Component)
        {
            return None;
        }
        let (owner, vis) = self.resolved.machines.get(&cns)?.get(mname)?;
        if owner == &cname && (cns == ns || crate::query::is_visible_to(vis, &cns, ns)) {
            return self.machine_idx.get(&format!("{cns}::{mname}")).copied();
        }
        None
    }

    pub(super) fn resolve_slots_machine(
        &self,
        ns: &str,
        r: &crate::syntax::ast::Ref,
    ) -> Option<usize> {
        match r.field_path.fields.as_slice() {
            [] => self.resolve_machine(ns, &r.field_path.path),
            [mname] => self.resolve_comp_machine(ns, &r.field_path.path, mname),
            _ => None,
        }
    }

    pub(super) fn resolve_machine_state_ref(&self, ns: &str, expr: &Expr) -> Option<usize> {
        let Expr::Ref(r) = expr else { return None };
        match r.field_path.fields.as_slice() {
            [f] if f == "state" => self.resolve_machine(ns, &r.field_path.path),
            [mname, f] if f == "state" => self.resolve_comp_machine(ns, &r.field_path.path, mname),
            _ => None,
        }
    }

    pub(super) fn resolve_counter_ref(
        &self,
        ns: &str,
        default_machine: Option<usize>,
        expr: &Expr,
    ) -> Option<(usize, usize)> {
        let Expr::Ref(r) = expr else { return None };
        if r.field_path.fields.len() == 1 {
            let m_idx = self.resolve_machine(ns, &r.field_path.path)?;
            let cname = &r.field_path.fields[0];
            let c_idx = self.machines[m_idx]
                .counters
                .iter()
                .position(|c| &c.name == cname)?;
            return Some((m_idx, c_idx));
        }
        if r.field_path.fields.len() == 2 {
            let m_idx =
                self.resolve_comp_machine(ns, &r.field_path.path, &r.field_path.fields[0])?;
            let cname = &r.field_path.fields[1];
            let c_idx = self.machines[m_idx]
                .counters
                .iter()
                .position(|c| &c.name == cname)?;
            return Some((m_idx, c_idx));
        }
        if r.field_path.fields.is_empty()
            && r.field_path.path.segments.len() == 1
            && let Some(m_idx) = default_machine
        {
            let cname = &r.field_path.path.segments[0];
            let c_idx = self.machines[m_idx]
                .counters
                .iter()
                .position(|c| &c.name == cname)?;
            return Some((m_idx, c_idx));
        }
        None
    }

    pub(super) fn resolve_lock(&self, ns: &str, path: &crate::syntax::ast::Path) -> Option<usize> {
        let (lns, lname) = resolve_visible_item(self.resolved, ns, path)?;
        self.lock_idx.get(&format!("{lns}::{lname}")).copied()
    }

    pub(super) fn resolve_obligation(
        &self,
        ns: &str,
        path: &crate::syntax::ast::Path,
    ) -> Option<usize> {
        let (ons, oname) = resolve_visible_item(self.resolved, ns, path)?;
        self.obl_idx.get(&format!("{ons}::{oname}")).copied()
    }

    pub(super) fn resolve_obligations_checked(
        &self,
        ns: &str,
        paths: &[crate::syntax::ast::Path],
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

    pub(super) fn resolve_fqn(&self, ns: &str, path: &crate::syntax::ast::Path) -> String {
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
    path: &crate::syntax::ast::Path,
) -> Option<(String, String)> {
    let (tns, tname) = resolved.resolve_item(ns, path)?;
    if tns == ns
        || resolved
            .item_visibility(&tns, &tname)
            .is_some_and(|dv| crate::query::is_visible_to(dv, &tns, ns))
    {
        Some((tns, tname))
    } else {
        None
    }
}

pub(super) fn unwrap_const_lit(expr: &Expr) -> Option<&Literal> {
    match expr {
        Expr::Literal(lit) => Some(lit),
        Expr::Paren(inner) => unwrap_const_lit(inner),
        _ => None,
    }
}

pub(super) fn parse_const_i128(raw: &str) -> Option<i128> {
    raw.replace('_', "").parse::<i128>().ok()
}

pub(super) fn eval_const_int(expr: &Expr) -> Option<i128> {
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

pub(super) fn eval_const_cmp(op: CmpOp, left: &Expr, right: &Expr) -> Option<bool> {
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

pub(super) fn eval_const_in_list(lhs: &Expr, items: &[Literal]) -> Option<bool> {
    if let Some(av) = eval_const_int(lhs) {
        return Some(items.iter().any(|it| match it {
            Literal::Int(b) => parse_const_i128(b) == Some(av),
            _ => false,
        }));
    }
    let l = unwrap_const_lit(lhs)?;
    Some(items.iter().any(|it| l == it))
}

pub(super) fn eval_const_in_range(
    lhs: &Expr,
    range: &crate::syntax::ast::RangeSpec,
) -> Option<bool> {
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

pub(super) fn parse_step_retry(retry: Option<&[AttrItem]>) -> (BTreeSet<String>, u8) {
    let mut retry_env = BTreeSet::new();
    let mut max_attempts = 1u8;
    if let Some(retry_attrs) = retry {
        for item in retry_attrs {
            if let AttrItem::Named {
                key: AttrKey::Word(k),
                value,
            } = item
            {
                if k == "env" {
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
                    max_attempts = raw.replace('_', "").parse::<u8>().unwrap_or(1).max(1);
                }
            }
        }
    }
    (retry_env, max_attempts)
}
