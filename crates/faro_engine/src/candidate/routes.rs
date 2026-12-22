//! Enumerate complete routes before checking kind. Forwarding consumes
//! bindings in the exact imported file, never a new namespace prefix.
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::{
    diagnostics::Issue,
    headers::Table,
    identity::{DeclId, Kind, Mark, Origin, RefId, Top},
};
use crate::expand::{Hook, registered_hook};

/// An accessible path through file bindings and members to one identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Route {
    /// Ordered bindings and containers visited before the target.
    pub hops: Vec<DeclId>,
    /// Final structural identity.
    pub target: DeclId,
    /// Accessible competing products excluded by their settled selectors.
    pub absent: Vec<DeclId>,
    /// Whether membership depends on a later shape decision.
    pub conditional: bool,
}

/// A signature requirement applied after counting accessible routes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Expected {
    Item(Kind),
    Use,
    Type,
    Component,
    Message,
    PortOrFlow,
    Key,
    Property,
    Generator,
    Decorator,
    Machine,
    Compensation,
    Callable,
    Value,
    MachineState,
}

impl Expected {
    /// Test the kind of one accessible, unambiguous declaration.
    pub fn matches(self, target: &DeclId, table: &Table) -> bool {
        let kind = target.kind();
        match self {
            Self::Item(k) => kind == k,
            Self::Use => matches!(kind, Kind::Set | Kind::Library(_)),
            Self::Type => matches!(kind, Kind::Top(Top::Type | Top::Struct) | Kind::Column),
            Self::Component => matches!(kind, Kind::Generator | Kind::Top(Top::Component)),
            Self::Message => {
                table.generators.get(target) == Some(&Hook::Generator("std::bus::message"))
            }
            Self::PortOrFlow => matches!(kind, Kind::Port | Kind::Top(Top::Flow)),
            Self::Key => matches!(kind, Kind::Column | Kind::Field),
            Self::Property => matches!(kind, Kind::Library(Hook::Property(_))),
            Self::Generator => matches!(kind, Kind::Library(Hook::Generator(_))),
            Self::Decorator => matches!(kind, Kind::Library(Hook::Decorator(_))),
            Self::Machine => matches!(kind, Kind::Library(Hook::Machine(_))),
            Self::Compensation => false,
            Self::MachineState => kind == Kind::Top(Top::Machine),
            Self::Value => matches!(
                kind,
                Kind::Counter | Kind::Column | Kind::Field | Kind::Top(Top::Machine)
            ),
            Self::Callable => matches!(
                kind,
                Kind::Top(Top::ExternFn) | Kind::Library(Hook::Property("require_states"))
            ),
        }
    }
    const fn missing(self) -> &'static str {
        match self {
            Self::Generator | Self::Decorator => "E_UNKNOWN_MACRO",
            Self::Property | Self::Machine | Self::Compensation | Self::Callable => {
                "E_UNKNOWN_PATTERN"
            }
            _ => "E_UNRESOLVED_SYMBOL",
        }
    }
}

/// A settled binding or potential routes still requiring member selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Lookup {
    Settled(Route),
    Deferred(Vec<Route>),
}

impl Lookup {
    /// Return a usable route only if its identity is unconditional.
    pub const fn settled(&self) -> Option<&Route> {
        match self {
            Self::Settled(route) => Some(route),
            Self::Deferred(_) => None,
        }
    }
    /// Retain a possible dependency without authorizing the call.
    pub fn provisional_set(&self) -> Option<&DeclId> {
        match self {
            Self::Settled(route) => (route.target.kind() == Kind::Set).then_some(&route.target),
            Self::Deferred(routes) => routes
                .iter()
                .find(|r| !r.conditional && r.target.kind() == Kind::Set)
                .map(|r| &r.target),
        }
    }
}

#[derive(Default)]
struct Candidates {
    state_projection: bool,
    complete: Vec<Route>,
    hidden: Vec<Mark>,
    blocked: bool,
    pending: bool,
    absent: Vec<Mark>,
    excluded: Vec<DeclId>,
    wrong: Vec<Mark>,
}

