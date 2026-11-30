//! `E2a` pure-Rust static type, nullability, interval, and contract checker.
//!
//! Zero external dependencies and 100% deterministic. Checks:
//! - `E_NESTED_OPTION` (`T??` across aliases)
//! - `E_NULLABILITY_LEAK` (`T?` passed to non-null `T` without narrowing)
//! - `E_NONLINEAR_ARITH` (`x * y` with two non-constant operands)
//! - `E_POSSIBLE_DIV_BY_ZERO` (`/` or `%` whose divisor interval includes `0`)
//! - `E_STATE_IN_DATA_ENSURES` (`ensures_ok` asserting `<Machine>.state`)
//! - `E_CONTRACT_MISMATCH` (call-site interval mismatch and port `ok_when`/`ensures_ok` realizability)
//! - `E_UNMAPPED_INPUT` (missing required port parameters at flow step callsites)

mod eval;
mod flows;
mod on_invoke;
mod on_invoke_eval;
mod on_invoke_expr;
mod ports;
mod refine;

use std::collections::BTreeMap;

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{
    BaseType, CompMemberKind, Expr, MachineKind, MachineMember, NamedTypeProj, Param, PortBodyItem,
    PortDecl, SchemaDecl, SchemaMember, SpecFnDecl, TopEntryKind, TypeDecl, TypeExpr, TypeRhs,
};

use flows::check_flows_e2a;
pub(crate) use on_invoke_expr::{
    expr_equiv_norm, extract_on_invoke_data_conjuncts, is_pure_in_or_builtin_expr,
};
use ports::check_ports_e2a;
use refine::{parse_i128, refine_out_from_exprs};
pub(crate) use refine::{parse_interval, refine_in_params_all};

/// Exact integer interval `[lo, hi]` with open-ended bounds represented by `None` (`-inf` / `+inf`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interval {
    pub lo: Option<i128>,
    pub hi: Option<i128>,
}

impl Interval {
    #[must_use]
    pub const fn new(lo: Option<i128>, hi: Option<i128>) -> Self {
        Self { lo, hi }
    }

    #[must_use]
    pub const fn unbounded() -> Self {
        Self { lo: None, hi: None }
    }

    #[must_use]
    pub const fn point(v: i128) -> Self {
        Self {
            lo: Some(v),
            hi: Some(v),
        }
    }

    #[must_use]
    pub const fn is_const(self) -> bool {
        matches!((self.lo, self.hi), (Some(l), Some(h)) if l == h)
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        matches!((self.lo, self.hi), (Some(l), Some(h)) if l > h)
    }

    #[must_use]
    pub const fn contains_zero(self) -> bool {
        let lo_le_zero = match self.lo {
            Some(l) => l <= 0,
            None => true,
        };
        let hi_ge_zero = match self.hi {
            Some(h) => h >= 0,
            None => true,
        };
        lo_le_zero && hi_ge_zero
    }

    #[must_use]
    pub const fn is_subset_of(self, other: Self) -> bool {
        if self.is_empty() {
            return true;
        }
        let lo_ok = match (self.lo, other.lo) {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some(a), Some(b)) => a >= b,
        };
        let hi_ok = match (self.hi, other.hi) {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some(a), Some(b)) => a <= b,
        };
        lo_ok && hi_ok
    }

    #[must_use]
    pub fn intersect(self, other: Self) -> Self {
        let lo = match (self.lo, other.lo) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        let hi = match (self.hi, other.hi) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        Self { lo, hi }
    }

    #[must_use]
    pub fn hull(self, other: Self) -> Self {
        let lo = match (self.lo, other.lo) {
            (Some(a), Some(b)) => Some(a.min(b)),
            _ => None,
        };
        let hi = match (self.hi, other.hi) {
            (Some(a), Some(b)) => Some(a.max(b)),
            _ => None,
        };
        Self { lo, hi }
    }
}

pub(super) fn fmt_interval(iv: Interval) -> String {
    let lo = iv.lo.map_or_else(|| "-inf".to_owned(), |v| v.to_string());
    let hi = iv.hi.map_or_else(|| "+inf".to_owned(), |v| v.to_string());
    format!("{lo}..={hi}")
}

