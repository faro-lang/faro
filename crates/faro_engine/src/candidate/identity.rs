//! Source identity is independent of route spelling and traversal order.
//! Parser handles are local to the document retained with this graph.

use super::diagnostics::{Category, Issue, Location, Site};
use crate::{catalog::versions::VersionedCatalog, expand::Hook};
use faro_syntax::{
    diag::Span,
    syntax::{
        authored::{Document, NodeId, Role, SiteRole},
        token::Token,
    },
};
use std::collections::BTreeMap;

pub(super) use crate::check::e0_resolve::{SymbolKind as Top, visibility_helpers::Audience};

/// Declaration categories within the source graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    Namespace,
    Top(Top),
    Set,
    Use,
    Facade,
    Generator,
    Schema,
    Column,
    /// Structural owner of a list element or a map key/value type. It has
    /// no source-level member binding on the collection itself.
    CollectionSlot,
    Port,
    Counter,
    Field,
    Parameter,
    Transition,
    Step,
    Formal,
    Library(Hook),
}

/// Origin of a structural owner, including the immutable rule for a product.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Origin {
    Authored,
    /// Retain the site-local scope of a duplicate only while diagnosing it.
    Conflict(usize),
    Instance,
    Product {
        rule: &'static str,
        version: &'static str,
        role: &'static str,
    },
}

/// One step inside a namespace, distinct from a namespace segment.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Owner {
    /// Category of this owner.
    pub kind: Kind,
    /// Case-sensitive local spelling.
    pub name: String,
    /// Authored site or exact generator role.
    pub origin: Origin,
}

/// Exact namespace and outermost-to-innermost declaration chain.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DeclId {
    /// Case-sensitive namespace segments.
    pub namespace: Vec<String>,
    /// Outer to inner declaration chain, empty for namespaces.
    pub(super) owners: Vec<Owner>,
}

impl DeclId {
    /// Start a structural identity at an exact catalog namespace.
    pub fn file(ns: &[String]) -> Self {
        Self {
            namespace: ns.to_vec(),
            owners: Vec::new(),
        }
    }
    /// Append a declaration or product without changing the namespace boundary.
    pub(super) fn child(&self, kind: Kind, name: &str, origin: Origin) -> Self {
        let mut id = self.clone();
        id.owners.push(Owner {
            kind,
            name: name.to_owned(),
            origin,
        });
        id
    }
    /// Return the innermost category, or namespace for a file root.
    pub(super) fn kind(&self) -> Kind {
        self.owners.last().map_or(Kind::Namespace, |o| o.kind)
    }
    /// Return the final local spelling, excluding all qualification.
    pub fn name(&self) -> &str {
        self.owners.last().map_or_else(
            || self.namespace.last().map_or("", String::as_str),
            |o| o.name.as_str(),
        )
    }
    /// Find the enclosing declaration or file, stopping at the namespace.
    pub fn parent(&self) -> Option<Self> {
        let mut id = self.clone();
        id.owners.pop()?;
        Some(id)
    }
}

/// One settings list in its source declaration and document.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct SiteId {
    /// Declaration that owns the list.
    pub owner: DeclId,
    /// Syntactic kind of the settings list.
    pub role: SiteRole,
    /// Original enclosing source nodes in document order.
    pub containment: Vec<NodeId>,
    /// Index within the top-level declaration.
    pub ordinal: usize,
}

/// Authored spelling, including the boundary between names and fields.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct RefId {
    /// Declaration containing the written reference.
    pub author: DeclId,
    /// Start byte in the author’s document.
    pub offset: usize,
    /// Names separated by double colons.
    pub path: Vec<String>,
    /// Dotted member names following the path.
    pub fields: Vec<String>,
}

/// Original location plus its enclosing namespace for diagnostic ordering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Mark {
    /// Namespace of the source file.
    pub ns: Vec<String>,
    /// Source position and original revision.
    pub location: Location,
}