impl Table {
    /// Count all complete routes in the author’s scope before matching the kind.
    /// Append the applicable lookup diagnostic unless the failure is consequential.
    pub fn lookup(
        &self,
        id: &RefId,
        at: &Mark,
        expected: Expected,
        errors: &mut Vec<Issue>,
    ) -> Option<Lookup> {
        let mut found = Candidates {
            state_projection: matches!(expected, Expected::Value | Expected::MachineState),
            ..Candidates::default()
        };
        if expected == Expected::Use && id.path.len() < 2 {
            let target = DeclId::file(&id.path);
            let mark = self.mark(&target);
            let code = if mark.is_some() {
                "E_WRONG_KIND"
            } else {
                "E_UNRESOLVED_SYMBOL"
            };
            errors.push(at.error(code, "qualified set or library hook", mark));
            return None;
        }
        let file = DeclId::file(&id.author.namespace);
        if let Some(hook) = registered_hook(&id.path)
            && id.fields.is_empty()
        {
            let (name, namespace) = id.path.split_last()?;
            let target = DeclId::file(namespace).child(Kind::Library(hook), name, Origin::Authored);
            found.complete.push(Route {
                hops: vec![],
                target,
                conditional: false,
                absent: vec![],
            });
        }
        // The same declaration through two prefixes represents two routes.
        for split in (1..id.path.len()).chain(std::iter::once(0)) {
            let Some((head, tail)) = id.path.split_at_checked(split) else {
                continue;
            };
            let root = if split == 0 {
                file.clone()
            } else {
                DeclId::file(head)
            };
            if !self.declarations.contains_key(&root) {
                continue;
            }
            found.follow(self, &file, &root, tail, &id.fields, split == 0);
        }
        if expected == Expected::Use && found.complete.is_empty() {
            let namespace = DeclId::file(&id.path);
            found.wrong.extend(self.mark(&namespace));
        }
        found.finish(self, id, at, expected, errors)
    }
}

impl Table {
    // Follow named record links only for ordinary paths. Contextual input
    // and payload projections are not submitted to route lookup at all.
    fn projected<'a>(
        &'a self,
        mut owner: &'a DeclId,
        readers: &BTreeSet<&Vec<String>>,
        failed: &mut Option<Mark>,
        hops: &mut Vec<DeclId>,
        field: &str,
    ) -> Option<&'a DeclId> {
        let mut visited = BTreeSet::new();
        while let Some(next) = self.records.get(owner) {
            if !visited.insert(owner)
                || self
                    .selections
                    .get(owner)
                    .is_some_and(|mask| !mask.contains(field))
            {
                return None;
            }
            hops.push(owner.clone());
            owner = next;
            let info = self.declarations.get(owner)?;
            if failed.is_none() && readers.iter().any(|reader| !info.audience.admits(reader)) {
                *failed = Some(info.mark.clone());
            }
        }
        Some(owner)
    }
}

impl Candidates {
    fn alias(&mut self, table: &Table, current: &DeclId) {
        if let Some(lookup) = table.uses.get(current) {
            let mut add = |r: &Route| {
                let mut route = r.clone();
                route.hops.insert(0, current.clone());
                self.complete.push(route);
            };
            match lookup {
                Lookup::Settled(route) => add(route),
                Lookup::Deferred(routes) => {
                    self.pending = true;
                    routes.iter().for_each(add);
                }
            }
        } else {
            self.blocked = true;
        }
    }

