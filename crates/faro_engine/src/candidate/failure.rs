//! Diagnostic-only expansion paths. Capture just the two conflicting
//! producers or the failed supply. Parent links share prefixes, and the
//! original sites of a definition and its calls are stored once regardless
//! of how many distinct paths reach them. No model or AST is retained.

use super::{
    binding::SourceGraph,
    dependencies::Written,
    diagnostics::Location,
    graph::Index,
    identity::{DeclId, Mark, SiteId},
    origins::{FrameId, Site},
    parameters::{Argument, Domain, Scalar},
    substitute::Contributions,
};
use faro_syntax::syntax::authored::{Role, Setting};
use std::{collections::BTreeMap, sync::Arc};

/// One declaration, alias or forwarding hop on a failed path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Declaration {
    /// Structural owner, including product roles.
    pub id: DeclId,
    /// Entire chain of declaration and container audiences.
    pub audience: Vec<super::identity::Audience>,
    /// Original declaration or generating invocation, when authored.
    pub mark: Option<Location>,
    /// Imported path or group member, when this is an import.
    pub header: Option<Location>,
}

/// One checked reference in the containing frame's author scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Resolution {
    /// Original path spelling, including any alias.
    pub path: Location,
    /// Intervening aliases and facades in lookup order.
    pub hops: Vec<Arc<Declaration>>,
    /// Final resolved identity.
    pub target: Arc<Declaration>,
}

/// Declaration data for a symbolic slot or applied parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Formal {
    /// Shared name for repair arguments.
    pub name: Arc<str>,
    /// Full signature slot.
    pub mark: Location,
    /// Exact kind and inclusive bounds.
    pub domain: Domain,
    /// Declared default even when overridden or still symbolic.
    pub default: Option<(Location, Scalar)>,
}

/// One structural declaration bracket, definition, concurrency or retry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Scope {
    /// Exact containment and source ordinal.
    pub site: SiteId,
    /// Containing declaration or generated owner.
    pub owner: Arc<Declaration>,
    /// List including its delimiters.
    pub list: Location,
    /// Signature in declaration order.
    pub formals: Vec<Formal>,
}

/// Immediate supply aligned to its callee's formal position. A default is
/// selected only by `Argument::Default`. Forward names the caller's slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Supply {
    /// Literal, selected default, or immediate structural forwarding link.
    pub argument: Argument,
    /// Written ordinal and exact label, absent when defaulted.
    pub label: Option<(usize, Location)>,
    /// Actual operand or selected default literal.
    pub operand: Location,
}

/// One spread in its caller's ordered body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Call {
    /// Body ordinal.
    pub ordinal: usize,
    /// Complete spread including parentheses.
    pub written: Location,
    /// Original path and selected binding.
    pub route: Resolution,
    /// All written and omitted arguments in formal order.
    pub arguments: Vec<Supply>,
}

/// An occurrence on a failed path. The root is the receiving target.
/// A definition at the root binds distinct symbolic slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Frame {
    /// Authored list being traversed.
    pub scope: Arc<Scope>,
    /// Caller and its exact application edge.
    pub parent: Option<(Arc<Self>, Arc<Call>)>,
}

/// Authored producer and its original ordered resource references.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Field {
    /// Body ordinal.
    pub ordinal: usize,
    /// Interned repair key.
    pub name: Arc<str>,
    /// Setting key or flag.
    pub key: Location,
    /// Whole expression or ordered container, absent for flags.
    pub value: Option<Location>,
    /// Ordinary references in operand order.
    pub references: Vec<Resolution>,
}

/// One occurrence of a field in a producer chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Producer {
    /// Instance containing the field.
    pub frame: Arc<Frame>,
    /// Source of this setting.
    pub field: Arc<Field>,
    /// Immediate supplying formal, if this field is substituted.
    pub position: Option<usize>,
}

/// Distinct paths even when both terminal tokens are identical.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Failure {
    Collision { first: Producer, later: Producer },
    Output(Producer),
    Binding { frame: Arc<Frame>, position: usize },
}

impl Producer {
    /// Traverse actual and formal operands up to the outermost spread,
    /// retaining every immediate supplier in a forwarded scalar chain.
    pub fn trace(&self, primary: &mut Mark, chain: &mut Vec<Location>) -> &Frame {
        let mut frame = &self.frame;
        let mut position = self.position;

        while let Some((parent, call)) = &frame.parent {
            if let Some(slot) = position
                && let Some(supply) = call.arguments.get(slot)
            {
                chain.push(supply.operand.clone());
                if let Some(formal) = frame.scope.formals.get(slot) {
                    chain.push(formal.mark.clone());
                }
                position = match &supply.argument {
                    super::parameters::Argument::Forward(i) => parent
                        .scope
                        .formals
                        .iter()
                        .position(|f| f.name.as_ref() == i.name()),
                    _ => None,
                };
            }
            if parent.parent.is_some() {
                chain.push(call.written.clone());
            }
            primary.location = call.written.clone();
            primary.ns.clone_from(&parent.scope.site.owner.namespace);
            frame = parent;
        }
        frame
    }

