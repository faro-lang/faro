//! Intersect granted rights before reading a name or exposing an occurrence.
use super::{
    BTreeSet, CheckedModel, DeclId, INVALID, Identity, Member, Probe, RequestError, Scope,
    Selection, Site, UNRESOLVED,
};
use crate::{
    candidate::{
        diagnostics::Location,
        headers::Table,
        identity::{Audience, Kind, Origin},
    },
    query::scoped::candidate_visible,
};

/// Effective authority for one traversal. Never retain it across calls.
pub(in crate::candidate) struct Access<'a> {
    viewer: &'a Scope,
    ceiling: &'a Scope,
    pub(super) selection: &'a Selection,
    pub(super) focus: Option<BTreeSet<DeclId>>,
}
fn entitled(authority: &Scope, binding: &str) -> bool {
    match authority {
        Scope::Full => true,
        Scope::Local(ns) => ns == binding,
        Scope::Public => false,
    }
}
impl<'a> Access<'a> {
    /// Combine the host viewer, original ceiling and requested selection.
    pub(in crate::candidate) const fn new(
        viewer: &'a Scope,
        ceiling: &'a Scope,
        selection: &'a Selection,
    ) -> Self {
        Self {
            viewer,
            ceiling,
            selection,
            focus: None,
        }
    }

    /// Check the entire binding request before any lookup.
    ///
    /// # Errors
    /// Rejects any overprivileged namespace uniformly.
    pub(super) fn authorize(&self, probes: &[Probe]) -> Result<(), RequestError> {
        if probes.iter().any(|probe| {
            !entitled(self.viewer, &probe.binding) || !entitled(self.ceiling, &probe.binding)
        }) {
            return Err(UNRESOLVED);
        }
        if [self.viewer, self.ceiling]
            .iter()
            .any(|s| matches!(s,Scope::Local(ns) if ns.is_empty()))
        {
            return Err(INVALID);
        }
        Ok(())
    }
    /// Bind already authorized probes without changing authored bindings.
    ///
    /// # Errors
    /// Hidden or unavailable targets always produce the same error.
    pub(super) fn resolve(
        &self,
        input: &CheckedModel,
        probes: &[Probe],
    ) -> Result<BTreeSet<DeclId>, RequestError> {
        let table = &input.graph.source.table;
        probes
            .iter()
            .map(|p| {
                let binding = segments(&p.binding);
                let route = table.probe(&binding, &p.spelling).ok_or(UNRESOLVED)?;
                if !route
                    .hops
                    .iter()
                    .chain([&route.target])
                    .all(|id| self.visible(table, id))
                {
                    return Err(UNRESOLVED);
                }
                Ok(route.target)
            })
            .collect()
    }
    /// Unrestricted catalog traversal, including files and whole-model totals.
    pub(in crate::candidate) const fn full(&self) -> bool {
        matches!(
            (self.viewer, self.ceiling, self.selection),
            (
                Scope::Full,
                Scope::Full,
                Selection::All | Selection::Changes
            )
        )
    }
    /// Exact file rights are independent of declaration visibility.
    pub(in crate::candidate) fn files(&self, ns: &[String]) -> bool {
        (self.full() || !ns.is_empty())
            && !matches!(self.selection,Selection::WithBoundary(boundary) if ns.join("::")==*boundary)
            && !matches!(self.selection, Selection::Boundary(_))
            && [self.viewer, self.ceiling]
                .iter()
                .all(|scope| entitled(scope, &ns.join("::")))
    }
    /// Check every active viewer against one audience.
    pub(in crate::candidate) fn admits(&self, ns: &[String], rule: &Audience) -> bool {
        if matches!(self.selection, Selection::Boundary(_))
            || matches!(self.selection,Selection::WithBoundary(boundary) if ns.join("::")==*boundary)
        {
            return candidate_visible(rule, None);
        }
        [self.viewer, self.ceiling].iter().all(|scope| match scope {
            Scope::Full => true,
            Scope::Public => candidate_visible(rule, None),
            Scope::Local(ns) => candidate_visible(rule, Some(&segments(ns))),
        })
    }
    /// Require visibility of the declaration and every enclosing owner.
    pub(in crate::candidate) fn visible(&self, table: &Table, id: &DeclId) -> bool {
        if matches!(id.kind(), Kind::Library(_)) {
            return true;
        }
        std::iter::successors(Some(id.clone()), DeclId::parent).all(|part| {
            table
                .declarations
                .get(&part)
                .is_some_and(|d| self.admits(&part.namespace, &d.audience))
        })
    }
    /// Test the presentation scope independently of access.
    pub(in crate::candidate) fn selected(&self, id: &DeclId) -> bool {
        match self.selection {
            Selection::All | Selection::Changes | Selection::WithBoundary(_) => true,
            Selection::Boundary(ns) => id.namespace.join("::") == *ns,
            Selection::Targets(_) => self.focus.as_ref().is_some_and(|targets| {
                targets.iter().any(|target| {
                    id.namespace == target.namespace && id.owners.starts_with(&target.owners)
                })
            }),
        }
    }
    /// Detach only the coordinates of an authorized occurrence.
    pub(super) fn site(&self, location: &Location, ns: &[String]) -> Option<Site> {
        self.files(ns).then(|| Site {
            path: location.path.to_string(),
            start: location.span.start,
            end: location.span.end,
            utf16: location.utf16,
        })
    }
    /// Read the exact token from the same authorized revision.
    pub(super) fn spelling(&self, location: &Location, ns: &[String]) -> Option<String> {
        if !self.files(ns) {
            return None;
        }
        location
            .revision
            .files
            .get(location.path.as_ref())?
            .text
            .get(location.span.start..location.span.end)
            .map(str::to_owned)
    }
}
/// Split the caller namespace without folding case.
pub(super) fn segments(ns: &str) -> Vec<String> {
    ns.split("::").map(str::to_owned).collect()
}

impl From<&DeclId> for Identity {
    fn from(id: &DeclId) -> Self {
        Self {
            namespace: id.namespace.join("::"),
            path: id
                .owners
                .iter()
                .map(|o| Member {
                    kind: format!("{:?}", o.kind),
                    name: o.name.clone(),
                    generated: match o.origin {
                        Origin::Product {
                            rule,
                            version,
                            role,
                        } => Some((rule, version, role)),
                        _ => None,
                    },
                })
                .collect(),
        }
    }
}
