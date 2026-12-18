//! `E2a` pure-Rust static type, nullability, interval, nominal-key, and contract checker for `.faro` v0.2.
//!
//! Zero external dependencies and 100% deterministic. Checks:
//! - `E_NESTED_OPTION` (`T??` across aliases and structs)
//! - `E_NULLABILITY_LEAK` (`T?` passed to non-null `T` without narrowing)
//! - `E_NONLINEAR_ARITH` (`x * y` with two non-constant operands)
//! - `E_POSSIBLE_DIV_BY_ZERO` (`div_floor`/`div_trunc`/`mod_euclid` whose divisor interval includes `0`)
//! - `E_STATE_IN_DATA_ENSURES` (`ensures` asserting `<Machine>.state` or `obligation.*`, while permitting
//!   bounded `counter` equality `result == comp.Machine.stamp` for `M3c`)
//! - `E_CONTRACT_MISMATCH` (callsite interval/nominal-key mismatch and port realizability)
//! - `E_REQUIRES_VIOLATED` (data-only `port.requires` violations decidable in `E2a`)
//! - `E_UNMAPPED_INPUT` (missing required port or `extern fn` parameters)

#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod checked;
pub mod eval;
pub mod flows;
pub mod ports;
pub mod refine;
pub mod requires;
pub(crate) mod type_checks;

use std::collections::BTreeMap;

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::{
    BaseType, CompMemberKind, ExternFnDecl, FieldPath, Param, PortDecl, SchemaDecl,
    SchemaMemberKind, StructDecl, TextUnit, TopEntryKind, TypeDecl, TypeExpr, TypeRhs,
};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;

pub use crate::check::interval::Interval;
pub(super) use crate::check::interval::fmt_interval;

use flows::check_flows_e2a;
use ports::check_ports_e2a;
use refine::{parse_i128, parse_interval, refine_result_from_exprs};
use type_checks::{check_declared_int_overflows, check_nested_options};

/// Normalized static type information for an expression, parameter, or record field in `v0.2`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct TypeInfo {
    /// `true` when the value may be `None`.
    pub optional: bool,
    /// `true` when this optional value is known to be `Some(...)` (guaranteed non-`None`).
    pub known_some: bool,
    /// `true` when this non-optional value is concretely resolved/narrowed to be non-`None`.
    pub known_non_null: bool,
    /// Integer interval bounds when the value has type `Int(...)`.
    pub int_range: Option<Interval>,
    /// `true` when an explicit integer range bound, literal, or arithmetic operation exceeds `i128`.
    pub int_bound_overflow: bool,
    /// `true` when the resolved base type is `Bool`.
    pub is_bool: bool,
    /// Known constant boolean value from literals or `ensures: result.flag == true` postconditions.
    pub bool_const: Option<bool>,
    /// Resolved enum variant tags in declaration order when the base type is `Enum[...]`.
    pub enum_tags: Option<Vec<String>>,
    /// Nominal key identity tag (`"ns::db.schema"` for PK/`Id`/`Fk` or `"ns::DistinctType"`).
    pub nominal_key_tag: Option<String>,
    /// Byte length interval for `Text(..., bytes)` or `Bytes(...)`.
    pub len_bytes_range: Option<Interval>,
    /// Codepoint length interval for `Text(..., codepoints)`.
    pub len_codepoints_range: Option<Interval>,
    /// Element/entry length interval for `List<T>(lo..hi)` or `Map<K, V>(lo..hi)`.
    pub len_range: Option<Interval>,
    /// `true` when `fields` represents the exact known field set of a struct/record/`Row`/`Pick`.
    pub fields_exact: bool,
    /// `true` when alias resolution hit the depth cap (`depth > 8`) or a named type/schema failed
    /// to resolve.
    pub unresolved_or_truncated: bool,
    /// Named fields of a `struct`, inline record, `Row<db.s>`, or `Pick<db.s, [...]>`.
    pub fields: BTreeMap<String, Self>,
}

impl TypeInfo {
    /// Returns a [`TypeInfo`] marker indicating an unresolved or depth-truncated type.
    #[must_use]
    pub fn unresolved() -> Self {
        Self {
            unresolved_or_truncated: true,
            ..Self::default()
        }
    }
}