/// Normalized static type information for an expression, parameter, or record field.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct TypeInfo {
    pub optional: bool,
    /// `true` when this optional value is known to be `Some(...)` (guaranteed non-`None`).
    pub known_some: bool,
    /// `true` when this non-optional value is concretely resolved/narrowed to be non-`None`
    /// (as opposed to `TypeInfo::default()` for unmodeled `SpecFn` calls / `opaque` types).
    pub(crate) known_non_null: bool,
    pub int_range: Option<Interval>,
    /// `true` when an explicit integer range bound, literal, or arithmetic operation exceeds `i128`.
    pub(crate) int_bound_overflow: bool,
    /// `true` when the resolved base type is `Bool`.
    pub(crate) is_bool: bool,
    /// Resolved enum variant tags in declaration order when the base type is `Enum[...]`.
    pub(crate) enum_tags: Option<Vec<String>>,
    /// `true` when `fields` represents the exact known field set of a record/`Row`/`Pick` type.
    pub(crate) fields_exact: bool,
    /// `true` when alias resolution hit the depth cap (`depth > 8`) or a named type/schema failed
    /// to resolve (preserved through `Option<T>` / `T?`).
    pub(crate) unresolved_or_truncated: bool,
    pub fields: BTreeMap<String, Self>,
}

impl TypeInfo {
    pub(crate) fn unresolved() -> Self {
        Self {
            unresolved_or_truncated: true,
            ..Self::default()
        }
    }
}

/// Returns `true` if `info` or any nested record field contains an `i128` integer bound overflow.
#[must_use]
pub(crate) fn type_info_has_int_overflow(info: &TypeInfo) -> bool {
    info.int_bound_overflow || info.fields.values().any(type_info_has_int_overflow)
}

/// Returns `true` if `info` is non-optional and statically uninhabited (empty `Int(lo..hi)` with
/// `lo > hi`, empty `Enum[]`, or a non-optional record containing an uninhabited field).
#[must_use]
pub(crate) fn type_info_is_uninhabited(info: &TypeInfo) -> bool {
    !info.optional
        && (info.int_range.is_some_and(Interval::is_empty)
            || info.enum_tags.as_ref().is_some_and(Vec::is_empty)
            || info.fields.values().any(type_info_is_uninhabited))
}

/// Witness for an unrealizable port contract (`requires ∧ ok_when ⇏ ∃out. ensures_ok`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealizabilityFinding {
    pub rel_path: String,
    pub port_fqn: String,
    pub core: Vec<String>,
}

/// Witness for a violated `on invoke` data-contract invariant (`requires ⇏ data(inv)`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnInvokeFinding {
    pub rel_path: String,
    pub port_fqn: String,
    pub invariant_fqn: String,
    pub core: Vec<String>,
}

/// Result of running `E2a` static interval, nullability, and contract analysis.
#[derive(Debug, Clone, Default)]
pub struct E2Report {
    pub diagnostics: Vec<(String, Diagnostic)>,
    pub realizability_findings: Vec<RealizabilityFinding>,
    pub on_invoke_findings: Vec<OnInvokeFinding>,
}

pub(crate) struct TypeIndex<'a> {
    pub(crate) catalog: &'a Catalog,
    pub(crate) resolved: &'a ResolvedCatalog,
    pub(crate) types: BTreeMap<(String, String), &'a TypeDecl>,
    pub(crate) schemas: BTreeMap<(String, String), &'a SchemaDecl>,
    spec_fns: BTreeMap<(String, String), &'a SpecFnDecl>,
    pub(crate) ports: BTreeMap<(String, String, String), (&'a PortDecl, Span, String)>,
}

#[derive(Clone, Copy)]
struct ExprCtx<'a, 'b> {
    idx: &'b TypeIndex<'a>,
    ns: &'b str,
    env: &'b BTreeMap<String, TypeInfo>,
}

/// Runs all pure-Rust `E2a` checks deterministically across an expanded [`Catalog`].
#[must_use]
pub fn check_e2a(catalog: &Catalog, resolved: &ResolvedCatalog) -> E2Report {
    let idx = build_type_index(catalog, resolved);
    let mut report = E2Report::default();

    check_nested_options(&idx, &mut report);
    check_declared_int_overflows(&idx, &mut report);
    check_ports_e2a(&idx, &mut report);
    on_invoke::check_on_invoke_e2a(&idx, &mut report);
    check_flows_e2a(&idx, &mut report);

    report
}