    fn follow(
        &mut self,
        table: &Table,
        file: &DeclId,
        root: &DeclId,
        tail: &[String],
        fields: &[String],
        local: bool,
    ) {
        let mut scope = root.clone();
        let mut rest = tail.iter().peekable();
        let mut hops = Vec::new();
        let mut seen = BTreeSet::new();
        let mut readers = BTreeSet::from([&file.namespace]);
        let mut failed = None;
        let mut next = rest.next().and_then(|n| table.member(&scope, n));
        while let Some(current) = next {
            if table.rejects(current) {
                self.blocked = true;
                return;
            }
            let Some(decl) = table.declarations.get(current) else {
                return;
            };
            let local = local && scope == *file && hops.is_empty();
            if current.kind() == Kind::Use {
                if !local && !decl.audience.admits(&file.namespace) {
                    self.hidden.push(decl.mark.clone());
                    return;
                }
                if !local || rest.peek().is_some() || !fields.is_empty() {
                    self.wrong.push(decl.mark.clone());
                    return;
                }
                self.alias(table, current);
                return;
            }
            if failed.is_none() && readers.iter().any(|reader| !decl.audience.admits(reader)) {
                failed = Some(decl.mark.clone());
            }
            if let Some(header) = table.headers.get(current) {
                if !seen.insert((current, rest.len())) {
                    self.blocked = true;
                    return;
                }
                readers.insert(&current.namespace);
                hops.push(current.clone());
                if current.kind() == Kind::Facade {
                    let Some((name, ns)) = header.path.split_last() else {
                        return;
                    };
                    scope = DeclId::file(ns);
                    next = table.member(&scope, name);
                    continue;
                }
                scope = DeclId::file(&header.path);
                if let Some(name) = rest.next() {
                    next = table.member(&scope, name);
                    continue;
                }
            }
            let mut selected = current;
            let mut members = rest
                .map(|n| (n, true))
                .chain(fields.iter().map(|n| (n, false)))
                .peekable();
            while let Some((name, qualified)) = members.next() {
                // A state projection denotes the machine itself. Keep the
                // suffix on RefId and continue normal lookup for real fields
                // called state on records, columns and component members.
                if self.state_projection
                    && !qualified
                    && name == "state"
                    && members.peek().is_none()
                    && selected.kind() == Kind::Top(Top::Machine)
                {
                    break;
                }
                if qualified && selected.kind() != Kind::Generator {
                    self.wrong.push(decl.mark.clone());
                    return;
                }
                if !qualified {
                    let Some(owner) =
                        table.projected(selected, &readers, &mut failed, &mut hops, name)
                    else {
                        return;
                    };
                    if table.pending_records.contains(owner) {
                        self.pending = true;
                        return;
                    }
                    selected = owner;
                }
                let Some(child) = self.member(table, selected, name, qualified) else {
                    return;
                };
                if failed.is_none()
                    && let Some(info) = table.declarations.get(child)
                    && readers.iter().any(|reader| !info.audience.admits(reader))
                {
                    failed = Some(info.mark.clone());
                }
                hops.push(selected.clone());
                selected = child;
            }
            self.record(table, selected, hops, failed);
            return;
        }
    }

    fn member<'a>(
        &mut self,
        table: &'a Table,
        selected: &DeclId,
        name: &str,
        qualified: bool,
    ) -> Option<&'a DeclId> {
        let child = table.member(selected, name)?;
        if matches!(child.kind(), Kind::Parameter | Kind::Formal | Kind::Step) {
            return None;
        }
        if table.rejects(child) {
            self.blocked = true;
            return None;
        }
        let product = matches!(
            child.kind(),
            Kind::Top(Top::Type | Top::Obligation | Top::Invariant)
        );
        (qualified == product).then_some(child)
    }

    fn record(
        &mut self,
        table: &Table,
        selected: &DeclId,
        hops: Vec<DeclId>,
        failed: Option<Mark>,
    ) {
        if let Some(limiter) = failed {
            self.hidden.extend(
                hops.iter()
                    .filter(|h| table.headers.contains_key(*h))
                    .filter_map(|h| table.mark(h))
                    .filter(|m| m != &limiter),
            );
            self.hidden.push(limiter);
            return;
        }
        let conditional = table
            .declarations
            .get(selected)
            .is_some_and(|d| d.conditional);
        let mut conditional = conditional;
        if conditional
            && let Some(owner) = selected.parent()
            && let Some(shape) = table.shapes.get(&owner)
        {
            let Some(shape) = shape else {
                self.blocked = true;
                return;
            };
            if !shape.present() {
                self.excluded.push(selected.clone());
                self.absent.extend(table.mark(&owner));
                self.absent.extend(shape.sites.iter().cloned());
                return;
            }
            conditional = false;
        }
        self.complete.push(Route {
            hops,
            target: selected.clone(),
            absent: vec![],
            conditional,
        });
    }

    fn finish(
        self,
        table: &Table,
        id: &RefId,
        at: &Mark,
        expected: Expected,
        errors: &mut Vec<Issue>,
    ) -> Option<Lookup> {
        let certain = self.complete.iter().filter(|r| !r.conditional).count();
        if certain > 1 {
            let related = self
                .complete
                .iter()
                .filter(|r| !r.conditional)
                .flat_map(|r| r.hops.iter().chain(std::iter::once(&r.target)))
                .filter_map(|h| table.mark(h));
            let mut issue = at.error("E_AMBIGUOUS_ROUTE", "unique accessible route", related);
            issue.routes = self
                .complete
                .into_iter()
                .filter(|r| !r.conditional)
                .collect();
            errors.push(issue);
        } else if self.blocked {
            return None;
        } else if self.pending || certain < self.complete.len() {
            return Some(Lookup::Deferred(self.complete));
        } else if let Some(mut route) = self.complete.into_iter().next() {
            route.absent.extend(self.excluded);
            let bare_facade = id.path.len() == 1
                && route.hops.first().is_some_and(|h| h.kind() == Kind::Facade)
                && route.target.kind() != Kind::Set;
            if !bare_facade && expected.matches(&route.target, table) {
                return Some(Lookup::Settled(route));
            }
            let related = table
                .mark(&route.target)
                .or_else(|| route.hops.first().and_then(|h| table.mark(h)));
            let mut issue = at.error("E_WRONG_KIND", "compatible declaration", related);
            issue.routes.push(route);
            errors.push(issue);
        } else if !self.absent.is_empty() {
            errors.push(at.error(
                "E_UNRESOLVED_SYMBOL",
                "member of selected generator",
                self.absent,
            ));
        } else if !self.hidden.is_empty() {
            errors.push(at.error("E_VISIBILITY_VIOLATION", "accessible binding", self.hidden));
        } else if !self.wrong.is_empty() {
            errors.push(at.error("E_WRONG_KIND", "compatible declaration", self.wrong));
        } else {
            errors.push(at.error(expected.missing(), "resolvable path", []));
        }
        None
    }
}

