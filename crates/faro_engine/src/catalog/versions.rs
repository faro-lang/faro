//! Check selector form and duplication before unsupported values.
//!
//! Header checks work even without a parsed tree.

use std::{collections::BTreeMap, sync::Arc};

use faro_syntax::{
    diag::Span,
    syntax::{
        authored::{Document, parse_document},
        lexer,
        token::{Token, TokenKind as K},
    },
};

use crate::{
    M9_PAIR,
    candidate::{
        Stage,
        diagnostics::{Category, Diagnostics, Issue, Location, Remedy, Site},
        recovery,
    },
};

use super::{
    manifest::{manifest_key, manifest_lines, namespace_matches_path, normalized_key},
    snapshot::{Origin, Revision, Snapshot},
};

/// Complete, versioned authored documents. No names have been bound.
pub type VersionedCatalog = (Arc<Revision>, BTreeMap<String, Document>);

const INVALID: &str = "E_VERSION_INVALID";
const LANGUAGE: &str = "E_UNSUPPORTED_FARO_VERSION";
const LIBRARY: &str = "E_UNSUPPORTED_STD_VERSION";

#[derive(Clone, Copy)]
struct Assignment<'a> {
    key: Span,
    value: Span,
    literal: Option<&'a str>,
}

#[derive(Default)]
struct Selector<'a> {
    entries: Vec<Assignment<'a>>,
    section_end: Option<usize>,
}

fn selector_issue(
    site: &Site<'_>,
    code: &'static str,
    span: Span,
    key: &'static str,
    expected: &'static str,
) -> Issue {
    let observed = site
        .input
        .text
        .get(span.start..span.end)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let stage = if site.path == "faro.toml" {
        Stage::Manifest
    } else {
        Stage::Header
    };
    site.issue(
        stage,
        Category::Version,
        code,
        span,
        Remedy::Selector {
            key,
            expected,
            observed,
        },
    )
}

impl Selector<'_> {
    fn check(&self, site: &Site<'_>, language: bool, errors: &mut Vec<Issue>) -> Option<Location> {
        let (key, expected, unsupported) = if language {
            ("faro", M9_PAIR.0, LANGUAGE)
        } else {
            ("std", M9_PAIR.1, LIBRARY)
        };
        let Some((first, rest)) = self.entries.split_first() else {
            let at = self.section_end.unwrap_or(site.input.text.len());
            errors.push(selector_issue(
                site,
                "E_VERSION_REQUIRED",
                Span::new(at, at),
                key,
                expected,
            ));
            return None;
        };
        for later in rest {
            let mut issue = selector_issue(site, INVALID, later.key, key, expected);
            issue.related.push(site.location(first.key));
            errors.push(issue);
        }
        if first.literal.is_none() {
            errors.push(selector_issue(site, INVALID, first.value, key, expected));
        } else if rest.is_empty() && first.literal != Some(expected) {
            errors.push(selector_issue(
                site,
                unsupported,
                first.value,
                key,
                expected,
            ));
        }
        Some(site.location(first.value))
    }
}

fn assignment<'a>(start: usize, line: &'a str, key: &str, bare: bool) -> Assignment<'a> {
    let key_span = Span::new(start, start + key.len());
    let tail = line.get(key.len()..).unwrap_or_default().trim_start();
    let value = tail.strip_prefix('=').map(str::trim_start);
    let raw = value.unwrap_or(tail);
    let end = start + line.len();
    let span = Span::new(end - raw.len(), end);
    let literal = value
        .and_then(|v| v.strip_prefix('"'))
        .and_then(|v| v.strip_suffix('"'))
        .filter(|v| bare && !v.contains(['"', '\\']));
    Assignment {
        key: key_span,
        value: if bare { span } else { key_span },
        literal,
    }
}