pub(crate) fn build_type_index<'a>(
    catalog: &'a Catalog,
    resolved: &'a ResolvedCatalog,
) -> TypeIndex<'a> {
    let mut types = BTreeMap::new();
    let mut schemas = BTreeMap::new();
    let mut spec_fns = BTreeMap::new();
    let mut ports = BTreeMap::new();

    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Type(t) => {
                    types.insert((ns.clone(), t.name.clone()), t);
                }
                TopEntryKind::Schema(s) => {
                    schemas.insert((ns.clone(), s.name.clone()), s);
                }
                TopEntryKind::SpecFn(sf) => {
                    spec_fns.insert((ns.clone(), sf.name.clone()), sf);
                }
                TopEntryKind::Component(c) => {
                    for m in &c.members {
                        if let CompMemberKind::Port(p) = &m.kind {
                            ports.insert(
                                (ns.clone(), c.name.clone(), p.name.clone()),
                                (p, entry.span, cf.rel_path.clone()),
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }

    TypeIndex {
        catalog,
        resolved,
        types,
        schemas,
        spec_fns,
        ports,
    }
}

impl TypeIndex<'_> {
    pub(crate) fn resolve_type_expr(&self, ns: &str, ty: &TypeExpr, depth: u8) -> TypeInfo {
        if depth > 8 {
            return TypeInfo {
                optional: ty.optional || matches!(ty.base, BaseType::Option(_)),
                ..TypeInfo::unresolved()
            };
        }
        let mut info = match &ty.base {
            BaseType::Bool => TypeInfo {
                known_non_null: true,
                is_bool: true,
                ..TypeInfo::default()
            },
            BaseType::Enum(tags) => TypeInfo {
                known_non_null: true,
                enum_tags: Some(tags.clone()),
                ..TypeInfo::default()
            },
            BaseType::Int(range) => {
                let (int_range, int_bound_overflow) = parse_interval(range.as_ref());
                TypeInfo {
                    known_non_null: true,
                    int_range,
                    int_bound_overflow,
                    ..TypeInfo::default()
                }
            }
            BaseType::Record(fields) => {
                let mut map = BTreeMap::new();
                for f in fields {
                    map.insert(f.name.clone(), self.resolve_type_expr(ns, &f.ty, depth + 1));
                }
                TypeInfo {
                    known_non_null: true,
                    fields_exact: true,
                    fields: map,
                    ..TypeInfo::default()
                }
            }
            BaseType::List { elem, range } => {
                let elem_info = self.resolve_type_expr(ns, elem, depth + 1);
                let range_overflow = range.as_ref().is_some_and(|r| parse_interval(Some(r)).1);
                TypeInfo {
                    known_non_null: true,
                    int_bound_overflow: type_info_has_int_overflow(&elem_info) || range_overflow,
                    ..TypeInfo::default()
                }
            }
            BaseType::Map { key, value, range } => {
                let key_info = self.resolve_type_expr(ns, key, depth + 1);
                let val_info = self.resolve_type_expr(ns, value, depth + 1);
                let range_overflow = range.as_ref().is_some_and(|r| parse_interval(Some(r)).1);
                TypeInfo {
                    known_non_null: true,
                    int_bound_overflow: type_info_has_int_overflow(&key_info)
                        || type_info_has_int_overflow(&val_info)
                        || range_overflow,
                    ..TypeInfo::default()
                }
            }
            BaseType::Option(inner) => {
                let mut inner_info = self.resolve_type_expr(ns, inner, depth + 1);
                inner_info.optional = true;
                inner_info.known_non_null = false;
                inner_info
            }
            BaseType::Row(path) => self.resolve_schema_row(ns, path, None, depth + 1),
            BaseType::Pick { schema, fields } => {
                self.resolve_schema_row(ns, schema, Some(fields.as_slice()), depth + 1)
            }
            BaseType::Named { path, projection } => {
                if let Some((tns, tname)) = self.resolved.resolve_item(ns, path) {
                    if let Some(decl) = self.types.get(&(tns.clone(), tname.clone())) {
                        self.resolve_type_decl(&tns, decl, depth + 1)
                    } else if self.schemas.contains_key(&(tns, tname)) {
                        match projection {
                            Some(NamedTypeProj::Fields(cols)) => {
                                self.resolve_schema_row(ns, path, Some(cols.as_slice()), depth + 1)
                            }
                            Some(NamedTypeProj::Member(col)) => {
                                self.resolve_schema_column(ns, path, col, depth + 1)
                            }
                            None => self.resolve_schema_row(ns, path, None, depth + 1),
                        }
                    } else {
                        TypeInfo::unresolved()
                    }
                } else {
                    TypeInfo::unresolved()
                }
            }
            _ => TypeInfo {
                known_non_null: true,
                ..TypeInfo::default()
            },
        };
        if ty.optional {
            info.optional = true;
            info.known_non_null = false;
        }
        info
    }

    fn resolve_type_decl(&self, ns: &str, decl: &TypeDecl, depth: u8) -> TypeInfo {
        match &decl.rhs {
            TypeRhs::Opaque => TypeInfo {
                known_non_null: true,
                ..TypeInfo::default()
            },
            TypeRhs::Alias(t) | TypeRhs::Distinct(t) => self.resolve_type_expr(ns, t, depth + 1),
        }
    }

    fn resolve_spec_fn(
        &self,
        ns: &str,
        callee: &crate::syntax::ast::Ref,
    ) -> Option<(String, &SpecFnDecl)> {
        if !callee.field_path.fields.is_empty() || callee.tag.is_some() {
            return None;
        }
        let (sf_ns, sf_name) = self.resolved.resolve_item(ns, &callee.field_path.path)?;
        let sf = *self.spec_fns.get(&(sf_ns.clone(), sf_name))?;
        Some((sf_ns, sf))
    }

    fn resolve_schema_column(
        &self,
        ns: &str,
        schema_path: &crate::syntax::ast::Path,
        col_name: &str,
        depth: u8,
    ) -> TypeInfo {
        let Some((sns, sname)) = self.resolved.resolve_item(ns, schema_path) else {
            return TypeInfo::unresolved();
        };
        let Some(schema) = self.schemas.get(&(sns.clone(), sname)) else {
            return TypeInfo::unresolved();
        };
        for m in &schema.members {
            if let SchemaMember::Column(col) = m
                && col.name == col_name
            {
                return self.resolve_type_expr(&sns, &col.ty, depth + 1);
            }
        }
        TypeInfo::unresolved()
    }

    fn resolve_schema_row(
        &self,
        ns: &str,
        schema_path: &crate::syntax::ast::Path,
        projection: Option<&[String]>,
        depth: u8,
    ) -> TypeInfo {
        let Some((sns, sname)) = self.resolved.resolve_item(ns, schema_path) else {
            return TypeInfo::unresolved();
        };
        let Some(schema) = self.schemas.get(&(sns.clone(), sname)) else {
            return TypeInfo::unresolved();
        };
        let mut fields = BTreeMap::new();
        for m in &schema.members {
            if let SchemaMember::Column(col) = m {
                if let Some(proj) = projection
                    && !proj.iter().any(|p| p == &col.name)
                {
                    continue;
                }
                fields.insert(
                    col.name.clone(),
                    self.resolve_type_expr(&sns, &col.ty, depth + 1),
                );
            }
        }
        TypeInfo {
            known_non_null: true,
            fields_exact: true,
            fields,
            ..TypeInfo::default()
        }
    }

    fn params_ordered(&self, ns: &str, params: &[Param]) -> Vec<(String, TypeInfo)> {
        let mut out: Vec<(String, TypeInfo)> = Vec::new();
        let mut push_dedup = |name: String, info: TypeInfo| {
            if let Some(existing) = out.iter_mut().find(|(n, _)| *n == name) {
                existing.1 = info;
            } else {
                out.push((name, info));
            }
        };
        for param in params {
            match param {
                Param::Named { name, ty } => {
                    let info = ty
                        .as_ref()
                        .map(|t| self.resolve_type_expr(ns, t, 0))
                        .unwrap_or_default();
                    push_dedup(name.clone(), info);
                }
                Param::Spread { schema, fields } => {
                    let row = self.resolve_schema_row(ns, schema, Some(fields), 0);
                    for f in fields {
                        let info = row.fields.get(f).cloned().unwrap_or_default();
                        push_dedup(f.clone(), info);
                    }
                }
            }
        }
        out
    }

    pub(crate) fn port_params_ordered(&self, ns: &str, port: &PortDecl) -> Vec<(String, TypeInfo)> {
        self.params_ordered(ns, &port.tail.params)
    }

    pub(crate) fn port_params(&self, ns: &str, port: &PortDecl) -> BTreeMap<String, TypeInfo> {
        self.port_params_ordered(ns, port).into_iter().collect()
    }

    pub(crate) fn port_return_info(&self, ns: &str, port: &PortDecl) -> TypeInfo {
        let declared_ret = port
            .tail
            .ret
            .as_ref()
            .map(|t| self.resolve_type_expr(ns, t, 0))
            .unwrap_or_default();
        let mut ret = declared_ret.clone();
        if let Some(body) = &port.tail.body {
            let ensures: Vec<&Expr> = body
                .iter()
                .filter_map(|item| match item {
                    PortBodyItem::EnsuresOk(expr) => Some(expr),
                    _ => None,
                })
                .collect();
            refine_out_from_exprs(&ensures, &mut ret);
        }
        restore_uninhabited_intervals(&mut ret, &declared_ret);
        ret
    }
}

fn restore_uninhabited_intervals(refined: &mut TypeInfo, declared: &TypeInfo) {
    if refined.int_range.is_some_and(Interval::is_empty) {
        refined.int_range = declared.int_range.filter(|iv| !iv.is_empty());
    }
    for (fname, f_ref) in &mut refined.fields {
        if let Some(f_decl) = declared.fields.get(fname) {
            restore_uninhabited_intervals(f_ref, f_decl);
        } else if f_ref.int_range.is_some_and(Interval::is_empty) {
            f_ref.int_range = None;
        }
    }
}

fn check_nested_options(idx: &TypeIndex<'_>, report: &mut E2Report) {
    for (ns, cf) in &idx.catalog.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Type(t) => {
                    if let TypeRhs::Alias(te) | TypeRhs::Distinct(te) = &t.rhs {
                        check_type_expr_nested(idx, ns, &cf.rel_path, entry.span, te, report);
                    }
                }
                TopEntryKind::Schema(s) => {
                    for m in &s.members {
                        if let SchemaMember::Column(col) = m {
                            check_type_expr_nested(
                                idx,
                                ns,
                                &cf.rel_path,
                                entry.span,
                                &col.ty,
                                report,
                            );
                        }
                    }
                }
                TopEntryKind::Component(c) => {
                    for m in &c.members {
                        if let CompMemberKind::Port(p) = &m.kind {
                            let diag_start = report.diagnostics.len();
                            for param in &p.tail.params {
                                if let Param::Named { ty: Some(te), .. } = param {
                                    check_type_expr_nested(
                                        idx,
                                        ns,
                                        &cf.rel_path,
                                        entry.span,
                                        te,
                                        report,
                                    );
                                }
                            }
                            if let Some(te) = &p.tail.ret {
                                check_type_expr_nested(
                                    idx,
                                    ns,
                                    &cf.rel_path,
                                    entry.span,
                                    te,
                                    report,
                                );
                            }
                            for (_, d) in &mut report.diagnostics[diag_start..] {
                                d.message =
                                    format!("port `{ns}::{}.{}`: {}", c.name, p.name, d.message);
                            }
                        }
                    }
                }
                TopEntryKind::SpecFn(sf) => {
                    for param in &sf.params {
                        if let Param::Named { ty: Some(te), .. } = param {
                            check_type_expr_nested(idx, ns, &cf.rel_path, entry.span, te, report);
                        }
                    }
                    check_type_expr_nested(idx, ns, &cf.rel_path, entry.span, &sf.ret, report);
                }
                _ => {}
            }
        }
    }
}