/// Joins two [`TypeInfo`] values from alternative control-flow paths by taking the sound
/// upper bound (convex hull of intervals/lengths, conservative nullability/const/enum/field joins).
#[must_use]
pub(super) fn join_type_info(a: &TypeInfo, b: &TypeInfo) -> TypeInfo {
    let hull = |ia: Option<Interval>, ib: Option<Interval>| -> Option<Interval> {
        let (x, y) = (ia?, ib?);
        let lo = match (x.lo, y.lo) {
            (Some(l1), Some(l2)) => Some(l1.min(l2)),
            _ => None,
        };
        let hi = match (x.hi, y.hi) {
            (Some(h1), Some(h2)) => Some(h1.max(h2)),
            _ => None,
        };
        Some(Interval::new(lo, hi))
    };
    let enum_tags = match (&a.enum_tags, &b.enum_tags) {
        (Some(ta), Some(tb)) => {
            let mut merged = ta.clone();
            for t in tb {
                if !merged.contains(t) {
                    merged.push(t.clone());
                }
            }
            Some(merged)
        }
        _ => None,
    };
    let mut fields = BTreeMap::new();
    for (k, fa) in &a.fields {
        if let Some(fb) = b.fields.get(k) {
            fields.insert(k.clone(), join_type_info(fa, fb));
        }
    }
    let fields_exact = a.fields_exact
        && b.fields_exact
        && a.fields.len() == b.fields.len()
        && a.fields.keys().eq(b.fields.keys());
    TypeInfo {
        optional: a.optional || b.optional,
        known_some: a.known_some && b.known_some,
        known_non_null: a.known_non_null && b.known_non_null,
        int_range: hull(a.int_range, b.int_range),
        int_bound_overflow: a.int_bound_overflow || b.int_bound_overflow,
        is_bool: a.is_bool && b.is_bool,
        bool_const: if a.bool_const == b.bool_const {
            a.bool_const
        } else {
            None
        },
        enum_tags,
        nominal_key_tag: if a.nominal_key_tag == b.nominal_key_tag {
            a.nominal_key_tag.clone()
        } else {
            None
        },
        len_bytes_range: hull(a.len_bytes_range, b.len_bytes_range),
        len_codepoints_range: hull(a.len_codepoints_range, b.len_codepoints_range),
        len_range: hull(a.len_range, b.len_range),
        fields_exact,
        unresolved_or_truncated: a.unresolved_or_truncated || b.unresolved_or_truncated,
        fields,
    }
}

/// Returns `true` if `info` or any nested record field contains an `i128` integer bound overflow.
#[must_use]
pub fn type_info_has_int_overflow(info: &TypeInfo) -> bool {
    info.int_bound_overflow || info.fields.values().any(type_info_has_int_overflow)
}

/// Returns `true` if `info` is non-optional and statically uninhabited (empty `Int(lo..hi)` with
/// `lo > hi`, empty `Enum[]`, or a non-optional record containing an uninhabited field).
#[must_use]
pub fn type_info_is_uninhabited(info: &TypeInfo) -> bool {
    !info.optional
        && (info.int_range.is_some_and(Interval::is_empty)
            || info.enum_tags.as_ref().is_some_and(Vec::is_empty)
            || info.fields.values().any(type_info_is_uninhabited))
}

/// Witness for an unrealizable port contract (`requires ∧ ok.when ⇏ ∃result. ensures`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealizabilityFinding {
    /// Catalog-relative source file path.
    pub rel_path: String,
    /// Canonical port FQN (`ns::comp.port`).
    pub port_fqn: String,
    /// Minimal conflicting constraints / witness bindings.
    pub core: Vec<String>,
}

/// Result of running `v0.2` `E2a` static interval, nullability, nominal-key, and contract analysis.
#[derive(Debug, Clone, Default)]
pub struct E2Report {
    /// All `E2a` error and warning diagnostics in deterministic order.
    pub diagnostics: Vec<(String, Diagnostic)>,
    /// Unrealizable port contract witnesses.
    pub realizability_findings: Vec<RealizabilityFinding>,
}

