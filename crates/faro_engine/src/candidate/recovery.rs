//! Translate diagnostic-only ranges without constructing declarations or resolving names.
//!
//! A failed parse may have no document at all.

use faro_syntax::{
    diag::Span,
    syntax::{
        authored::{AuthoredParse, PolicyRole as Role, RecoverySite},
        token::{Token, TokenKind as K},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use super::{
    Stage,
    diagnostics::{Category, Issue, Occurrence, Remedy, Site},
};

/// Direct-only keys, shared by diagnostic recovery and subsequent ownership
/// validation. The argument must be a label, never a value or comment.
pub fn direct_only(label: &str) -> bool {
    matches!(
        label,
        "relaxed_by"
            | "without_relaxations"
            | "unless_relaxed_by"
            | "retry_effect"
            | "external_failure"
            | "dead_letter_failure"
    )
}

fn operand_literal(tokens: &[Token]) -> bool {
    match tokens {
        [one] => matches!(one.kind, K::IntLit | K::KwTrue | K::KwFalse),
        [minus, n] => minus.kind == K::Minus && n.kind == K::IntLit,
        _ => false,
    }
}

fn parameter(
    site: &Site<'_>,
    code: &'static str,
    span: Span,
    related: Span,
    role: &'static str,
) -> Issue {
    let mut issue = site.issue(
        Stage::Syntax,
        Category::Parameter,
        code,
        span,
        Remedy::Parameter(role),
    );
    issue.related.push(site.location(related));
    issue
}

fn hidden(
    site: &Site<'_>,
    label: &RecoverySite,
    parent: Option<&RecoverySite>,
    context: Option<Span>,
    key: &str,
) -> Option<Issue> {
    let parent = parent?;
    if !direct_only(key)
        || (matches!(parent.role, Role::Formal | Role::Actual)
            && label.tokens.start == parent.tokens.start)
    {
        return None;
    }
    let mut issue = site.issue(
        Stage::Syntax,
        Category::Ownership,
        "E_HIDDEN_CONSENT",
        label.span,
        Remedy::Direct(key.to_owned()),
    );
    issue.related.push(site.location(context?));
    Some(issue)
}

const fn extent(tokens: &[Token], fallback: Span) -> Span {
    match (tokens.first(), tokens.last()) {
        (Some(first), Some(last)) => first.span.merge(last.span),
        _ => fallback,
    }
}

fn parameter_error(
    site: &Site<'_>,
    entry: &RecoverySite,
    group: &[Token],
    parent: Option<&RecoverySite>,
    tokens: &[Token],
) -> Option<Issue> {
    match entry.role {
        Role::Formal => {
            let span = entry.malformed_type(tokens)?;
            return Some(parameter(site, "E_POLICY_TYPE", span, entry.span, "type"));
        }
        Role::Default if !operand_literal(group) => {
            return Some(parameter(
                site,
                "E_POLICY_DEFAULT",
                entry.span,
                parent?.span,
                "default",
            ));
        }
        Role::Actual => {
            let valid = match group {
                [name, colon, rest @ ..] if name.kind == K::Ident && colon.kind == K::Colon => {
                    operand_literal(rest) || matches!(rest, [t] if t.kind == K::Ident)
                }
                _ => false,
            };
            if !valid {
                return Some(parameter(
                    site,
                    "E_POLICY_CALL",
                    parent?.span,
                    entry.span,
                    "actual",
                ));
            }
        }
        Role::Declaration
            if matches!(group, [_, _, open, close, ..]
            if open.kind == K::LParen && close.kind == K::RParen) =>
        {
            return Some(parameter(
                site,
                "E_POLICY_CALL",
                entry.span,
                extent(group.get(2..4)?, entry.span),
                "signature",
            ));
        }
        _ => {}
    }
    None
}

/// Lift errors and independent ownership evidence from the original parse.
pub fn diagnose(
    site: &Site<'_>,
    tokens: &[Token],
    parsed: &AuthoredParse,
    errors: &mut Vec<Issue>,
) {
    let diagnostics = &parsed.result.diagnostics;
    let sites: Arc<[RecoverySite]> = Arc::from(parsed.recovery.as_slice());
    let mut contexts = Vec::with_capacity(sites.len());
    let mut specific = Vec::new();
    let mut covered_end = 0;
    for (id, entry) in sites.iter().enumerate() {
        let parent = entry.parent.and_then(|index| sites.get(index));
        let context = match entry.role {
            Role::Default | Role::Actual | Role::Declaration | Role::Spread => Some(entry.span),
            _ => entry
                .parent
                .and_then(|index| contexts.get(index).copied().flatten()),
        };
        contexts.push(context);
        let Some(group) = tokens.get(entry.tokens.clone()) else {
            continue;
        };
        let issue = if entry.role == Role::Label {
            group
                .first()
                .and_then(|key| hidden(site, entry, parent, context, &key.text))
        } else {
            parameter_error(site, entry, group, parent, tokens).inspect(|_| {
                // Recovery is in preorder. A prefix maximum preserves coverage
                // of outer diagnostics even through nested erroneous operands.
                covered_end = covered_end.max(entry.span.end);
                specific.push((entry.span.start, covered_end));
            })
        };
        if let Some(mut issue) = issue {
            issue.occurrence = Some(Occurrence {
                leaf: id,
                sites: Arc::clone(&sites),
            });
            errors.push(issue);
        }
    }
    let incomplete_steps: BTreeSet<_> = parsed.repairs.iter().filter_map(|r| r.steps).collect();
    let locations: BTreeMap<_, _> = parsed
        .locations
        .iter()
        .map(|r| ((r.code, r.primary.start, r.primary.end), r))
        .collect();
    for (id, diag) in diagnostics.iter().enumerate() {
        let count = specific.partition_point(|(start, _)| *start <= diag.span.start);
        if diag.code == "E_PARSE" && count > 0 && specific[count - 1].1 >= diag.span.start {
            continue;
        }
        let category = match diag.code {
            "E_EMPTY_FLOW" | "E_DUPLICATE_SECTION" => Category::Structure,
            _ => Category::Syntax,
        };
        let repair = parsed
            .repairs
            .binary_search_by_key(&id, |r| r.diagnostic)
            .ok()
            .and_then(|index| parsed.repairs.get(index));
        let mut issue = site.issue(
            Stage::Syntax,
            category,
            diag.code,
            repair.map_or(diag.span, |r| r.primary),
            Remedy::Syntax(diag.message.clone()),
        );
        if let Some(repair) = repair {
            issue.related.push(site.location(repair.enclosing));
        }
        if let Some(sites) = locations.get(&(diag.code, diag.span.start, diag.span.end)) {
            // A dropped malformed step does not establish an empty flow.
            if diag.code == "E_EMPTY_FLOW"
                && sites
                    .related
                    .iter()
                    .any(|s| incomplete_steps.contains(&s.start))
            {
                continue;
            }
            issue
                .related
                .extend(sites.related.iter().map(|&s| site.location(s)));
        }
        errors.push(issue);
    }
    if diagnostics.is_empty() && parsed.result.value.is_none() {
        let at = site.input.text.len();
        errors.push(site.issue(
            Stage::Syntax,
            Category::Syntax,
            "E_PARSE",
            Span::new(at, at),
            Remedy::Syntax("missing document".to_owned()),
        ));
    }
}
