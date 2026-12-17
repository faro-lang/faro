//! `v0.2` generator macro signature validation (`LibrarySignature`), `payload.<field>` validation,
//! and `M1` hidden-assumption checks (`E_LIB_HIDDEN_ASSUMPTION`).

use std::collections::BTreeSet;

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BaseType, CompMember, CompMemberKind, Expr, Literal, MacroBodyKind,
    MacroDecl, Path, TypeExpr,
};

use super::patterns::{
    attr_val_as_field_path, attr_val_as_path, attr_val_as_paths, attr_val_simple_word, find_named,
};
use super::{LibraryAttrKind, LibraryBodyKind, LibrarySignature};

/// Validates header attributes, `{ ... }` body fields, and `payload.<field>` references on a
/// built-in `v0.2` generator macro call (`@webhook` / `@message`).
#[allow(clippy::too_many_lines)]
pub fn validate_macro_signature(
    sig: &LibrarySignature,
    mac: &MacroDecl,
    span: Span,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let allowed = sig.attr_names.join(", ");
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for attr in &mac.args {
        match attr {
            AttrItem::Positional(_) => {
                diagnostics.push(Diagnostic::error(
                    "E_ATTR_TYPE",
                    span,
                    format!(
                        "`@{} {}` expects named attributes (allowed: {allowed})",
                        sig.path, mac.name
                    ),
                ));
            }
            AttrItem::Named {
                key: AttrKey::FieldPath(_),
                ..
            } => {
                diagnostics.push(Diagnostic::error(
                    "E_ATTR_TYPE",
                    span,
                    format!(
                        "`@{} {}` expects simple attribute names (allowed: {allowed})",
                        sig.path, mac.name
                    ),
                ));
            }
            AttrItem::Named {
                key: AttrKey::Word(k),
                value,
            } => {
                let Some(param) = sig.params.iter().find(|p| p.name == k.as_str()) else {
                    diagnostics.push(Diagnostic::error(
                        "E_UNKNOWN_ATTR",
                        span,
                        format!(
                            "unknown attribute `{k}` on `@{} {}` (allowed: {allowed})",
                            sig.path, mac.name
                        ),
                    ));
                    continue;
                };
                if !seen.insert(param.name) {
                    diagnostics.push(Diagnostic::error(
                        "E_ATTR_TYPE",
                        span,
                        format!("duplicate attribute `{k}` on `@{} {}`", sig.path, mac.name),
                    ));
                    continue;
                }
                let valid = match param.kind {
                    LibraryAttrKind::Keyword(words) => {
                        attr_val_simple_word(value).is_some_and(|w| words.contains(&w))
                    }
                    LibraryAttrKind::IntRange { min, max } => matches!(
                        value,
                        AttrVal::Expr(Expr::Literal(Literal::Int(s)))
                            if s.replace('_', "").parse::<u64>().is_ok_and(|n| (min..=max).contains(&n))
                    ),
                    LibraryAttrKind::Bool => {
                        matches!(value, AttrVal::Expr(Expr::Literal(Literal::Bool(_))))
                    }
                    LibraryAttrKind::FieldRef => attr_val_as_field_path(value).is_some(),
                    LibraryAttrKind::SymbolRef => attr_val_as_path(value).is_some(),
                    LibraryAttrKind::SymbolRefList => match value {
                        AttrVal::List {
                            items,
                            fat_arrow: None,
                        } => items.iter().all(|it| attr_val_as_path(it).is_some()),
                        _ => attr_val_as_path(value).is_some(),
                    },
                };
                if !valid {
                    diagnostics.push(Diagnostic::error(
                        "E_ATTR_TYPE",
                        span,
                        format!(
                            "invalid value for attribute `{k}` on `@{} {}`",
                            sig.path, mac.name
                        ),
                    ));
                } else if param.missing_code == "E_LIB_HIDDEN_ASSUMPTION"
                    && attr_val_as_paths(value).is_empty()
                {
                    diagnostics.push(Diagnostic::error(
                        "E_LIB_HIDDEN_ASSUMPTION",
                        span,
                        format!(
                            "`@{} {}` requires explicit non-empty `relaxed_by: [...]` argument (M1)",
                            sig.path, mac.name
                        ),
                    ));
                }
            }
        }
    }

    for param in sig.params {
        if param.required && !seen.contains(param.name) {
            let msg = if param.missing_code == "E_LIB_HIDDEN_ASSUMPTION" {
                format!(
                    "`@{} {}` requires explicit non-empty `relaxed_by: [...]` argument (M1)",
                    sig.path, mac.name
                )
            } else {
                format!(
                    "missing required attribute `{}` on `@{} {}`",
                    param.name, sig.path, mac.name
                )
            };
            diagnostics.push(Diagnostic::error(param.missing_code, span, msg));
        }
    }

    let allowed_body: Vec<&str> = sig.body_fields.iter().map(|b| b.name).collect();
    let allowed_body_str = allowed_body.join(", ");
    let mut seen_body: BTreeSet<&str> = BTreeSet::new();
    let mut payload_ty: Option<&TypeExpr> = None;

    if let Some(items) = &mac.body {
        for item in items {
            let Some(spec) = sig
                .body_fields
                .iter()
                .find(|b| b.name == item.name.as_str())
            else {
                diagnostics.push(Diagnostic::error(
                    "E_UNKNOWN_ATTR",
                    item.span,
                    format!(
                        "unknown body field `{}` on `@{} {}` (allowed: {allowed_body_str})",
                        item.name, sig.path, mac.name
                    ),
                ));
                continue;
            };
            if !seen_body.insert(spec.name) {
                diagnostics.push(Diagnostic::error(
                    "E_ATTR_TYPE",
                    item.span,
                    format!(
                        "duplicate body field `{}` on `@{} {}`",
                        item.name, sig.path, mac.name
                    ),
                ));
                continue;
            }
            match (&item.kind, spec.kind) {
                (MacroBodyKind::Field(ty), LibraryBodyKind::TypeField) => {
                    if payload_member(&item.name) {
                        payload_ty = Some(ty);
                    }
                }
                (MacroBodyKind::Assign(_), LibraryBodyKind::TypeField) => {
                    diagnostics.push(Diagnostic::error(
                        "E_ATTR_TYPE",
                        item.span,
                        format!(
                            "body field `{}` on `@{} {}` expects typed declaration (`{}: Type`)",
                            item.name, sig.path, mac.name, item.name
                        ),
                    ));
                }
            }
        }
    }

    for spec in sig.body_fields {
        if spec.required && !seen_body.contains(spec.name) {
            diagnostics.push(Diagnostic::error(
                "E_ATTR_TYPE",
                span,
                format!(
                    "missing required body field `{}` on `@{} {}`",
                    spec.name, sig.path, mac.name
                ),
            ));
        }
    }

    // Validate `payload.<field>` references in `per:` and `dedup_key:` against inline record payloads.
    if let Some(ty) = payload_ty {
        for attr_name in ["per", "dedup_key"] {
            if let Some(val) = find_named(&mac.args, attr_name)
                && let Some(fp) = attr_val_as_field_path(val)
                && fp.path.segments.len() == 1
                && fp.path.segments[0] == "payload"
                && !fp.fields.is_empty()
                && !record_type_has_field_path(ty, &fp.fields)
            {
                diagnostics.push(Diagnostic::error(
                    "E_ATTR_TYPE",
                    span,
                    format!(
                        "`{attr_name}: payload.{}` does not match any field of `payload` on `@{} {}`",
                        fp.fields.join("."),
                        sig.path,
                        mac.name
                    ),
                ));
            }
        }
    }
}