/// Validate each forwarding edge once. Transitive containment follows from
/// adjacent checks. Failed edges invalidate dependent aliases and whole groups.
impl Table {
    /// Check all absolute import targets and propagate forwarding failures.
    pub fn imports(&mut self, errors: &mut Vec<Issue>) {
        let mut forward = BTreeMap::new();
        let mut failed = BTreeSet::new();
        for (alias, header) in &self.headers {
            let Some(decl) = self.declarations.get(alias) else {
                continue;
            };
            // A collision invalidates publication, never the independent
            // obligation to check the written target. A bare item import
            // has already failed the more specific placement check.
            if alias.kind() == Kind::Use || alias.kind() == Kind::Facade && decl.audience.local() {
                continue;
            }
            let target = if alias.kind() == Kind::Facade {
                let Some((name, namespace)) = header.path.split_last() else {
                    continue;
                };
                self.member(&DeclId::file(namespace), name).cloned()
            } else {
                let root = DeclId::file(&header.path);
                self.declarations.contains_key(&root).then_some(root)
            };
            let Some(target) = target else {
                errors.push(
                    header
                        .reference
                        .error("E_UNRESOLVED_SYMBOL", "import target", []),
                );
                failed.insert(alias.clone());
                continue;
            };
            forward.insert(alias.clone(), target.clone());
            // Collection kept a poisoned slot for propagation. Its first
            // declaration cannot supply the audience of a conflicted name.
            if self.rejects(&target) {
                continue;
            }
            let Some(item) = self.declarations.get(&target) else {
                continue;
            };
            let code = if target.kind() == Kind::Use || !item.audience.admits(&alias.namespace) {
                "E_VISIBILITY_VIOLATION"
            } else if !item.audience.covers(&decl.audience) {
                "E_PRIVATE_IN_PUBLIC_SIGNATURE"
            } else {
                continue;
            };
            let primary = if code == "E_VISIBILITY_VIOLATION" {
                &header.reference
            } else {
                &decl.mark
            };
            errors.push(primary.error(code, "accessible export", [item.mark.clone()]));
            failed.insert(alias.clone());
        }
        self.invalid.extend(failed);
        let mut done = BTreeSet::new();
        for start in forward.keys() {
            if done.contains(start) {
                continue;
            }
            let mut chain = Vec::new();
            let mut visit = BTreeMap::new();
            let mut current = start;
            while let Some(next) = forward.get(current) {
                if let Some(first) = visit.insert(current, chain.len()) {
                    let cycle = chain.get(first..).unwrap_or_default();
                    if let Some((closing, rest)) = cycle.split_last()
                        && let Some(h) = self.headers.get(*closing)
                    {
                        let related = rest
                            .iter()
                            .filter_map(|id| self.headers.get(*id))
                            .map(|h| h.reference.clone());
                        errors.push(h.reference.error(
                            "E_FACADE_CYCLE",
                            "terminating export",
                            related,
                        ));
                        self.invalid.insert((*closing).clone());
                    }
                    break;
                }
                if !done.insert(current) || self.invalid.contains(current) {
                    break;
                }
                chain.push(current);
                current = next;
            }
        }
        self.invalidate(&forward);
        self.imports = forward;
    }