fn selectors(site: &Site<'_>, errors: &mut Vec<Issue>) -> Option<Location> {
    let mut language = Selector::default();
    let mut library = Selector::default();
    let mut section = "";
    let text = &site.input.text;
    for (start, line) in manifest_lines(text) {
        if line.starts_with('[') {
            match section {
                "[catalog]" => language.section_end = Some(start),
                "[libs]" => library.section_end = Some(start),
                _ => {}
            }
            section = line;
            match section {
                "[catalog]" => language.section_end = Some(text.len()),
                "[libs]" => library.section_end = Some(text.len()),
                _ => {}
            }
            continue;
        }
        let key = manifest_key(line);
        let normalized = normalized_key(key);
        let (selector, bare) = match (section, normalized.as_str()) {
            ("[catalog]", "faro") => (&mut language, key == "faro"),
            ("[libs]", "std") => (&mut library, key == "std"),
            ("" | "[catalog]", "catalog.faro") => (&mut language, false),
            ("" | "[libs]", "libs.std") => (&mut library, false),
            ("[libs]", _) => {
                let span = Span::new(start, start + key.len());
                errors.push(selector_issue(
                    site,
                    "E_UNSUPPORTED_LIBRARY",
                    span,
                    "library",
                    "std",
                ));
                continue;
            }
            _ => continue,
        };
        selector.entries.push(assignment(start, line, key, bare));
    }
    let primary = language.check(site, true, errors);
    library.check(site, false, errors);
    primary
}

fn header_failure(tokens: &[Token]) -> Option<(&'static str, Span)> {
    let mut iter = tokens.iter().skip_while(|t| t.kind == K::DocComment);
    let first = iter.next()?;
    if first.kind != K::Ident || first.text != "faro" {
        return None;
    }
    let value = iter.next()?;
    if matches!(value.kind, K::KwNamespace | K::Eof | K::DocComment) {
        let at = first.span.end;
        return Some((INVALID, Span::new(at, at)));
    }
    if value.kind != K::DecLit {
        return Some((INVALID, value.span));
    }
    let mut span = value.span;
    let mut patch = false;
    let mut next = iter.next()?;
    if next.kind == K::Dot {
        let Some(number) = iter.next() else {
            return Some((INVALID, next.span));
        };
        if number.kind != K::IntLit
            || next.span.start != span.end
            || number.span.start != next.span.end
        {
            return Some((INVALID, next.span));
        }
        patch = true;
        span.end = number.span.end;
        next = iter.next()?;
    }
    while next.kind == K::DocComment {
        next = iter.next()?;
    }
    if matches!(next.kind, K::DecLit | K::IntLit | K::StrLit | K::Dot)
        || (next.kind == K::Ident && next.text == "faro")
    {
        return Some((INVALID, next.span));
    }
    if !matches!(next.kind, K::KwNamespace | K::Eof) && next.span.start == span.end {
        return Some((INVALID, next.span));
    }
    if patch || value.text != M9_PAIR.0 {
        return Some((LANGUAGE, span));
    }
    None
}

