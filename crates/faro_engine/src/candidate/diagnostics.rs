//! Revision-bound candidate facts.
//! All byte and display positions refer to the same immutable input.

use faro_syntax::diag::{Span, Utf16Range};
use faro_syntax::syntax::authored::RecoverySite;
use std::{cmp::Ordering, sync::Arc};

use super::Stage;
use crate::catalog::snapshot::{Input, Revision};

/// One original site or an offset within an indexed operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// Complete revision identity, not only its digest.
    pub revision: Arc<Revision>,
    /// Catalog-relative file name.
    pub path: String,
    /// Original half-open byte span.
    pub span: Span,
    /// Operation ordinal when the span belongs to a proposed operation.
    pub operation: Option<usize>,
    /// Conversion against the original text, including zero-length insertions.
    pub utf16: Utf16Range,
}

impl Location {
    fn key(&self) -> (&str, usize, usize, Option<usize>) {
        (&self.path, self.span.start, self.span.end, self.operation)
    }
}

/// Diagnostic family from the locked matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// Manifest selector or file header.
    Version,
    /// Lexical or grammatical.
    Syntax,
    /// Structure of the catalog or of a declaration.
    Structure,
    /// Formal, default or actual.
    Parameter,
    /// A policy attempts to grant or remove permission.
    Ownership,
}

/// Unrendered repair facts, private even when the status is visible.
#[derive(Debug, PartialEq, Eq)]
pub enum Remedy {
    /// Required selector and observed bytes, absent at an insertion point.
    Selector {
        /// Selector or header name, even if both assignments are missing.
        key: &'static str,
        /// Selected identifier required by this compiler.
        expected: &'static str,
        /// Literal or malformed token if one was written.
        observed: Option<String>,
    },
    /// Inherited parser message, with the original code kept separately.
    Syntax(String),
    /// Invalid parameter role.
    Parameter(&'static str),
    /// Direct-only choice.
    Direct(String),
    /// Namespace needing correction.
    Namespace(String),
}

/// A constant-size handle into a shared preorder traversal. Each row points
/// to its parent, so arbitrarily deep call paths need no per-label copy.
#[derive(Debug, PartialEq, Eq)]
pub struct Occurrence {
    /// Offending site ordinal in the recovery traversal.
    pub leaf: usize,
    /// Original roles, ranges and parent ordinals for this document.
    pub sites: Arc<[RecoverySite]>,
}

/// Evidence for one occurrence. Related sites preserve their semantic order.
#[derive(Debug, PartialEq, Eq)]
pub struct Issue {
    /// Diagnostic family.
    pub category: Category,
    /// Stable error code.
    pub code: &'static str,
    /// First applicable stage.
    pub stage: Stage,
    /// Original token or insertion point.
    pub primary: Location,
    /// Related sites in contract order.
    pub related: Vec<Location>,
    /// Authored occurrence including every enclosing site.
    pub occurrence: Option<Occurrence>,
    /// Typed information for a repair.
    pub remedy: Remedy,
    namespace: String,
    // Reserved ordering key for cycle starts and budget roots. The current
    // prefix emits only ordinary source diagnostics.
    witness: Option<(String, String, usize)>,
}

impl Issue {
    fn compare(&self, other: &Self) -> Ordering {
        self.witness
            .cmp(&other.witness)
            .then_with(|| self.namespace.cmp(&other.namespace))
            .then_with(|| self.primary.key().cmp(&other.primary.key()))
            .then_with(|| self.code.cmp(other.code))
            .then_with(|| {
                self.related
                    .iter()
                    .map(Location::key)
                    .cmp(other.related.iter().map(Location::key))
            })
            .then_with(|| {
                self.occurrence
                    .as_ref()
                    .map(|o| o.leaf)
                    .cmp(&other.occurrence.as_ref().map(|o| o.leaf))
            })
    }
}

/// Invalid analyses contain no documents. Keep independent raw syntax
/// evidence even when header errors take precedence over body diagnostics.
#[derive(Debug, PartialEq, Eq)]
pub struct Diagnostics {
    /// Stage exposed by the temporary status boundary.
    pub stage: Stage,
    /// Ordered issues in that stage only.
    pub issues: Vec<Issue>,
    /// Unpublished lexical and recovery facts after a failed header.
    pub retained: Vec<Issue>,
}

impl Diagnostics {
    /// Select only the failing stage for ordering. Future restricted
    /// projections must also filter and rebuild sites before sorting them.
    pub fn new(stage: Stage, all: Vec<Issue>) -> Self {
        let mut retained = Vec::new();
        let issues = ordered(all, |issue| {
            if issue.stage == stage {
                Some(issue)
            } else {
                retained.push(issue);
                None
            }
        });
        Self {
            stage,
            issues,
            retained,
        }
    }
}

/// Diagnostic context for exactly one file.
pub struct Site<'a> {
    /// Snapshot revision.
    pub revision: &'a Arc<Revision>,
    /// Catalog-relative path.
    pub path: &'a str,
    /// Input belonging to that path.
    pub input: &'a Input,
    /// Authored namespace, empty when unknown.
    pub namespace: &'a str,
}

impl Site<'_> {
    /// Preserve original bytes and their exact UTF-16 projection.
    pub fn location(&self, span: Span) -> Location {
        Location {
            revision: Arc::clone(self.revision),
            path: self.path.to_owned(),
            span,
            operation: None,
            utf16: self.input.utf16(span),
        }
    }

    /// Build an unprojected issue at this site.
    pub fn issue(
        &self,
        stage: Stage,
        category: Category,
        code: &'static str,
        span: Span,
        remedy: Remedy,
    ) -> Issue {
        Issue {
            category,
            stage,
            code,
            primary: self.location(span),
            related: Vec::new(),
            occurrence: None,
            remedy,
            namespace: self.namespace.to_owned(),
            witness: None,
        }
    }
}

fn ordered(all: Vec<Issue>, project: impl FnMut(Issue) -> Option<Issue>) -> Vec<Issue> {
    let mut visible: Vec<_> = all.into_iter().filter_map(project).collect();
    visible.sort_by(Issue::compare);
    visible
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::snapshot::{Snapshot, Source};

    #[test]
    fn projection_precedes_ordering_and_witness_keys_precede_locations() {
        let input = Snapshot::synthetic(&[Source {
            path: "a.faro".into(),
            text: "abc".into(),
        }])
        .unwrap();
        let site = Site {
            revision: &input.revision,
            path: "a.faro",
            input: &input.revision.files["a.faro"],
            namespace: "A",
        };
        let issue = |i| {
            site.issue(
                Stage::Syntax,
                Category::Syntax,
                "E_PARSE",
                Span::new(i, i + 1),
                Remedy::Syntax(String::new()),
            )
        };
        let visible = ordered(vec![issue(0), issue(1), issue(2)], |mut i| {
            match i.primary.span.start {
                0 => i.primary = site.location(Span::new(2, 3)),
                1 => {}
                _ => return None,
            }
            Some(i)
        });
        assert_eq!(visible, [issue(1), issue(2)]);
        let mut first = issue(2);
        first.witness = Some(("A".into(), "f".into(), 1));
        let mut second = issue(0);
        second.witness = Some(("B".into(), "f".into(), 0));
        assert!(first.compare(&second).is_lt());
        let mut earlier = issue(0);
        earlier.related.push(site.location(Span::new(0, 0)));
        let mut later = issue(0);
        later.related.push(site.location(Span::new(1, 1)));
        assert!(earlier.compare(&later).is_lt());
    }
}
