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

/// Independent exact-path permissions, relative to a managed revision.
#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) enum FileRights {
    All,
    Only(BTreeSet<String>),
}

/// Private host authority, never obtained from a request or a projected view.
#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Grants {
    pub ceiling: Scope,
    pub before: Scope,
    pub after: Scope,
    pub current: Scope,
    pub files: (FileRights, FileRights, FileRights, FileRights),
}
#[cfg(test)]
impl Grants {
    /// Repeat one trusted viewer for an unpaired request.
    pub(in crate::candidate) fn uniform(scope: Scope) -> Self {
        Self {
            ceiling: scope.clone(),
            before: scope.clone(),
            after: scope.clone(),
            current: scope,
            files: (
                FileRights::All,
                FileRights::All,
                FileRights::All,
                FileRights::All,
            ),
        }
    }

    fn paths(&self) -> [&FileRights; 4] {
        let (ceiling, before, after, current) = &self.files;
        [ceiling, before, after, current]
    }
}

/// Effective authority for one traversal. Never retain it across calls.
pub(in crate::candidate) struct Access<'a> {
    #[cfg(test)]
    grants: Option<&'a Grants>,
    #[cfg(test)]
    retained: Option<&'a Grants>,
    #[cfg(test)]
    denied_steps: BTreeSet<DeclId>,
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
            #[cfg(test)]
            grants: None,
            #[cfg(test)]
            retained: None,
            #[cfg(test)]
            denied_steps: BTreeSet::new(),
            viewer,
            ceiling,
            selection,
            focus: None,
        }
    }

    /// Keep each independent grant, even when the locals differ.
    #[cfg(test)]
    pub(in crate::candidate) fn intersect(grants: &'a Grants, selection: &'a Selection) -> Self {
        Self {
            grants: Some(grants),
            ..Self::new(&grants.current, &grants.ceiling, selection)
        }
    }

    /// A later viewer can only narrow the original intersection.
    #[cfg(test)]
    pub(super) const fn viewing(mut self, viewer: &'a Scope) -> Self {
        self.viewer = viewer;
        self
    }

    /// Conjoin later host checks with the original assessment's authority.
    #[cfg(test)]
    pub(super) const fn retaining(mut self, earlier: &'a Grants) -> Self {
        self.retained = Some(earlier);
        self
    }

    #[cfg(test)]
    pub(super) const fn operational(&self) -> bool {
        self.grants.is_some()
    }

    /// Check the authored owner separately from file authorization. A
    /// selected flow, for example, does not select a sibling's counter.
    #[cfg(test)]
    pub(super) fn evidence_site(
        &self,
        input: &CheckedModel,
        path: &str,
        start: usize,
        end: usize,
    ) -> bool {
        if !self.operational() || self.full() {
            return true;
        }
        let Some(doc) = input.graph.catalog.1.get(path) else {
            return false;
        };
        let ns = &doc.namespace.segments;
        if !self.file(ns, path) {
            return false;
        }
        let table = &input.graph.source.table;
        let permits = |id: &DeclId| self.selected(id) && self.visible(table, id);
        // Generated members can share an authored declaration token.
        // Treat ambiguous access to a shared token conservatively.
        let mut exact = false;
        for (id, d) in &table.declarations {
            let at = &d.mark.location;
            if at.path.as_ref() == path && (at.span.start, at.span.end) == (start, end) {
                if !permits(id) {
                    return false;
                }
                exact = true;
            }
        }
        if exact {
            return true;
        }
        // Expressions and operation sites belong to the innermost known
        // owner on the original parser tape, never a spelling match.
        let mut nearest = usize::MAX;
        let mut allowed = false;
        for ((namespace, node), id) in &table.owners {
            if namespace != ns {
                continue;
            }
            let Some(n) = doc.source.nodes.get(node.0) else {
                return false;
            };
            if n.span.start <= start && n.span.end >= end {
                let width = n.span.end - n.span.start;
                if width < nearest {
                    nearest = width;
                    allowed = permits(id);
                } else if width == nearest {
                    allowed &= permits(id);
                }
            }
        }
        allowed
    }

    // A step inherits its flow's visibility. Its implementation can still
    // name a private port, or depend on a private route to a public port.
    #[cfg(test)]
    pub(super) fn protect(&mut self, input: &CheckedModel) {
        if !self.operational() || self.full() {
            return;
        }
        let source = &input.graph.source;
        let mut denied = BTreeSet::new();
        for (step, callee) in &input.facts.callees {
            if !self.visible(&source.table, callee) {
                denied.insert(step.clone());
            }
        }
        for (id, r) in &source.references {
            if id.author.kind() == Kind::Step
                && r.lookup.settled().is_none_or(|route| {
                    route
                        .hops
                        .iter()
                        .chain([&route.target])
                        .any(|part| !self.visible(&source.table, part))
                })
            {
                denied.insert(id.author.clone());
            }
        }
        self.denied_steps = denied;
    }

    /// An operational view discloses when authority limits whole-model evidence.
    #[cfg(test)]
    pub(super) fn limited(&self) -> bool {
        self.grants.is_some()
            && (!self.authorities().all(|scope| matches!(scope, Scope::Full))
                || !self.permitted_path(None))
    }

    fn authorities(&self) -> impl Iterator<Item = &Scope> {
        let scopes = [self.viewer, self.ceiling].into_iter();
        #[cfg(test)]
        let scopes = scopes.chain(
            self.grants
                .into_iter()
                .chain(self.retained)
                .flat_map(|g| [&g.ceiling, &g.before, &g.after, &g.current]),
        );
        scopes
    }

    /// Check the entire binding request before any lookup.
    ///
    /// # Errors
    /// Rejects any overprivileged namespace uniformly.
    pub(in crate::candidate) fn authorize(&self, probes: &[Probe]) -> Result<(), RequestError> {
        if probes
            .iter()
            .any(|probe| self.authorities().any(|s| !entitled(s, &probe.binding)))
        {
            return Err(UNRESOLVED);
        }
        if self
            .authorities()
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
    pub(in crate::candidate) fn resolve(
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
    pub(in crate::candidate) fn full(&self) -> bool {
        #[cfg(test)]
        if !self.permitted_path(None) {
            return false;
        }
        matches!(self.selection, Selection::All | Selection::Changes)
            && self.authorities().all(|scope| matches!(scope, Scope::Full))
    }
    #[cfg(test)]
    fn permitted_path(&self, path: Option<&str>) -> bool {
        let Some(grants) = self.grants else {
            return true;
        };
        std::iter::once(grants)
            .chain(self.retained)
            .flat_map(Grants::paths)
            .all(|right| match right {
                FileRights::All => true,
                FileRights::Only(paths) => path.is_some_and(|p| paths.contains(p)),
            })
    }
    /// With no paired path evidence, require unrestricted file rights.
    pub(in crate::candidate) fn files(&self, ns: &[String]) -> bool {
        #[cfg(test)]
        if !self.permitted_path(None) {
            return false;
        }
        self.owns(ns)
    }
    /// Require exact path permission independently of declaration visibility.
    pub(super) fn file(&self, ns: &[String], path: &str) -> bool {
        #[cfg(test)]
        if !self.permitted_path(Some(path)) {
            return false;
        }
        #[cfg(not(test))]
        let _ = path;
        self.owns(ns)
    }
    fn owns(&self, ns: &[String]) -> bool {
        (self.full() || !ns.is_empty())
            && !matches!(self.selection,Selection::WithBoundary(boundary) if ns.join("::")==*boundary)
            && !matches!(self.selection, Selection::Boundary(_))
            && self
                .authorities()
                .all(|scope| entitled(scope, &ns.join("::")))
    }
    /// Check every active viewer against one audience.
    pub(in crate::candidate) fn admits(&self, ns: &[String], rule: &Audience) -> bool {
        if matches!(self.selection, Selection::Boundary(_))
            || matches!(self.selection,Selection::WithBoundary(boundary) if ns.join("::")==*boundary)
        {
            return candidate_visible(rule, None);
        }
        self.authorities().all(|scope| match scope {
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
            #[cfg(test)]
            if self.denied_steps.contains(&part) {
                return false;
            }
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
        self.file(ns, &location.path).then(|| Site {
            path: location.path.to_string(),
            start: location.span.start,
            end: location.span.end,
            utf16: location.utf16,
        })
    }
    /// Read the exact token from the same authorized revision.
    pub(super) fn spelling(&self, location: &Location, ns: &[String]) -> Option<String> {
        if !self.file(ns, &location.path) {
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