impl Mark {
    /// Build a binding diagnostic with related sites in semantic order.
    pub fn error(
        &self,
        code: &'static str,
        expected: &'static str,
        related: impl IntoIterator<Item = Self>,
    ) -> Issue {
        let category = match code {
            "E_PRIVATE_IN_PUBLIC_SIGNATURE" | "E_VISIBILITY_VIOLATION" => Category::Visibility,
            "E_LIBRARY_SIGNATURE" | "E_UNKNOWN_MACRO" | "E_UNKNOWN_PATTERN" => Category::Library,
            "E_INTEGER_OVERFLOW" => Category::Numeric,
            "E_FACADE_CYCLE" => Category::Graph,
            "E_GATE_INVALID"
            | "E_CONSENT_MISMATCH"
            | "E_EXTERNAL_WITHOUT_ENV"
            | "E_LIB_HIDDEN_ASSUMPTION"
            | "E_HIDDEN_CONSENT"
            | "E_GATE_REQUIRED" => Category::Ownership,
            "E_UNKNOWN_ATTR" | "E_ATTR_TYPE" | "E_ATTR_RANGE" | "E_RETIRED_FIELD"
            | "E_ATTR_CONFLICT" | "E_ATTR_TARGET" | "E_ATTR_REQUIRED" => Category::Signature,
            "E_DUPLICATE_ATTR" => Category::Composition,
            "E_POLICY_CYCLE"
            | "E_SHAPE_CYCLE"
            | "E_POLICY_DEPTH"
            | "E_POLICY_ROOT_WORK"
            | "E_POLICY_CATALOG_WORK" => Category::Expansion,
            s if s.starts_with("E_POLICY_") || s.starts_with("E_ARGUMENT_") => Category::Parameter,
            "E_ENV_GUARD"
            | "E_UNMAPPED_INPUT"
            | "E_TYPE_MISMATCH"
            | "E_SCHEMA_WRITE_DENIED"
            | "E_EFFECT_CONFLICT"
            | "E_DUPLICATE_OUTCOME_TAG"
            | "E_NULLABILITY_LEAK"
            | "E_UNKNOWN_OUTCOME_TAG" => Category::Static,
            _ => Category::Binding,
        };
        let mut issue = Issue::binding(
            category,
            code,
            self.location.clone(),
            self.ns.join("::"),
            expected,
        );
        issue.related = related.into_iter().map(|m| m.location).collect();
        issue
    }
}

/// Index the authored tape once. Child lookups and token extents never
/// search another declaration or match spelling in a string or comment.
pub(super) struct File<'a> {
    /// Original authored document.
    pub doc: &'a Document,
    /// Namespace identity for all file bindings.
    pub root: DeclId,
    /// Diagnostics context for this source.
    pub site: Site<'a>,
    children: BTreeMap<(NodeId, Role), Vec<NodeId>>,
}

impl<'a> File<'a> {
    /// Index each validated document in the revision, preserving source order.
    pub fn all(catalog: &'a VersionedCatalog) -> Vec<Self> {
        let (revision, docs) = catalog;
        docs.iter()
            .filter_map(|(path, doc)| {
                let mut children = BTreeMap::<_, Vec<_>>::new();
                for (i, node) in doc.source.nodes.iter().enumerate() {
                    if let Some(parent) = node.parent {
                        children
                            .entry((parent, node.role))
                            .or_default()
                            .push(NodeId(i));
                    }
                }
                Some(Self {
                    doc,
                    root: DeclId::file(&doc.namespace.segments),
                    site: Site {
                        revision,
                        path,
                        namespace: "",
                        input: revision.files.get(path)?,
                    },
                    children,
                })
            })
            .collect()
    }
    /// Return the syntax tokens of this production after leading documentation.
    pub fn tokens(&self, node: NodeId) -> &'a [Token] {
        let mut tokens = self
            .doc
            .source
            .nodes
            .get(node.0)
            .and_then(|n| self.doc.source.tokens.get(n.tokens.clone()))
            .unwrap_or_default();
        while let [first, rest @ ..] = tokens {
            if first.kind != faro_syntax::syntax::token::TokenKind::DocComment {
                break;
            }
            tokens = rest;
        }
        tokens
    }
    /// Return the generic constructor only for the parser's angle-bracket form.
    pub fn generic(&self, ty: NodeId) -> Option<&str> {
        match self.tokens(ty) {
            [name, lt, ..] if lt.kind == faro_syntax::syntax::token::TokenKind::Lt => {
                Some(&name.text)
            }
            _ => None,
        }
    }

    /// Retrieve the parser role of a source node.
    pub fn role(&self, node: NodeId) -> Option<Role> {
        self.doc.source.nodes.get(node.0).map(|n| n.role)
    }

    /// Iterate direct children with the requested parser role.
    pub fn children(&self, node: NodeId, role: Role) -> impl Iterator<Item = NodeId> + '_ {
        self.children
            .get(&(node, role))
            .into_iter()
            .flatten()
            .copied()
    }
    /// Choose the first matching child, using the enclosing node when absent.
    pub fn child(&self, node: NodeId, role: Role) -> NodeId {
        self.children(node, role).next().unwrap_or(node)
    }
    /// Look up the original half-open byte extent in this document.
    pub fn span(&self, id: NodeId) -> Span {
        self.doc
            .source
            .nodes
            .get(id.0)
            .map(|n| n.span)
            .unwrap_or_default()
    }
    /// Attach the file and immutable revision to a source extent.
    pub fn mark(&self, span: Span) -> Mark {
        Mark {
            ns: self.root.namespace.clone(),
            location: self.site.location(span),
        }
    }
    /// Locate an entire authored production.
    pub fn node(&self, id: NodeId) -> Mark {
        self.mark(self.span(id))
    }
    /// Locate the first non-documentation token of an authored production.
    pub fn key(&self, id: NodeId) -> Mark {
        self.mark(
            self.tokens(id)
                .first()
                .map_or_else(|| self.span(id), |t| t.span),
        )
    }
    /// Walk outwards from this node through its enclosing productions.
    pub fn parents(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(Some(id), |i| self.doc.source.nodes.get(i.0)?.parent)
    }
}