/// Pre-indexed lookup tables for `v0.2` types, structs, nested schemas, `extern fn`s, and ports.
pub struct TypeIndex<'a> {
    /// Expanded catalog under analysis.
    pub catalog: &'a Catalog,
    /// `E0` symbol, schema, port, and machine resolution output.
    pub resolved: &'a ResolvedCatalog,
    /// `(ns, name) -> &StructDecl`.
    pub structs: BTreeMap<(String, String), &'a StructDecl>,
    /// `(ns, name) -> &TypeDecl`.
    pub types: BTreeMap<(String, String), &'a TypeDecl>,
    /// `(ns, "db.schema") -> (&SchemaDecl, datastore_name)`.
    pub schemas: BTreeMap<(String, String), (&'a SchemaDecl, String)>,
    /// `(ns, name) -> &ExternFnDecl`.
    pub extern_fns: BTreeMap<(String, String), &'a ExternFnDecl>,
    /// `(ns, comp, port) -> (&PortDecl, member_span, rel_path)`.
    pub ports: BTreeMap<(String, String, String), (&'a PortDecl, Span, String)>,
}

#[derive(Clone, Copy)]
pub(super) struct ExprCtx<'a, 'b> {
    pub(super) idx: &'b TypeIndex<'a>,
    pub(super) ns: &'b str,
    pub(super) env: &'b BTreeMap<String, TypeInfo>,
}

/// Runs all pure-Rust `v0.2` `E2a` checks deterministically across an expanded [`Catalog`].
#[must_use]
pub fn check_e2a(catalog: &Catalog, resolved: &ResolvedCatalog) -> E2Report {
    let idx = build_type_index(catalog, resolved);
    let mut report = E2Report::default();

    check_nested_options(&idx, &mut report);
    check_declared_int_overflows(&idx, &mut report);
    check_ports_e2a(&idx, &mut report);
    check_flows_e2a(&idx, &mut report);

    report
}

/// Builds a [`TypeIndex`] across all files in `catalog` (reused by `E2b` SMT realizability).
#[must_use]
pub fn build_type_index<'a>(catalog: &'a Catalog, resolved: &'a ResolvedCatalog) -> TypeIndex<'a> {
    let mut structs = BTreeMap::new();
    let mut types = BTreeMap::new();
    let mut schemas = BTreeMap::new();
    let mut extern_fns = BTreeMap::new();
    let mut ports = BTreeMap::new();

    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Struct(st) => {
                    structs.insert((ns.clone(), st.name.clone()), st);
                }
                TopEntryKind::Type(t) => {
                    types.insert((ns.clone(), t.name.clone()), t);
                }
                TopEntryKind::Datastore(ds) => {
                    for s in &ds.schemas {
                        schemas.insert(
                            (ns.clone(), format!("{}.{}", ds.name, s.name)),
                            (s, ds.name.clone()),
                        );
                    }
                }
                TopEntryKind::ExternFn(ef) => {
                    extern_fns.insert((ns.clone(), ef.name.clone()), ef);
                }
                TopEntryKind::Component(c) => {
                    for m in &c.members {
                        if let CompMemberKind::Port(p) = &m.kind {
                            ports.insert(
                                (ns.clone(), c.name.clone(), p.name.clone()),
                                (p.as_ref(), m.span, cf.rel_path.clone()),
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
        structs,
        types,
        schemas,
        extern_fns,
        ports,
    }
}

impl TypeIndex<'_> {
    /// Resolves a `v0.2` [`TypeExpr`] into normalized [`TypeInfo`] with nominal PK/FK tagging.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn resolve_type_expr(&self, ns: &str, ty: &TypeExpr, depth: u8) -> TypeInfo {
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
            BaseType::Void | BaseType::Uuid | BaseType::Decimal { .. } | BaseType::Instant(_) => {
                TypeInfo {
                    known_non_null: true,
                    ..TypeInfo::default()
                }
            }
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
            BaseType::Text { range, unit } => {
                let (len_iv, overflow) = parse_interval(Some(range));
                let mut out = TypeInfo {
                    known_non_null: true,
                    int_bound_overflow: overflow,
                    ..TypeInfo::default()
                };
                match unit {
                    TextUnit::Bytes => out.len_bytes_range = len_iv,
                    TextUnit::Codepoints => out.len_codepoints_range = len_iv,
                }
                out
            }
            BaseType::Bytes(range) => {
                let (len_iv, overflow) = parse_interval(Some(range));
                TypeInfo {
                    known_non_null: true,
                    int_bound_overflow: overflow,
                    len_bytes_range: len_iv,
                    len_range: len_iv,
                    ..TypeInfo::default()
                }
            }
            BaseType::Record { fields, .. } => {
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
                let (len_iv, range_overflow) = range
                    .as_ref()
                    .map_or((None, false), |r| parse_interval(Some(r)));
                TypeInfo {
                    known_non_null: true,
                    len_range: len_iv,
                    int_bound_overflow: type_info_has_int_overflow(&elem_info) || range_overflow,
                    ..TypeInfo::default()
                }
            }
            BaseType::Map { key, value, range } => {
                let key_info = self.resolve_type_expr(ns, key, depth + 1);
                let val_info = self.resolve_type_expr(ns, value, depth + 1);
                let (len_iv, range_overflow) = range
                    .as_ref()
                    .map_or((None, false), |r| parse_interval(Some(r)));
                TypeInfo {
                    known_non_null: true,
                    len_range: len_iv,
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
            BaseType::Id(schema_fp) => self.resolve_id_type(ns, schema_fp, depth + 1),
            BaseType::Row(schema_fp) => self.resolve_schema_row(ns, schema_fp, None, depth + 1),
            BaseType::Pick { schema, fields } => {
                self.resolve_schema_row(ns, schema, Some(fields.as_slice()), depth + 1)
            }
            BaseType::Fk { schema, column } => {
                self.resolve_schema_column(ns, schema, column, depth + 1)
            }
            BaseType::Named(fp) => self.resolve_named_field_path(ns, fp, depth + 1),
        };
        if ty.optional {
            info.optional = true;
            info.known_non_null = false;
        }
        info
    }

    fn resolve_id_type(&self, ns: &str, schema_fp: &FieldPath, depth: u8) -> TypeInfo {
        let Some(sum) = self.resolved.resolve_schema(ns, schema_fp) else {
            return TypeInfo::unresolved();
        };
        let schema_fqn = format!("{}::{}.{}", sum.ns, sum.datastore, sum.name);
        if sum.pk_cols.len() == 1 {
            let pk_col = &sum.pk_cols[0];
            let mut pk_info = self.resolve_schema_column(ns, schema_fp, pk_col, depth + 1);
            if pk_info.nominal_key_tag.is_none() {
                pk_info.nominal_key_tag = Some(schema_fqn);
            }
            return pk_info;
        }
        TypeInfo {
            known_non_null: true,
            nominal_key_tag: Some(schema_fqn),
            ..TypeInfo::default()
        }
    }

    fn resolve_named_field_path(&self, ns: &str, fp: &FieldPath, depth: u8) -> TypeInfo {
        if fp.fields.is_empty() {
            let Some((tns, tname)) = self.resolved.resolve_item(ns, &fp.path) else {
                return TypeInfo::unresolved();
            };
            if let Some(st) = self.structs.get(&(tns.clone(), tname.clone())) {
                let mut fields = BTreeMap::new();
                for f in &st.fields {
                    fields.insert(
                        f.name.clone(),
                        self.resolve_type_expr(&tns, &f.ty, depth + 1),
                    );
                }
                return TypeInfo {
                    known_non_null: true,
                    fields_exact: true,
                    fields,
                    ..TypeInfo::default()
                };
            }
            if let Some(td) = self.types.get(&(tns.clone(), tname)) {
                return self.resolve_type_decl(&tns, td, depth + 1);
            }
            return TypeInfo::unresolved();
        }
        if fp.fields.len() == 2 {
            let schema_fp = FieldPath {
                path: fp.path.clone(),
                fields: vec![fp.fields[0].clone()],
            };
            return self.resolve_schema_column(ns, &schema_fp, &fp.fields[1], depth + 1);
        }
        TypeInfo::unresolved()
    }

    fn resolve_type_decl(&self, ns: &str, decl: &TypeDecl, depth: u8) -> TypeInfo {
        match &decl.rhs {
            TypeRhs::Opaque => TypeInfo {
                known_non_null: true,
                nominal_key_tag: Some(format!("{ns}::{}", decl.name)),
                ..TypeInfo::default()
            },
            TypeRhs::Distinct(t) => {
                let mut info = self.resolve_type_expr(ns, t, depth + 1);
                if info.nominal_key_tag.is_none() {
                    info.nominal_key_tag = Some(format!("{ns}::{}", decl.name));
                }
                info
            }
            TypeRhs::Alias(t) => self.resolve_type_expr(ns, t, depth + 1),
        }
    }

    pub(super) fn resolve_extern_fn(
        &self,
        ns: &str,
        callee: &FieldPath,
    ) -> Option<(String, &ExternFnDecl)> {
        if !callee.fields.is_empty() {
            return None;
        }
        let (ef_ns, ef_name) = self.resolved.resolve_item(ns, &callee.path)?;
        let ef = *self.extern_fns.get(&(ef_ns.clone(), ef_name))?;
        Some((ef_ns, ef))
    }

    fn resolve_schema_column(
        &self,
        ns: &str,
        schema_fp: &FieldPath,
        col_name: &str,
        depth: u8,
    ) -> TypeInfo {
        let Some(sum) = self.resolved.resolve_schema(ns, schema_fp) else {
            return TypeInfo::unresolved();
        };
        let key = format!("{}.{}", sum.datastore, sum.name);
        let Some((schema_decl, _)) = self.schemas.get(&(sum.ns.clone(), key)) else {
            return TypeInfo::unresolved();
        };
        for m in &schema_decl.members {
            if let SchemaMemberKind::Column(col) = &m.kind
                && col.name == col_name
            {
                let mut info = self.resolve_type_expr(&sum.ns, &col.ty, depth + 1);
                if sum.pk_cols.len() == 1
                    && sum.pk_cols[0] == col_name
                    && info.nominal_key_tag.is_none()
                {
                    info.nominal_key_tag =
                        Some(format!("{}::{}.{}", sum.ns, sum.datastore, sum.name));
                }
                return info;
            }
        }
        TypeInfo::unresolved()
    }

    fn resolve_schema_row(
        &self,
        ns: &str,
        schema_fp: &FieldPath,
        projection: Option<&[String]>,
        depth: u8,
    ) -> TypeInfo {
        let Some(sum) = self.resolved.resolve_schema(ns, schema_fp) else {
            return TypeInfo::unresolved();
        };
        let key = format!("{}.{}", sum.datastore, sum.name);
        let Some((schema_decl, _)) = self.schemas.get(&(sum.ns.clone(), key)) else {
            return TypeInfo::unresolved();
        };
        let mut fields = BTreeMap::new();
        for m in &schema_decl.members {
            if let SchemaMemberKind::Column(col) = &m.kind {
                if let Some(proj) = projection
                    && !proj.iter().any(|p| p == &col.name)
                {
                    continue;
                }
                let mut info = self.resolve_type_expr(&sum.ns, &col.ty, depth + 1);
                if sum.pk_cols.len() == 1
                    && sum.pk_cols[0] == col.name
                    && info.nominal_key_tag.is_none()
                {
                    info.nominal_key_tag =
                        Some(format!("{}::{}.{}", sum.ns, sum.datastore, sum.name));
                }
                fields.insert(col.name.clone(), info);
            }
        }
        TypeInfo {
            known_non_null: true,
            fields_exact: true,
            fields,
            ..TypeInfo::default()
        }
    }

    /// Resolves `params` in declaration order into `(name, TypeInfo)` pairs.
    #[must_use]
    pub fn params_ordered(&self, ns: &str, params: &[Param]) -> Vec<(String, TypeInfo)> {
        let mut out: Vec<(String, TypeInfo)> = Vec::new();
        for param in params {
            let info = param
                .ty
                .as_ref()
                .map(|t| self.resolve_type_expr(ns, t, 0))
                .unwrap_or_default();
            if let Some(existing) = out.iter_mut().find(|(n, _)| *n == param.name) {
                existing.1 = info;
            } else {
                out.push((param.name.clone(), info));
            }
        }
        out
    }

    /// Resolves a port's parameters in declaration order.
    #[must_use]
    pub fn port_params_ordered(&self, ns: &str, port: &PortDecl) -> Vec<(String, TypeInfo)> {
        self.params_ordered(ns, &port.params)
    }

    /// Resolves a port's parameters into a deterministic map.
    #[must_use]
    pub fn port_params(&self, ns: &str, port: &PortDecl) -> BTreeMap<String, TypeInfo> {
        self.port_params_ordered(ns, port).into_iter().collect()
    }

    /// Returns the declared `ok` return [`TypeExpr`] of `port`, if any (void shorthand -> `None`).
    #[must_use]
    pub fn port_ok_type(port: &PortDecl) -> Option<&TypeExpr> {
        port.body
            .as_ref()
            .and_then(|b| b.returns.as_ref())
            .and_then(|r| r.ok.as_ref())
            .map(|ok| &ok.ty)
    }

    /// Resolves a port's return [`TypeInfo`] refined by its `ensures:` clause (including `bool_const`).
    #[must_use]
    pub fn port_return_info(&self, ns: &str, port: &PortDecl) -> TypeInfo {
        let declared_ret = Self::port_ok_type(port).map_or_else(
            || TypeInfo {
                known_non_null: true,
                ..TypeInfo::default()
            },
            |t| self.resolve_type_expr(ns, t, 0),
        );
        let mut ret = declared_ret.clone();
        if let Some(ens) = port.body.as_ref().and_then(|b| b.ensures.as_ref()) {
            refine_result_from_exprs(&[ens], &mut ret);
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
