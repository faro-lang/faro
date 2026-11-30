//! Macro signature validation (`LibrarySignature`) and `M1` assumption checks.

use std::collections::BTreeSet;

use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{
    AssumesSpec, AttrItem, AttrKey, AttrVal, BaseType, CompMember, CompMemberKind, Expr, Literal,
    MacroBodyItem, MacroCall, Path, PortBodyItem, TypeExpr,
};

use super::macros::attr_val_simple_word;
use super::patterns::{attr_val_as_path, attr_val_as_paths, find_named};
use super::{LibraryAttrKind, LibraryBodyKind, LibrarySignature};

#[allow(clippy::too_many_lines)]
pub(super) fn validate_macro_signature(
    sig: &LibrarySignature,
    mac: &MacroCall,
    span: Span,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let allowed = sig.attr_names.join(", ");
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for attr in &mac.attrs {
        match attr {
            AttrItem::Positional(_) => {
                diagnostics.push(Diagnostic::error(
                    "E_ATTR_TYPE",
                    span,
                    format!(
                        "`{}! {}` expects named attributes (allowed: {allowed})",
                        sig.path, mac.name
                    ),
                ));
            }
            AttrItem::Named {
                key: AttrKey::Outcome(..),
                ..
            } => {
                diagnostics.push(Diagnostic::error(
                    "E_ATTR_TYPE",
                    span,
                    format!(
                        "`{}! {}` expects simple attribute names (allowed: {allowed})",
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
                            "unknown attribute `{k}` on `{}! {}` (allowed: {allowed})",
                            sig.path, mac.name
                        ),
                    ));
                    continue;
                };
                if !seen.insert(param.name) {
                    diagnostics.push(Diagnostic::error(
                        "E_ATTR_TYPE",
                        span,
                        format!("duplicate attribute `{k}` on `{}! {}`", sig.path, mac.name),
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
                    LibraryAttrKind::FieldRef => matches!(
                        value,
                        AttrVal::Expr(Expr::Ref(r))
                            if r.tag.is_none() && r.field_path.path.segments.len() == 1
                    ),
                    LibraryAttrKind::SymbolRef => attr_val_as_path(value).is_some(),
                    LibraryAttrKind::SymbolRefList => match value {
                        AttrVal::List {
                            items,
                            suffix: None,
                        } => items.iter().all(|it| attr_val_as_path(it).is_some()),
                        _ => attr_val_as_path(value).is_some(),
                    },
                };
                if !valid {
                    diagnostics.push(Diagnostic::error(
                        "E_ATTR_TYPE",
                        span,
                        format!(
                            "invalid value for attribute `{k}` on `{}! {}`",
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
                            "`{}! {}` requires explicit non-empty `assumes: [...]` argument (M1)",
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
                    "`{}! {}` requires explicit non-empty `assumes: [...]` argument (M1)",
                    sig.path, mac.name
                )
            } else {
                format!(
                    "missing required attribute `{}` on `{}! {}`",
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
            match item {
                MacroBodyItem::Description(_) => {
                    let Some(spec) = sig.body_fields.iter().find(|b| b.name == "description")
                    else {
                        diagnostics.push(Diagnostic::error(
                            "E_UNKNOWN_ATTR",
                            span,
                            format!(
                                "unknown body item `description` on `{}! {}` (allowed: {allowed_body_str})",
                                sig.path, mac.name
                            ),
                        ));
                        continue;
                    };
                    if !seen_body.insert(spec.name) {
                        diagnostics.push(Diagnostic::error(
                            "E_ATTR_TYPE",
                            span,
                            format!(
                                "duplicate body item `description` on `{}! {}`",
                                sig.path, mac.name
                            ),
                        ));
                    }
                }
                MacroBodyItem::Field { name, ty } => {
                    let Some(spec) = sig.body_fields.iter().find(|b| b.name == name.as_str())
                    else {
                        diagnostics.push(Diagnostic::error(
                            "E_UNKNOWN_ATTR",
                            span,
                            format!(
                                "unknown body field `{name}` on `{}! {}` (allowed: {allowed_body_str})",
                                sig.path, mac.name
                            ),
                        ));
                        continue;
                    };
                    if !seen_body.insert(spec.name) {
                        diagnostics.push(Diagnostic::error(
                            "E_ATTR_TYPE",
                            span,
                            format!(
                                "duplicate body field `{name}` on `{}! {}`",
                                sig.path, mac.name
                            ),
                        ));
                        continue;
                    }
                    if spec.kind != LibraryBodyKind::TypeField {
                        diagnostics.push(Diagnostic::error(
                            "E_ATTR_TYPE",
                            span,
                            format!(
                                "invalid kind for body field `{name}` on `{}! {}`",
                                sig.path, mac.name
                            ),
                        ));
                        continue;
                    }
                    if name == "payload" {
                        payload_ty = Some(ty);
                    }
                }
                MacroBodyItem::Assign { name, .. } => {
                    if let Some(spec) = sig.body_fields.iter().find(|b| b.name == name.as_str()) {
                        seen_body.insert(spec.name);
                        let expected = match spec.kind {
                            LibraryBodyKind::Description => "expected `description \"...\"`",
                            LibraryBodyKind::TypeField => "expected typed field",
                        };
                        diagnostics.push(Diagnostic::error(
                            "E_ATTR_TYPE",
                            span,
                            format!(
                                "invalid kind for body field `{name}` on `{}! {}` ({expected})",
                                sig.path, mac.name
                            ),
                        ));
                    } else {
                        diagnostics.push(Diagnostic::error(
                            "E_UNKNOWN_ATTR",
                            span,
                            format!(
                                "unknown body field `{name}` on `{}! {}` (allowed: {allowed_body_str})",
                                sig.path, mac.name
                            ),
                        ));
                    }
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
                    "missing required body field `{}` on `{}! {}`",
                    spec.name, sig.path, mac.name
                ),
            ));
        }
    }

    if let Some(mut cur_ty) = payload_ty {
        let mut is_optional = cur_ty.optional;
        while let BaseType::Option(inner) = &cur_ty.base {
            is_optional = true;
            cur_ty = inner;
            is_optional |= cur_ty.optional;
        }
        if let BaseType::Record(record_fields) = &cur_ty.base {
            for param in sig
                .params
                .iter()
                .filter(|p| matches!(p.kind, LibraryAttrKind::FieldRef))
            {
                if let Some(AttrVal::Expr(Expr::Ref(r))) = find_named(&mac.attrs, param.name)
                    && r.tag.is_none()
                    && r.field_path.path.segments.len() == 1
                {
                    if param.name == "partition"
                        && r.field_path.fields.is_empty()
                        && r.field_path.path.segments[0] == "global"
                    {
                        continue;
                    }
                    let mut full_chain: Vec<&str> =
                        Vec::with_capacity(1 + r.field_path.fields.len());
                    full_chain.push(r.field_path.path.segments[0].as_str());
                    full_chain.extend(r.field_path.fields.iter().map(String::as_str));
                    let stripped_chain: Option<Vec<&str>> = (r.field_path.path.segments[0]
                        == "payload"
                        && !r.field_path.fields.is_empty())
                    .then(|| r.field_path.fields.iter().map(String::as_str).collect());
                    if is_optional {
                        let display_chain = stripped_chain.as_deref().unwrap_or(&full_chain);
                        diagnostics.push(Diagnostic::error(
                            "E_ATTR_TYPE",
                            span,
                            format!(
                                "attribute `{}` cannot project field `{}` through optional inline record payload on `{}! {}`",
                                param.name,
                                display_chain.join("."),
                                sig.path,
                                mac.name
                            ),
                        ));
                        continue;
                    }
                    let exists = record_field_chain_exists(record_fields, &full_chain)
                        || stripped_chain
                            .as_deref()
                            .is_some_and(|c| record_field_chain_exists(record_fields, c));
                    if !exists {
                        let display_chain = stripped_chain.as_deref().unwrap_or(&full_chain);
                        diagnostics.push(Diagnostic::error(
                            "E_ATTR_TYPE",
                            span,
                            format!(
                                "attribute `{}` references unknown payload field `{}` on `{}! {}`",
                                param.name,
                                display_chain.join("."),
                                sig.path,
                                mac.name
                            ),
                        ));
                    }
                }
            }
        }
    }
}

pub(super) fn record_field_chain_exists(
    mut fields: &[crate::syntax::ast::RecordField],
    chain: &[&str],
) -> bool {
    for (idx, seg) in chain.iter().enumerate() {
        let Some(field) = fields.iter().find(|f| f.name == *seg) else {
            return false;
        };
        if idx + 1 < chain.len() {
            if field.ty.optional {
                return false;
            }
            let BaseType::Record(nested) = &field.ty.base else {
                return false;
            };
            fields = nested;
        }
    }
    !chain.is_empty()
}

/// Validates Rule `M1`: every assumption referenced by synthesized ports must come from caller args.
pub fn validate_m1_assumptions(
    caller_assumes: &[Path],
    members: &[CompMember],
    span: Span,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let allowed: BTreeSet<String> = caller_assumes
        .iter()
        .map(|p| p.segments.join("::"))
        .collect();
    for member in members {
        if let CompMemberKind::Port(port) = &member.kind
            && let Some(body) = &port.tail.body
        {
            for item in body {
                if let PortBodyItem::Assumes(AssumesSpec::List(paths)) = item {
                    for p in paths {
                        let key = p.segments.join("::");
                        if !allowed.contains(&key) {
                            diagnostics.push(Diagnostic::error(
                                "E_LIB_HIDDEN_ASSUMPTION",
                                span,
                                format!(
                                    "library expansion injected undeclared assumption `{key}` (M1)"
                                ),
                            ));
                        }
                    }
                }
            }
        }
    }
}