fn check_type_expr_nested(
    idx: &TypeIndex<'_>,
    ns: &str,
    rel_path: &str,
    span: Span,
    ty: &TypeExpr,
    report: &mut E2Report,
) {
    match &ty.base {
        BaseType::Option(inner) => {
            if ty.optional || idx.resolve_type_expr(ns, inner, 0).optional {
                report.diagnostics.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_NESTED_OPTION",
                        span,
                        "nested option `Option<...>` is forbidden (target type is already optional)"
                            .to_owned(),
                    ),
                ));
            }
            check_type_expr_nested(idx, ns, rel_path, span, inner, report);
        }
        BaseType::Named { path, projection } => {
            let unopt = TypeExpr {
                base: ty.base.clone(),
                optional: false,
            };
            if ty.optional && idx.resolve_type_expr(ns, &unopt, 0).optional {
                let mut label = path.segments.join("::");
                if let Some(NamedTypeProj::Member(col)) = projection {
                    label.push('.');
                    label.push_str(col);
                }
                report.diagnostics.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_NESTED_OPTION",
                        span,
                        format!(
                            "nested option `{label}?` is forbidden (target type is already optional)"
                        ),
                    ),
                ));
            }
        }
        BaseType::List { elem, .. } => {
            check_type_expr_nested(idx, ns, rel_path, span, elem, report);
        }
        BaseType::Map { key, value, .. } => {
            check_type_expr_nested(idx, ns, rel_path, span, key, report);
            check_type_expr_nested(idx, ns, rel_path, span, value, report);
        }
        BaseType::Record(fields) => {
            for f in fields {
                check_type_expr_nested(idx, ns, rel_path, span, &f.ty, report);
            }
        }
        _ => {}
    }
}

