//! Static type-declaration hygiene checks (`E_NESTED_OPTION`, `i128` bound overflow warnings) for `v0.2` `E2a`.

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::{
    BaseType, CompMemberKind, MachineMember, MachineTail, SchemaMemberKind, TopEntryKind, TypeExpr,
    TypeRhs,
};

use super::{E2Report, TypeIndex, parse_i128, type_info_has_int_overflow};

pub(super) fn check_nested_options(idx: &TypeIndex<'_>, report: &mut E2Report) {
    for (ns, cf) in &idx.catalog.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Struct(st) => {
                    for f in &st.fields {
                        check_type_expr_nested(idx, ns, &cf.rel_path, f.span, &f.ty, report);
                    }
                }
                TopEntryKind::Type(t) => {
                    if let TypeRhs::Alias(te) | TypeRhs::Distinct(te) = &t.rhs {
                        check_type_expr_nested(idx, ns, &cf.rel_path, entry.span, te, report);
                    }
                }
                TopEntryKind::Datastore(ds) => {
                    for s in &ds.schemas {
                        for m in &s.members {
                            if let SchemaMemberKind::Column(col) = &m.kind {
                                check_type_expr_nested(
                                    idx,
                                    ns,
                                    &cf.rel_path,
                                    col.span,
                                    &col.ty,
                                    report,
                                );
                            }
                        }
                    }
                }
                TopEntryKind::Component(c) => {
                    for m in &c.members {
                        if let CompMemberKind::Port(p) = &m.kind {
                            let diag_start = report.diagnostics.len();
                            for param in &p.params {
                                if let Some(te) = &param.ty {
                                    check_type_expr_nested(
                                        idx,
                                        ns,
                                        &cf.rel_path,
                                        param.span,
                                        te,
                                        report,
                                    );
                                }
                            }
                            if let Some(te) = TypeIndex::port_ok_type(p) {
                                check_type_expr_nested(idx, ns, &cf.rel_path, m.span, te, report);
                            }
                            for (_, d) in &mut report.diagnostics[diag_start..] {
                                d.message =
                                    format!("port `{ns}::{}.{}`: {}", c.name, p.name, d.message);
                            }
                        }
                    }
                }
                TopEntryKind::ExternFn(ef) => {
                    for param in &ef.params {
                        if let Some(te) = &param.ty {
                            check_type_expr_nested(idx, ns, &cf.rel_path, param.span, te, report);
                        }
                    }
                    check_type_expr_nested(idx, ns, &cf.rel_path, ef.span, &ef.ret, report);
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
        BaseType::Named(fp) => {
            let unopt = TypeExpr {
                base: ty.base.clone(),
                optional: false,
            };
            if ty.optional && idx.resolve_type_expr(ns, &unopt, 0).optional {
                let mut label = fp.path.segments.join("::");
                for f in &fp.fields {
                    label.push('.');
                    label.push_str(f);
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
        BaseType::Record { fields, .. } => {
            for f in fields {
                check_type_expr_nested(idx, ns, rel_path, f.span, &f.ty, report);
            }
        }
        _ => {}
    }
}

fn push_overflow_warning(report: &mut E2Report, rel_path: &str, span: Span, subject: &str) {
    report.diagnostics.push((
        rel_path.to_owned(),
        Diagnostic::warning(
            "W_UNKNOWN_VERDICT",
            span,
            format!("{subject} integer range exceeds i128: UNKNOWN(int_bound_overflow)"),
        ),
    ));
}

pub(super) fn check_declared_int_overflows(idx: &TypeIndex<'_>, report: &mut E2Report) {
    for (ns, cf) in &idx.catalog.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Struct(st) => {
                    for f in &st.fields {
                        if type_info_has_int_overflow(&idx.resolve_type_expr(ns, &f.ty, 0)) {
                            push_overflow_warning(
                                report,
                                &cf.rel_path,
                                f.span,
                                &format!("struct field `{ns}::{}.{}`", st.name, f.name),
                            );
                        }
                    }
                }
                TopEntryKind::Type(t) => {
                    if let TypeRhs::Alias(te) | TypeRhs::Distinct(te) = &t.rhs
                        && type_info_has_int_overflow(&idx.resolve_type_expr(ns, te, 0))
                    {
                        push_overflow_warning(
                            report,
                            &cf.rel_path,
                            entry.span,
                            &format!("type `{ns}::{}`", t.name),
                        );
                    }
                }
                TopEntryKind::Datastore(ds) => {
                    for s in &ds.schemas {
                        for m in &s.members {
                            if let SchemaMemberKind::Column(col) = &m.kind
                                && type_info_has_int_overflow(
                                    &idx.resolve_type_expr(ns, &col.ty, 0),
                                )
                            {
                                push_overflow_warning(
                                    report,
                                    &cf.rel_path,
                                    col.span,
                                    &format!(
                                        "schema column `{ns}::{}.{}.{}`",
                                        ds.name, s.name, col.name
                                    ),
                                );
                            }
                        }
                    }
                }
                TopEntryKind::ExternFn(ef) => {
                    let param_overflow = ef.params.iter().any(|p| {
                        p.ty.as_ref().is_some_and(|te| {
                            type_info_has_int_overflow(&idx.resolve_type_expr(ns, te, 0))
                        })
                    });
                    let ret_overflow =
                        type_info_has_int_overflow(&idx.resolve_type_expr(ns, &ef.ret, 0));
                    if param_overflow || ret_overflow {
                        push_overflow_warning(
                            report,
                            &cf.rel_path,
                            ef.span,
                            &format!("extern fn `{ns}::{}`", ef.name),
                        );
                    }
                }
                TopEntryKind::Machine(m) => {
                    check_machine_counter_overflows(
                        idx,
                        ns,
                        &cf.rel_path,
                        &format!("{ns}::{}", m.name),
                        &m.tail,
                        report,
                    );
                }
                TopEntryKind::Component(c) => {
                    for member in &c.members {
                        if let CompMemberKind::Machine(m) = &member.kind {
                            check_machine_counter_overflows(
                                idx,
                                ns,
                                &cf.rel_path,
                                &format!("{ns}::{}.{}", c.name, m.name),
                                &m.tail,
                                report,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn check_machine_counter_overflows(
    idx: &TypeIndex<'_>,
    ns: &str,
    rel_path: &str,
    machine_fqn: &str,
    tail: &MachineTail,
    report: &mut E2Report,
) {
    let MachineTail::Inline { members, .. } = tail else {
        return;
    };
    for mm in members {
        if let MachineMember::Counter(c) = mm {
            let ty_overflow = type_info_has_int_overflow(&idx.resolve_type_expr(ns, &c.ty, 0));
            if ty_overflow || parse_i128(&c.init).is_none() {
                push_overflow_warning(
                    report,
                    rel_path,
                    c.span,
                    &format!("counter `{machine_fqn}.{}`", c.name),
                );
            }
        }
    }
}

/// Compare optionality independently of the underlying type or interval.
pub const fn nullability_leak(
    (optional, known_some): (bool, bool),
    declared_optional: bool,
    expected_optional: bool,
) -> bool {
    optional && (!declared_optional || (!expected_optional && !known_some))
}