/// Only accepted documents may reach this process-local cache. The parser
/// ABI and grammar cannot change inside a process or through a source edit.
pub struct Parsed {
    implementation: (&'static str, &'static str, &'static str),
    catalog: VersionedCatalog,
}
impl Parsed {
    const VERSION: (&'static str, &'static str, &'static str) =
        (env!("CARGO_PKG_VERSION"), M9_PAIR.0, "authored-1");
    /// Consume the preceding complete catalog, retaining no checked facts.
    pub(crate) const fn accepted(catalog: VersionedCatalog) -> Self {
        Self {
            implementation: Self::VERSION,
            catalog,
        }
    }
    fn take(&mut self, revision: &Revision, path: &str, text: &str) -> Option<Document> {
        let (old, documents) = &mut self.catalog;
        if self.implementation != Self::VERSION
            || old.catalog != revision.catalog
            || old.root != revision.root
            || old.manifest != revision.manifest
            || old.catalog.is_none() && old.origin != revision.origin
            || old.files.get(path)?.text != text
            || documents.get(path)?.source.text != text
        {
            return None;
        }
        documents.remove(path)
    }
}

fn file_checks(
    snapshot: &Snapshot,
    mut prior: Option<Parsed>,
    hits: &mut usize,
    selector: Option<&Location>,
) -> Result<VersionedCatalog, Diagnostics> {
    let revision = &snapshot.revision;
    let mut documents = BTreeMap::new();
    let mut errors = Vec::new();
    for (path, input) in &revision.files {
        if let Some(doc) = prior
            .as_mut()
            .and_then(|p| p.take(revision, path, &input.text))
        {
            documents.insert(path.clone(), doc);
            *hits += 1;
            continue;
        }
        let parsed = parse_document(&input.text);
        // The parser preserves recovery ranges but no source table if the
        // entire tree is absent. Its token indices refer to this same lexer.
        let fallback;
        let tokens = if let Some(doc) = &parsed.result.value {
            &doc.source.tokens
        } else {
            fallback = lexer::lex(&input.text);
            &fallback.tokens
        };
        let namespace = parsed
            .result
            .value
            .as_ref()
            .map(|doc| doc.namespace.segments.join("::"))
            .unwrap_or_default();
        let site = Site {
            revision,
            path,
            input,
            namespace: &namespace,
        };
        if let Some((code, span)) = header_failure(tokens) {
            let mut issue = selector_issue(&site, code, span, "header", M9_PAIR.0);
            issue.related.extend(selector.cloned());
            errors.push(issue);
        }
        recovery::diagnose(&site, tokens, &parsed, &mut errors);
        if let Some(doc) = parsed.result.value {
            if revision.origin != Origin::Standalone
                && !namespace_matches_path(&doc.namespace.segments, path)
            {
                let span = namespace_span(&doc);
                errors.push(site.issue(
                    Stage::Syntax,
                    Category::Structure,
                    "E_NAMESPACE_PATH_MISMATCH",
                    span,
                    Remedy::Namespace(namespace.clone()),
                ));
            }
            documents.insert(path.clone(), doc);
        }
    }
    if errors.is_empty() {
        Ok((Arc::clone(revision), documents))
    } else {
        let stage = if errors.iter().any(|issue| issue.stage == Stage::Header) {
            Stage::Header
        } else {
            Stage::Syntax
        };
        Err(Diagnostics::new(stage, errors))
    }
}

fn namespace_span(doc: &Document) -> Span {
    let mut tokens = doc
        .source
        .tokens
        .iter()
        .skip_while(|t| t.kind != K::KwNamespace)
        .skip(1);
    let mut span = tokens.next().map_or_else(Span::default, |t| t.span);
    while let (Some(separator), Some(name)) = (tokens.next(), tokens.next()) {
        if separator.kind != K::ColonColon {
            break;
        }
        span.end = name.span.end;
    }
    span
}

/// Validate manifest selectors first, then preflight all headers and syntax.
///
/// # Errors
/// Returns diagnostics with no usable partial catalog on any failure.
pub fn validate(snapshot: &Snapshot) -> Result<VersionedCatalog, Diagnostics> {
    validate_with(snapshot, None, &mut 0)
}

/// Always check the manifest before moving compatible prior documents.
///
/// # Errors
/// Returns diagnostics alone, as in `validate`.
pub fn validate_with(
    snapshot: &Snapshot,
    prior: Option<Parsed>,
    hits: &mut usize,
) -> Result<VersionedCatalog, Diagnostics> {
    let selector = manifest_checks(snapshot)?;
    file_checks(snapshot, prior, hits, selector.as_ref())
}

/// Validate both selectors before any other manifest metadata except root.
///
/// # Errors
/// Reports all independent selector problems.
pub(super) fn manifest_checks(snapshot: &Snapshot) -> Result<Option<Location>, Diagnostics> {
    let revision = &snapshot.revision;
    let mut errors = Vec::new();
    let selector = revision.manifest.as_ref().and_then(|input| {
        selectors(
            &Site {
                revision,
                path: "faro.toml",
                input,
                namespace: "",
            },
            &mut errors,
        )
    });
    if errors.is_empty() {
        Ok(selector)
    } else {
        Err(Diagnostics::new(Stage::Manifest, errors))
    }
}