fn check_declared_int_overflows(idx: &TypeIndex<'_>, report: &mut E2Report) {
    for (ns, cf) in &idx.catalog.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Type(t) => {
                    if let TypeRhs::Alias(te) | TypeRhs::Distinct(te) = &t.rhs {
                        let info = idx.resolve_type_expr(ns, te, 0);
                        if type_info_has_int_overflow(&info) {
                            report.diagnostics.push((
                                cf.rel_path.clone(),
                                Diagnostic::warning(
                                    "W_UNKNOWN_VERDICT",
                                    entry.span,
                                    format!(
                                        "type `{ns}::{}` integer range exceeds i128: UNKNOWN(int_bound_overflow)",
                                        t.name
                                    ),
                                ),
                            ));
                        }
                    }
                }
                TopEntryKind::Schema(s) => {
                    for m in &s.members {
                        if let SchemaMember::Column(col) = m {
                            let info = idx.resolve_type_expr(ns, &col.ty, 0);
                            if type_info_has_int_overflow(&info) {
                                report.diagnostics.push((
                                    cf.rel_path.clone(),
                                    Diagnostic::warning(
                                        "W_UNKNOWN_VERDICT",
                                        entry.span,
                                        format!(
                                            "schema column `{ns}::{}.{}` integer range exceeds i128: UNKNOWN(int_bound_overflow)",
                                            s.name, col.name
                                        ),
                                    ),
                                ));
                            }
                        }
                    }
                }
                TopEntryKind::SpecFn(sf) => {
                    let param_overflow = sf.params.iter().any(|p| match p {
                        Param::Named { ty: Some(te), .. } => {
                            type_info_has_int_overflow(&idx.resolve_type_expr(ns, te, 0))
                        }
                        _ => false,
                    });
                    let ret_overflow =
                        type_info_has_int_overflow(&idx.resolve_type_expr(ns, &sf.ret, 0));
                    if param_overflow || ret_overflow {
                        report.diagnostics.push((
                            cf.rel_path.clone(),
                            Diagnostic::warning(
                                "W_UNKNOWN_VERDICT",
                                entry.span,
                                format!(
                                    "spec_fn `{ns}::{}` integer range exceeds i128: UNKNOWN(int_bound_overflow)",
                                    sf.name
                                ),
                            ),
                        ));
                    }
                }
                TopEntryKind::Component(c) => {
                    for member in &c.members {
                        if let CompMemberKind::Machine(m) = &member.kind
                            && let MachineKind::Inline { members, .. } = &m.kind
                        {
                            for mm in members {
                                if let MachineMember::GhostCounter { name, ty, init } = mm {
                                    let ty_overflow = type_info_has_int_overflow(
                                        &idx.resolve_type_expr(ns, ty, 0),
                                    );
                                    if ty_overflow || parse_i128(init).is_none() {
                                        report.diagnostics.push((
                                            cf.rel_path.clone(),
                                            Diagnostic::warning(
                                                "W_UNKNOWN_VERDICT",
                                                entry.span,
                                                format!(
                                                    "ghost counter `{ns}::{}.{}.{name}` integer range exceeds i128: UNKNOWN(int_bound_overflow)",
                                                    c.name, m.name
                                                ),
                                            ),
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
