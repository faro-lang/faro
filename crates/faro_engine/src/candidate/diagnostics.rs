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
    pub path: Arc<str>,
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
    /// Name collection and lookup.
    Binding,
    /// Author access or an export audience.
    Visibility,
    /// Standard hook resolution.
    Library,
    /// Field shape, shareability and domain.
    Signature,
    /// Signed literal overflow.
    Numeric,
    /// Nonterminating forwarding.
    Graph,
    /// Multiple producers for the same setting.
    Composition,
    /// Canonical graph witnesses and logical limit crossings.
    Expansion,
    /// Static channel, argument and ownership checks.
    Static,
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
    /// A duplicate field, or an out-of-range parameter or setting.
    Expansion {
        /// Field key or receiving parameter.
        key: Arc<str>,
        /// Offending integer, absent for duplicates.
        number: Option<i128>,
    },
    /// Field or argument rejected at a particular structural destination.
    Destination(Box<Destination>),
    /// The decision ordinal identifies the unmet premises, vetoes and actual fallback.
    Inactive(Box<Inactive>),
    /// Authored bytes are the revision slice at Issue.primary.
    Binding {
        /// Contract violated at this site.
        expected: &'static str,
    },
}

/// Operation-specific warning with the actual behavior selected.
#[derive(Debug, PartialEq, Eq)]
pub struct Inactive {
    pub(super) flow: super::identity::DeclId,
    pub(super) decision: usize,
    pub(super) fallback: &'static str,
}

/// Repair facts identify a particular member even for products sharing a site.
#[derive(Debug, PartialEq, Eq)]
pub struct Destination {
    pub(super) owner: super::identity::DeclId,
    pub(super) field: Arc<str>,
    pub(super) domain: Option<super::signatures::Shape>,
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

/// One predecessor per discovered helper and per leaking edge. The first
/// entry represents the exposing declaration itself and has no predecessor.
pub(super) type Predecessors = Arc<[(Option<usize>, Location)]>;

/// One failure's ordered path through the shared predecessor tree.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ExportTrail {
    /// Index of the resource reference ending this path.
    pub leaf: usize,
    /// Depth-first position in the ordered tree, avoiding repeated comparisons of common prefixes.
    pub order: usize,
    /// Source locations and parent indices for this export.
    pub steps: Predecessors,
}

/// Each row records the spreads of one failed definition and a link to
/// their enclosing definition when it too has callers.
pub(super) type UseSites = Arc<[Vec<(Option<usize>, Location)>]>;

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
    /// Immediate related locations between the export path and affected uses.
    pub related: Vec<Location>,
    /// Predecessor chain for a resource leaked through a public definition.
    pub(super) export: Option<ExportTrail>,
    /// Starting row and shared reverse occurrence index, containing only diagnostic sites.
    pub(super) uses: Option<(usize, UseSites)>,
    /// Authored occurrence including every enclosing site.
    pub occurrence: Option<Occurrence>,
    /// Competing or wrong-kind routes, preserving owner boundaries even
    /// when the paths share a display spelling or a library has no span.
    pub(super) routes: Vec<super::routes::Route>,
    /// Typed information for a repair.
    pub remedy: Remedy,
    /// Only the paths involved in an expansion failure.
    pub(super) expansion: Option<Box<super::failure::Failure>>,
    /// Additional written suppliers to a cross-field check in signature order.
    pub(super) suppliers: Vec<super::failure::Producer>,
    /// Earlier hook in a collision between two generated fields.
    pub(super) first_generated: Option<Box<super::library::Origin>>,
    /// Hook origin in a generated producer collision.
    pub(super) generated: Option<Box<super::library::Origin>>,
    pub(super) namespace: Arc<str>,
    /// Canonical start name or ordered budget root.
    pub(super) witness: Option<(String, String, usize)>,
}

#[cfg(test)]
thread_local! {
    static REVERSE_READS:std::cell::Cell<usize>=const {std::cell::Cell::new(0)};
}

#[cfg(test)]
/// Consume the actual number of reverse edges read on this test thread.
pub(super) fn take_reverse_reads() -> usize {
    REVERSE_READS.with(|count| count.replace(0))
}