fn record_type_has_field_path(ty: &TypeExpr, fields: &[String]) -> bool {
    let Some((first, rest)) = fields.split_first() else {
        return true;
    };
    let BaseType::Record {
        fields: rec_fields, ..
    } = &ty.base
    else {
        // Non-record named/alias payload types are validated later by E0 once resolved.
        return true;
    };
    let Some(found) = rec_fields.iter().find(|f| f.name == *first) else {
        return false;
    };
    if rest.is_empty() {
        true
    } else {
        record_type_has_field_path(&found.ty, rest)
    }
}

/// Validates `M1` post-expansion invariant: synthesized component ports must not smuggle
/// undeclared relaxations outside `caller_relaxed_by`.
pub fn validate_m1_relaxations(
    caller_relaxed_by: &[Path],
    members: &[CompMember],
    span: Span,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let allowed: BTreeSet<String> = caller_relaxed_by
        .iter()
        .map(|p| p.segments.join("::"))
        .collect();
    for member in members {
        if !matches!(member.kind, CompMemberKind::Port(_)) {
            continue;
        }
        if let Some(val) = find_named(&member.bracket_attrs, "relaxed_by") {
            for p in attr_val_as_paths(val) {
                let key = p.segments.join("::");
                if !allowed.contains(&key) {
                    diagnostics.push(Diagnostic::error(
                        "E_LIB_HIDDEN_ASSUMPTION",
                        span,
                        format!(
                            "macro expansion introduced undeclared relaxation `{key}` not in caller `relaxed_by` (M1)"
                        ),
                    ));
                }
            }
        }
    }
}

/// The generator body has a single typed member in both language versions.
pub(crate) fn payload_member(name: &str) -> bool {
    name == "payload"
}