    /// Report from the first differing spread to the leaf key.
    pub fn path(&self) -> Vec<Location> {
        let mut path = vec![self.field.key.clone()];
        let mut frame = &self.frame;
        while let Some((parent, call)) = &frame.parent {
            path.push(call.written.clone());
            frame = parent;
        }
        path.reverse();
        path
    }
}

/// Temporary interning tables. Only reachable failure records survive.
#[derive(Default)]
pub(super) struct Capture<'a> {
    declarations: BTreeMap<&'a DeclId, Arc<Declaration>>,
    scopes: BTreeMap<Site, Arc<Scope>>,
    frames: BTreeMap<FrameId, Arc<Frame>>,
    fields: BTreeMap<(Site, usize), Arc<Field>>,
    calls: BTreeMap<(Site, usize), Arc<Call>>,
    namespaces: BTreeMap<Arc<str>, Arc<str>>,
}

impl<'a> Capture<'a> {
    /// Intern the namespace used for diagnostic ordering by document.
    pub fn namespace(&mut self, primary: &Location, index: &Index<'_>) -> Option<Arc<str>> {
        if let Some(ns) = self.namespaces.get(&primary.path) {
            return Some(ns.clone());
        }
        for file in index.files {
            self.namespaces
                .insert(file.site.path.into(), file.root.namespace.join("::").into());
        }
        self.namespaces.get(&primary.path).cloned()
    }

    fn declaration(&mut self, source: &'a SourceGraph, id: &'a DeclId) -> Arc<Declaration> {
        self.declarations
            .entry(id)
            .or_insert_with(|| {
                Arc::new(Declaration {
                    id: id.clone(),
                    audience: std::iter::successors(Some(id.clone()), DeclId::parent)
                        .map(|part| {
                            source
                                .table
                                .declarations
                                .get(&part)
                                .map(|d| d.audience.clone())
                        })
                        .collect::<Option<Vec<_>>>()
                        .unwrap_or_default(),
                    mark: source
                        .table
                        .declarations
                        .get(id)
                        .map(|d| d.mark.location.clone()),
                    header: source
                        .table
                        .headers
                        .get(id)
                        .map(|h| h.reference.location.clone()),
                })
            })
            .clone()
    }

    fn scope(
        &mut self,
        source: &'a SourceGraph,
        output: &Contributions,
        site: Site,
    ) -> Option<Arc<Scope>> {
        if let Some(scope) = self.scopes.get(&site) {
            return Some(scope.clone());
        }
        let (id, mark) = source.sites.get_key_value(output.arena.sites.get(site)?)?;
        let mut formals = vec![];
        for p in source.table.signatures.get(&id.owner).into_iter().flatten() {
            formals.push(Formal {
                name: p.name.as_str().into(),
                mark: p.mark.location.clone(),
                domain: p.domain?,
                default: match &p.default {
                    Some((at, value)) => Some((at.location.clone(), (*value)?)),
                    None => None,
                },
            });
        }
        let scope = Arc::new(Scope {
            site: id.clone(),
            owner: self.declaration(source, &id.owner),
            list: mark.location.clone(),
            formals,
        });
        self.scopes.insert(site, scope.clone());
        Some(scope)
    }

    fn resolution(
        &mut self,
        source: &'a SourceGraph,
        id: &super::identity::RefId,
    ) -> Option<Resolution> {
        let reference = source.references.get(id)?;
        let route = reference.lookup.settled()?;
        Some(Resolution {
            path: reference.mark.location.clone(),
            hops: route
                .hops
                .iter()
                .map(|hop| self.declaration(source, hop))
                .collect(),
            target: self.declaration(source, &route.target),
        })
    }

    fn call(
        &mut self,
        source: &'a SourceGraph,
        output: &Contributions,
        site: Site,
        ordinal: usize,
    ) -> Option<Arc<Call>> {
        if let Some(call) = self.calls.get(&(site, ordinal)) {
            return Some(call.clone());
        }
        let owner = output.arena.sites.get(site)?;
        let spread = source.spreads.get(&(owner.clone(), ordinal))?;
        let arguments = spread
            .args
            .iter()
            .map(|arg| Supply {
                argument: arg.value.clone(),
                label: arg
                    .order
                    .zip(arg.label.as_ref().map(|m| m.location.clone())),
                operand: arg.mark.location.clone(),
            })
            .collect();
        let call = Arc::new(Call {
            ordinal,
            written: spread.written.location.clone(),
            route: self.resolution(source, &spread.reference)?,
            arguments,
        });
        self.calls.insert((site, ordinal), call.clone());
        Some(call)
    }