    fn invalidate(&mut self, edges: &BTreeMap<DeclId, DeclId>) {
        let mut dependents = BTreeMap::<_, Vec<_>>::new();
        for (source, target) in edges {
            dependents
                .entry(target.clone())
                .or_default()
                .push(source.clone());
        }
        for group in &self.groups {
            if let Some((first, rest)) = group.split_first() {
                for alias in rest {
                    dependents
                        .entry(alias.clone())
                        .or_default()
                        .push(first.clone());
                    dependents
                        .entry(first.clone())
                        .or_default()
                        .push(alias.clone());
                }
            }
        }
        let mut queue = self.invalid.iter().cloned().collect::<VecDeque<_>>();
        while let Some(poisoned) = queue.pop_front() {
            for alias in dependents.remove(&poisoned).unwrap_or_default() {
                if self.invalid.insert(alias.clone()) {
                    queue.push_back(alias);
                }
            }
        }
    }

    /// Validate every written item import before publishing intact groups.
    pub fn bind_uses(&mut self, errors: &mut Vec<Issue>) {
        let mut staged = BTreeMap::new();
        let mut failed = Vec::new();
        for (alias, header) in &self.headers {
            if alias.kind() != Kind::Use {
                continue;
            }
            let id = RefId {
                author: alias.clone(),
                offset: header.reference.location.span.start,
                path: header.path.clone(),
                fields: vec![],
            };
            if let Some(route) = self.lookup(&id, &header.reference, Expected::Use, errors) {
                staged.insert(alias.clone(), route);
            } else {
                failed.push(alias.clone());
            }
        }
        self.invalid.extend(failed);
        self.invalidate(&BTreeMap::new());
        staged.retain(|alias, _| !self.invalid.contains(alias));
        // An item whose own route is unconditional is still unavailable
        // until every member of its group can be published atomically.
        for group in &self.groups {
            if group
                .iter()
                .any(|id| matches!(staged.get(id), Some(Lookup::Deferred(_))))
            {
                for id in group {
                    if let Some(slot) = staged.get_mut(id)
                        && let Lookup::Settled(route) = slot
                    {
                        *slot = Lookup::Deferred(vec![route.clone()]);
                    }
                }
            }
        }
        self.uses = staged;
    }
}

impl Table {
    /// Bind one authorized external probe using the same path traversal as
    /// authored references. Never select one route from an ambiguity.
    pub(super) fn probe(&self, binding: &[String], spelling: &str) -> Option<Route> {
        let mut routes = self.probe_routes(binding, spelling)?;
        if routes.len() != 1 {
            return None;
        }
        routes.pop()
    }

    /// Retain settled, complete routes in binding order for authorized kind checks.
    pub(super) fn probe_routes(&self, binding: &[String], spelling: &str) -> Option<Vec<Route>> {
        #[cfg(test)]
        super::inspection::LOOKUPS.with(|n| n.set(n.get() + 1));
        let file = DeclId::file(binding);
        if !self.declarations.contains_key(&file) {
            return None;
        }
        let mut pieces = spelling.split('.');
        let path: Vec<_> = pieces.next()?.split("::").map(str::to_owned).collect();
        let fields: Vec<_> = pieces.map(str::to_owned).collect();
        if path.iter().chain(&fields).any(String::is_empty) {
            return None;
        }
        let mut found = Candidates::default();
        for split in 0..path.len() {
            let (prefix, tail) = path.split_at(split);
            let root = if split == 0 {
                file.clone()
            } else {
                DeclId::file(prefix)
            };
            if self.declarations.contains_key(&root) {
                found.follow(self, &file, &root, tail, &fields, split == 0);
            }
        }
        if found.pending
            || found.blocked
            || found.complete.is_empty()
            || found.complete.iter().any(|route| route.conditional)
        {
            return None;
        }
        Some(found.complete)
    }
}