impl Issue {
    /// Reconstruct one requested diagnostic, without copying prefixes during
    /// collection or recursively traversing a potentially cyclic use graph.
    pub(super) fn related_sites(&self) -> impl Iterator<Item = &Location> {
        use std::collections::{BTreeSet, VecDeque};
        let mut path = vec![];
        if let Some(trail) = &self.export {
            let mut cursor = trail.leaf;
            while let Some((Some(parent), location)) = trail.steps.get(cursor) {
                path.push(location);
                cursor = *parent;
            }
        }
        // A tie on the primary site usually breaks on the first direct
        // location. Do not visit callers until the iterator reaches them.
        let affected = self.uses.iter().flat_map(|(root, rows)| {
            let mut queue = VecDeque::from([*root]);
            let mut seen = BTreeSet::from([*root]);
            let mut cursor = 0;
            std::iter::from_fn(move || {
                loop {
                    let row = rows.get(*queue.front()?)?;
                    if let Some((parent, site)) = row.get(cursor) {
                        #[cfg(test)]
                        REVERSE_READS.with(|count| count.set(count.get() + 1));
                        cursor += 1;
                        if let Some(index) = parent
                            && seen.insert(*index)
                        {
                            queue.push_back(*index);
                        }
                        return Some(site);
                    }
                    queue.pop_front();
                    cursor = 0;
                }
            })
        });
        path.into_iter().rev().chain(&self.related).chain(affected)
    }

    fn compare(&self, other: &Self) -> Ordering {
        self.witness
            .cmp(&other.witness)
            .then_with(|| self.namespace.cmp(&other.namespace))
            .then_with(|| self.primary.key().cmp(&other.primary.key()))
            .then_with(|| self.code.cmp(other.code))
            .then_with(|| {
                if let (Some(a), Some(b)) = (&self.export, &other.export)
                    && Arc::ptr_eq(&a.steps, &b.steps)
                {
                    return a.order.cmp(&b.order);
                }
                if self.export.is_none()
                    && other.export.is_none()
                    && self.related.len() == other.related.len()
                    && let (Some((a, rows)), Some((b, other_rows))) = (&self.uses, &other.uses)
                    && a == b
                    && Arc::ptr_eq(rows, other_rows)
                {
                    return self
                        .related
                        .iter()
                        .map(Location::key)
                        .cmp(other.related.iter().map(Location::key));
                }
                self.related_sites()
                    .map(Location::key)
                    .cmp(other.related_sites().map(Location::key))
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
    /// Audience constraints for these diagnostic sites only.
    pub(super) access: super::inspection::diagnostics::Permissions,
    /// Failing stage.
    pub stage: Stage,
    /// Ordered issues in that stage only.
    pub issues: Vec<Issue>,
    /// Unpublished lexical and recovery facts after a failed header.
    pub retained: Vec<Issue>,
}

impl Diagnostics {
    /// Capture only the authority needed to project the surviving diagnostics.
    pub(super) fn with_access(mut self, table: &super::headers::Table) -> Self {
        self.access = super::inspection::diagnostics::Permissions::capture(table, &self.issues);
        self
    }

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
            access: super::inspection::diagnostics::Permissions::default(),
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
            path: self.path.into(),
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
            namespace: self.namespace.into(),
            expansion: None,
            generated: None,
            first_generated: None,
            suppliers: vec![],
            routes: vec![],
            export: None,
            uses: None,
            witness: None,
        }
    }
}

fn ordered(all: Vec<Issue>, project: impl FnMut(Issue) -> Option<Issue>) -> Vec<Issue> {
    let mut visible: Vec<_> = all.into_iter().filter_map(project).collect();
    visible.sort_by(Issue::compare);
    visible
}

impl Issue {
    /// Build a first-stage source graph diagnostic without publishing a graph.
    pub(super) fn binding(
        category: Category,
        code: &'static str,
        primary: Location,
        namespace: String,
        expected: &'static str,
    ) -> Self {
        Self::authored(
            category,
            code,
            Stage::Binding,
            primary,
            namespace.into(),
            Remedy::Binding { expected },
        )
    }

    /// Build a diagnostic from a checked source occurrence.
    pub(super) const fn authored(
        category: Category,
        code: &'static str,
        stage: Stage,
        primary: Location,
        namespace: Arc<str>,
        remedy: Remedy,
    ) -> Self {
        Self {
            category,
            code,
            stage,
            primary,
            related: vec![],
            occurrence: None,
            remedy,
            namespace,
            expansion: None,
            generated: None,
            first_generated: None,
            suppliers: vec![],
            routes: vec![],
            export: None,
            uses: None,
            witness: None,
        }
    }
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
