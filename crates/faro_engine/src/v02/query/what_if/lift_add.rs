//! Hypothetical relaxation addition (`assume.add`) for `v0.2` `faro_what_if`.

use faro_syntax::diag::Span;
use faro_syntax::v02::ast::{
    AttrItem, AttrKey, AttrVal, Expr, FieldPath, Path, RelaxationEntry, RelaxationsDecl, TopEntry,
    TopEntryKind,
};
use faro_syntax::v02::ast_flow::ConcurrencyBlock;

use crate::v02::catalog::Catalog;
use crate::v02::query::patch::PatchError;

/// Parses and injects hypothetical relaxations into `catalog` (declaring them in `relaxations {}`
/// and wiring them into local flows' `concurrency { relaxed_by: [...] }`).
///
/// # Errors
///
/// Returns [`PatchError`] if a specification is empty or references an unknown namespace.
#[allow(clippy::too_many_lines)]
pub fn add_assumptions(
    catalog: &mut Catalog,
    default_ns: Option<&str>,
    specs: &[String],
) -> Result<(), Vec<PatchError>> {
    let mut errors = Vec::new();
    for (idx, raw) in specs.iter().enumerate() {
        let trimmed = raw.trim();
        let single_colon = trimmed
            .as_bytes()
            .windows(3)
            .position(|w| w[0] != b':' && w[1] == b':' && w[2] != b':')
            .map(|i| i + 1)
            .or_else(|| {
                if trimmed.ends_with(':') && !trimmed.ends_with("::") {
                    Some(trimmed.len() - 1)
                } else {
                    None
                }
            });
        let (target_str, text) = single_colon.map_or(
            (trimmed, "Hypothetical relaxation added via what-if."),
            |pos| {
                (
                    trimmed[..pos].trim(),
                    trimmed[pos + 1..].trim().trim_matches('"'),
                )
            },
        );
        if target_str.is_empty() {
            errors.push(PatchError {
                code: "E_OP_APPLY",
                op_index: idx,
                target: raw.clone(),
                message: "empty relaxation name in `assume.add`".to_owned(),
                callsite: None,
                nearest: Vec::new(),
            });
            continue;
        }
        let (ns, name) = if let Some((ns_part, item)) = target_str.rsplit_once("::") {
            (ns_part.to_owned(), item.to_owned())
        } else if let Some(dns) = default_ns {
            (dns.to_owned(), target_str.to_owned())
        } else if let Some(only_ns) = catalog.files.keys().next() {
            (only_ns.clone(), target_str.to_owned())
        } else {
            errors.push(PatchError {
                code: "E_UNKNOWN_ID",
                op_index: idx,
                target: target_str.to_owned(),
                message: format!("cannot resolve namespace for relaxation `{target_str}`"),
                callsite: None,
                nearest: Vec::new(),
            });
            continue;
        };
        let Some(cf) = catalog.files.get_mut(&ns) else {
            errors.push(PatchError {
                code: "E_UNKNOWN_ID",
                op_index: idx,
                target: target_str.to_owned(),
                message: format!("unknown namespace `{ns}` for `assume.add`"),
                callsite: None,
                nearest: Vec::new(),
            });
            continue;
        };

        let already_declared = cf.file.entries.iter().any(|e| {
            matches!(&e.kind, TopEntryKind::Relaxations(rel) if rel.entries.iter().any(|r| r.name == name))
        });
        if !already_declared {
            let new_entry = RelaxationEntry {
                comments: Vec::new(),
                description: None,
                vis: None,
                name: name.clone(),
                text: text.to_owned(),
                span: Span::default(),
            };
            if let Some(rel) = cf.file.entries.iter_mut().find_map(|e| match &mut e.kind {
                TopEntryKind::Relaxations(r) => Some(r),
                _ => None,
            }) {
                rel.entries.push(new_entry);
            } else {
                cf.file.entries.push(TopEntry {
                    comments: Vec::new(),
                    description: None,
                    macro_attrs: Vec::new(),
                    bracket_attrs: Vec::new(),
                    vis: None,
                    kind: TopEntryKind::Relaxations(RelaxationsDecl {
                        entries: vec![new_entry],
                        trailing_comments: Vec::new(),
                        span: Span::default(),
                    }),
                    span: Span::default(),
                });
            }
        }

        // Wire into all flows in `ns` that explicitly specify `relaxed_by` (flows omitting it
        // inherit `[...local, ...]` automatically!).
        for entry in &mut cf.file.entries {
            if let TopEntryKind::Flow(flow) = &mut entry.kind {
                let conc = flow.concurrency.get_or_insert_with(|| ConcurrencyBlock {
                    comments: Vec::new(),
                    inner_comments: Vec::new(),
                    attrs: Vec::new(),
                    trailing_comments: Vec::new(),
                    span: Span::default(),
                });
                if let Some(AttrItem::Named {
                    value: AttrVal::List { items, .. },
                    ..
                }) = conc.attrs.iter_mut().find(|a| {
                    matches!(
                        a,
                        AttrItem::Named {
                            key: AttrKey::Word(k),
                            ..
                        } if k == "relaxed_by"
                    )
                }) {
                    items.push(AttrVal::Expr(Expr::FieldPath(FieldPath {
                        path: Path {
                            segments: vec![name.clone()],
                        },
                        fields: Vec::new(),
                    })));
                }
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_assumptions_creates_missing_relaxations_and_concurrency_blocks_and_handles_errors() {
        let mut cat = Catalog::from_sources(
            "la_t",
            &[(
                "app/bare.faro",
                "faro 0.2\nnamespace App::Bare\npub component c { pub port p() }\npub flow f for c.p { steps { s1: c.p() return ok() } }\n",
            )],
        );
        // `default_ns: None` picks the only namespace and creates both `relaxations {}` & `concurrency {}`!
        assert!(add_assumptions(&mut cat, None, &["r_added".to_owned()]).is_ok());
        // Adding the same relaxation again is idempotent; unknown ns / empty name return errors.
        assert!(add_assumptions(&mut cat, Some("App::Bare"), &["r_added".to_owned()]).is_ok());
        assert!(add_assumptions(&mut cat, Some("App::Bare"), &[String::new()]).is_err());
        assert!(add_assumptions(&mut cat, None, &["NoSuchNs::r_bad".to_owned()]).is_err());

        // Empty catalog with no default_ns -> cannot resolve namespace error.
        let mut empty = Catalog::from_sources("empty", &[]);
        assert!(add_assumptions(&mut empty, None, &["r_x".to_owned()]).is_err());
    }
}