    /// Retain the checked caller chain, bounded by preflight depth.
    pub fn frame(
        &mut self,
        source: &'a SourceGraph,
        output: &Contributions,
        id: FrameId,
    ) -> Option<Arc<Frame>> {
        if let Some(frame) = self.frames.get(&id) {
            return Some(frame.clone());
        }
        let instance = output.arena.frames.get(id)?;
        let scope = self.scope(source, output, instance.site)?;
        let parent = if let Some(edge) = instance.parent {
            let site = output.arena.frames.get(edge.caller)?.site;
            Some((
                self.frame(source, output, edge.caller)?,
                self.call(source, output, site, edge.ordinal)?,
            ))
        } else {
            None
        };
        let frame = Arc::new(Frame { scope, parent });
        self.frames.insert(id, frame.clone());
        Some(frame)
    }

    /// Capture one producer without copying the enclosing bodies.
    pub fn producer(
        &mut self,
        index: &Index<'a>,
        output: &Contributions,
        id: FrameId,
        ordinal: usize,
        position: Option<usize>,
    ) -> Option<Producer> {
        let frame = self.frame(index.source, output, id)?;
        let site = output.arena.frames.get(id)?.site;
        let item = (site, ordinal);
        let field = if let Some(field) = self.fields.get(&item) {
            field.clone()
        } else {
            let (file, items) = index.input(&frame.scope.site)?;
            let (node, name, value) = match items.get(ordinal)? {
                Setting::Named { node, key, .. } => (
                    *node,
                    key,
                    Some(file.node(file.child(*node, Role::Value)).location),
                ),
                Setting::Flag { node, name } => (*node, name, None),
                Setting::Spread { .. } => return None,
            };
            let mut references = vec![];
            for &r in output
                .dependencies
                .operands
                .get(&item)
                .into_iter()
                .flatten()
            {
                let Written::Reference(reference) = output.dependencies.written.get(r)? else {
                    return None;
                };
                references.push(self.resolution(index.source, reference)?);
            }
            let field = Arc::new(Field {
                ordinal,
                name: name.as_str().into(),
                key: file.key(node).location,
                value,
                references,
            });
            self.fields.insert(item, field.clone());
            field
        };
        Some(Producer {
            frame,
            field,
            position,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        candidate::{analyze, diagnostics::Remedy},
        catalog::snapshot::{Snapshot, Source},
    };

    #[test]
    fn large_failed_formal_is_owned_once_across_distinct_paths() {
        let formal = "f".repeat(32_768);
        let calls = "...outer(n: 17),".repeat(512);
        let snapshot = Snapshot::synthetic(&[Source {
            path: "a.faro".into(),
            text: format!(
                "namespace A
attrs inner({formal}: Int(1..9)) = [rank: {formal}]
attrs outer(n: Int) = [...inner({formal}: n)]
attrs bad = [{calls}]"
            ),
        }])
        .unwrap();
        let errors = analyze(snapshot).result.unwrap_err().language();
        assert_eq!(errors.issues.len(), 512);
        let example = &errors.issues[0];
        let Failure::Binding { frame: first, .. } = example.expansion.as_deref().unwrap() else {
            panic!()
        };
        let mut start = 0;
        for error in &errors.issues {
            let Failure::Binding { frame, position } = error.expansion.as_deref().unwrap() else {
                panic!()
            };
            assert_eq!(error.code, "E_ARGUMENT_RANGE");
            assert_eq!(*position, 0);
            let Remedy::Expansion { key, number } = &error.remedy else {
                panic!()
            };
            assert_eq!(*number, Some(17));
            assert_eq!(key.len(), formal.len());
            assert!(Arc::ptr_eq(key, &first.scope.formals[0].name));
            assert!(Arc::ptr_eq(&example.namespace, &error.namespace));
            assert!(Arc::ptr_eq(&example.primary.path, &error.primary.path));
            assert!(Arc::ptr_eq(&first.scope, &frame.scope));
            let (caller, call) = frame.parent.as_ref().unwrap();
            assert!(Arc::ptr_eq(&first.parent.as_ref().unwrap().1, call));
            let at = caller.parent.as_ref().unwrap().1.written.span.start;
            assert!(at > start);
            start = at;
        }
    }
}
