//! Bind the complete authored revision. No partially published graph escapes.
pub(super) mod k2;
use super::{CheckResult, Refusal};
use k2::{Occurrences, Outcome};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use super::{
    Stage,
    diagnostics::{Diagnostics, ExportTrail, Issue, Location, Predecessors, UseSites},
    headers::{self, Table},
    identity::{DeclId, File, Kind, Mark, RefId, SiteId, Top},
    parameters::{Call, Supplied},
    recovery::direct_only,
    references,
    routes::{Expected, Lookup},
    signatures::{Atom, Check, Fact},
};
use crate::catalog::versions::VersionedCatalog;
use faro_syntax::syntax::{
    ast::{AttrVal, Expr, FieldPath},
    authored::{NodeId, Role, Setting, SiteRole},
    token::TokenKind as K,
};

/// The kind required at a written site and the outcome of route lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Reference {
    /// Authored reference site.
    pub mark: Mark,
    /// Kind required by the enclosing syntax or signature.
    pub expected: Expected,
    /// Settled route or pending alternatives.
    pub lookup: Lookup,
}
/// One body item, including the complete written call and immediate bindings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Spread {
    /// Complete spread including any parenthesized arguments.
    pub written: Mark,
    /// Key of the referenced set in the source graph.
    pub reference: RefId,
    /// Immediate bindings in formal order for a settled spread.
    pub args: Vec<Supplied>,
}
/// Revision-local, unexpanded binding facts. The analysis retains its original documents.
#[derive(Debug, Default)]
pub(super) struct SourceGraph {
    /// Complete declarations and checked import bindings.
    pub table: Table,
    /// Locations of each settings list.
    pub sites: BTreeMap<SiteId, Mark>,
    /// File and settings-list indices in the retained authored revision.
    pub inputs: BTreeMap<SiteId, (usize, usize)>,
    /// All references keyed by author and original spelling.
    pub references: BTreeMap<RefId, Reference>,
    /// Classified settings keyed by list and body ordinal.
    pub fields: BTreeMap<(SiteId, usize), Fact>,
    /// Call sites keyed by list and body ordinal.
    pub spreads: BTreeMap<(SiteId, usize), Spread>,
    pub eligible: BTreeMap<RefId, k2::Eligible>,
    pub holds: BTreeSet<RefId>,
    #[cfg(test)]
    pub evidence: Option<Box<k2::Evidence>>,
    // Drained before the graph leaves this binding pass.
    failed: Vec<Failure>,
    exports: BTreeMap<DeclId, Vec<RefId>>,
    reverse: BTreeMap<DeclId, Vec<(DeclId, Mark)>>,
}

#[derive(Debug)]
struct Failure {
    id: RefId,
    #[cfg(test)]
    evidence: (Mark, Expected, Vec<&'static str>),
    #[cfg(test)]
    alternatives: Vec<super::routes::Route>,
}

impl Failure {
    fn new(id: RefId, mark: Mark, expected: Expected, issues: &[Issue]) -> Self {
        #[cfg(not(test))]
        {
            let _ = (expected, issues);
            drop(mark);
        }
        Self {
            id,
            #[cfg(test)]
            alternatives: issues
                .iter()
                .flat_map(|issue| issue.routes.iter().cloned())
                .collect(),
            #[cfg(test)]
            evidence: (
                mark,
                expected,
                issues.iter().map(|issue| issue.code).collect(),
            ),
        }
    }
}

/// Count the actual worklist only in unit builds.
#[cfg(test)]
#[derive(Default)]
pub(super) struct Work {
    #[cfg(test)]
    /// Dequeued nodes and inspected edges for each export.
    pub visited: BTreeMap<DeclId, (usize, usize)>,
    #[cfg(test)]
    /// Aliases surviving atomic group publication.
    pub published: BTreeSet<DeclId>,
    /// Count predecessor writes, ordering visits, reverse edges and diagnostic handles.
    pub evidence: usize,
}

/// Check all unconditional bindings, publishing a graph only on complete success.
///
/// # Errors
/// Returns binding diagnostics for any invalid declaration, reference or shared setting.
pub(super) fn collect(catalog: &VersionedCatalog) -> CheckResult<SourceGraph> {
    collect_with(
        catalog,
        #[cfg(test)]
        &mut Work::default(),
    )
}

/// Run the production traversal with optional test-only work counters.
///
/// # Errors
/// Returns the same diagnostics as `collect`, including all failed export checks.
pub(super) fn collect_with(
    catalog: &VersionedCatalog,
    #[cfg(test)] work: &mut Work,
) -> CheckResult<SourceGraph> {
    let files = File::all(catalog);
    let mut errors = Vec::new();
    let mut definitions = Vec::new();
    let mut table = headers::collect(&files, &mut definitions, &mut errors);
    table.imports(&mut errors);
    let (graph, fault) = bodies(
        table,
        &files,
        &mut errors,
        &mut definitions,
        #[cfg(test)]
        None,
        #[cfg(test)]
        work,
    );
    if errors.is_empty() {
        fault.map_or(Ok(graph), |reason| Err(reason.into()))
    } else {
        Err(Diagnostics::new(Stage::Binding, errors)
            .with_access(&graph.table)
            .into())
    }
}

/// Rebuild affected bindings from the same immutable syntax and header index.
/// A failed group cannot leave even an unconditional alias usable.
pub(super) fn replay(
    table: Table,
    files: &[File<'_>],
    errors: &mut Vec<Issue>,
    #[cfg(test)] provisional: &SourceGraph,
) -> (SourceGraph, Option<Refusal>) {
    bodies(
        table,
        files,
        errors,
        &mut vec![],
        #[cfg(test)]
        Some(provisional),
        #[cfg(test)]
        &mut Work::default(),
    )
}

fn bodies(
    mut table: Table,
    files: &[File<'_>],
    errors: &mut Vec<Issue>,
    definitions: &mut Vec<(usize, DeclId)>,
    #[cfg(test)] provisional: Option<&SourceGraph>,
    #[cfg(test)] work: &mut Work,
) -> (SourceGraph, Option<Refusal>) {
    let first = errors.len();
    table.bind_uses(errors);
    // Only the alias whose own lookup emitted the issue failed the lookup.
    // Other siblings can be absent solely because publication was atomic.
    let mut failed = Vec::new();
    let mut issues = errors[first..].iter().peekable();
    for (alias, header) in &table.headers {
        if alias.kind() == Kind::Use
            && let Some(issue) = issues.next_if(|i| i.primary == header.reference.location)
        {
            failed.push(Failure::new(
                RefId {
                    author: alias.clone(),
                    offset: issue.primary.span.start,
                    path: header.path.clone(),
                    fields: vec![],
                },
                header.reference.clone(),
                Expected::Use,
                std::slice::from_ref(issue),
            ));
        }
    }
    #[cfg(test)]
    work.published.extend(
        table
            .headers
            .keys()
            .filter(|id| !table.rejects(id))
            .cloned(),
    );
    let mut graph = SourceGraph {
        table,
        failed,
        ..SourceGraph::default()
    };
    for types in [true, false] {
        for file in files {
            if !graph.table.rejects(&file.root) {
                references::ordinary(&mut graph, file, types, errors);
            }
        }
    }
    let mut written = Occurrences::default();
    for (index, file) in files.iter().enumerate() {
        if !graph.table.rejects(&file.root) {
            graph.settings(
                index,
                file,
                definitions,
                errors,
                &mut written,
                #[cfg(test)]
                provisional,
            );
        }
    }
    for uses in graph.reverse.values_mut() {
        uses.sort_by(|(_, a), (_, b)| {
            (&a.ns, &a.location.path, a.location.span.start).cmp(&(
                &b.ns,
                &b.location.path,
                b.location.span.start,
            ))
        });
    }
    let pass = k2::summarize(&graph, files, &written);
    let fault = pass.fault();
    let decisions = graph.check_exports(
        &pass,
        errors,
        definitions,
        #[cfg(test)]
        work,
    );
    let fault = fault.or(decisions.fault);
    #[cfg(test)]
    k2::tests::cases::measure::pass_rows(&pass, &decisions, files, &written);
    #[cfg(test)]
    {
        graph.evidence = Some(pass.into_evidence());
    }
    drop(std::mem::take(&mut graph.failed));
    graph.eligible = decisions.eligible;
    graph.holds = decisions.holds;
    graph.affected_uses(
        definitions,
        errors,
        #[cfg(test)]
        work,
    );
    #[cfg(test)]
    k2::tests::cases::measure::binding_sample(work);
    (graph, fault)
}

impl SourceGraph {
    /// Resolve a bare operation against its enclosing component. Only the
    /// lookup uses a qualified path. The source key keeps the authored name.
    pub fn bind_sibling(
        &mut self,
        author: &DeclId,
        at: Mark,
        path: &FieldPath,
        scoped: &FieldPath,
        errors: &mut Vec<Issue>,
    ) {
        let expected = Expected::Item(Kind::Port);
        let mut id = RefId {
            author: author.clone(),
            offset: at.location.span.start,
            path: scoped.path.segments.clone(),
            fields: scoped.fields.clone(),
        };
        let first = errors.len();
        let lookup = self.table.lookup(&id, &at, expected, errors);
        id.path.clone_from(&path.path.segments);
        id.fields.clone_from(&path.fields);
        if let Some(lookup) = lookup {
            self.references.insert(
                id,
                Reference {
                    mark: at,
                    expected,
                    lookup,
                },
            );
        } else {
            self.failed
                .push(Failure::new(id, at, expected, &errors[first..]));
        }
    }

    /// Bind at the original reference site, recording a settled or deferred route.
    /// On failure append the diagnostic and leave the reference unpublished.
    pub fn bind(
        &mut self,
        author: &DeclId,
        at: Mark,
        path: &FieldPath,
        expected: Expected,
        exposed: bool,
        errors: &mut Vec<Issue>,
    ) -> Option<RefId> {
        let id = RefId {
            author: author.clone(),
            offset: at.location.span.start,
            path: path.path.segments.clone(),
            fields: path.fields.clone(),
        };
        let first = errors.len();
        let Some(lookup) = self.table.lookup(&id, &at, expected, errors) else {
            self.failed
                .push(Failure::new(id, at, expected, &errors[first..]));
            return None;
        };
        if exposed {
            self.exports
                .entry(author.clone())
                .or_default()
                .push(id.clone());
        }
        self.references.insert(
            id.clone(),
            Reference {
                mark: at,
                expected,
                lookup,
            },
        );
        Some(id)
    }
    fn settings(
        &mut self,
        file_index: usize,
        file: &File<'_>,
        definitions: &mut Vec<(usize, DeclId)>,
        errors: &mut Vec<Issue>,
        written: &mut Occurrences,
        #[cfg(test)] provisional: Option<&Self>,
    ) {
        let mut ordinals = BTreeMap::<_, usize>::new();
        for (site_index, site) in file.doc.source.sites.iter().enumerate() {
            let Some(owner) = self.table.owner(file, site.owner).cloned() else {
                continue;
            };
            let ordinal = ordinals.entry(owner.owners.first().cloned()).or_default();
            let mut containment: Vec<_> = file.parents(site.owner).collect();
            containment.reverse();
            let id = SiteId {
                owner,
                role: site.role,
                containment,
                ordinal: *ordinal,
            };
            *ordinal += 1;
            self.sites.insert(id.clone(), file.node(site.node));
            self.inputs.insert(id.clone(), (file_index, site_index));
            for (index, item) in site.items.iter().enumerate() {
                let begin = errors.len();
                let outcome = match item {
                    Setting::Spread {
                        node,
                        path,
                        actuals,
                    } => {
                        let at = file.node(file.child(*node, Role::Path));
                        let fp = FieldPath {
                            path: path.clone(),
                            fields: vec![],
                        };
                        if let Some(reference) =
                            self.bind(&id.owner, at, &fp, Expected::Item(Kind::Set), false, errors)
                        {
                            let written = file.node(*node);
                            let args = self.arguments(
                                &id.owner,
                                file,
                                &reference,
                                &written,
                                actuals.as_ref(),
                                errors,
                            );
                            let outcome = match self.references.get(&reference) {
                                Some(reference) if reference.lookup.settled().is_none() => {
                                    Outcome::Deferred
                                }
                                Some(reference)
                                    if reference.lookup.settled().is_some_and(|route| {
                                        self.table.signatures.contains_key(&route.target)
                                    }) =>
                                {
                                    Outcome::Checked
                                }
                                _ => Outcome::Failed,
                            };
                            self.spreads.insert(
                                (id.clone(), index),
                                Spread {
                                    written,
                                    reference,
                                    args,
                                },
                            );
                            outcome
                        } else {
                            #[cfg(test)]
                            if let Some(prior) = provisional
                                && let Some(failure) = self.failed.last()
                                && failure.evidence.2.is_empty()
                            {
                                k2::tests::blocked_spread(prior, self, &failure.id, &id, index);
                            }
                            Outcome::Failed
                        }
                    }
                    Setting::Named { node, key, value } => {
                        self.field(file, (&id, index), *node, key, Some(value), errors)
                    }
                    Setting::Flag { node, name } => {
                        self.field(file, (&id, index), *node, name, None, errors)
                    }
                };
                written.record(
                    &id,
                    if begin == errors.len() {
                        outcome
                    } else {
                        Outcome::Failed
                    },
                );
                if id.role == SiteRole::Definition {
                    definitions.extend((begin..errors.len()).map(|i| (i, id.owner.clone())));
                }
            }
        }
    }
    fn arguments(
        &mut self,
        author: &DeclId,
        file: &File<'_>,
        reference: &RefId,
        written: &Mark,
        actuals: Option<&faro_syntax::syntax::authored::ActualList>,
        errors: &mut Vec<Issue>,
    ) -> Vec<Supplied> {
        let Some(lookup) = self.references.get(reference).map(|r| &r.lookup) else {
            return vec![];
        };
        let Some(target) = lookup.provisional_set() else {
            return vec![];
        };
        if lookup.settled().is_some() {
            self.reverse
                .entry(target.clone())
                .or_default()
                .push((author.clone(), written.clone()));
            if author.kind() == Kind::Set {
                self.exports
                    .entry(author.clone())
                    .or_default()
                    .push(reference.clone());
            }
        } else {
            return vec![];
        }
        let (Some(declaration), Some(signature)) =
            (self.table.mark(target), self.table.signatures.get(target))
        else {
            return vec![];
        };
        let caller = self
            .table
            .signatures
            .get(author)
            .map(Vec::as_slice)
            .unwrap_or_default();
        Call {
            source: author,
            caller,
            signature,
            declaration,
            written: written.clone(),
        }
        .bind(file, actuals, errors)
    }

    fn field(
        &mut self,
        file: &File<'_>,
        (site, index): (&SiteId, usize),
        node: NodeId,
        key: &str,
        value: Option<&AttrVal>,
        errors: &mut Vec<Issue>,
    ) -> Outcome {
        let definition = site.role == SiteRole::Definition;
        let declaration = self.table.mark(&site.owner);
        if definition {
            // Successful policy syntax restricts actuals and defaults to
            // scalars. Only a value tree can contain a further written label.
            if value.is_none() && direct_only(key) {
                errors.push(file.key(node).error(
                    "E_HIDDEN_CONSENT",
                    "direct-only choice",
                    declaration,
                ));
                return Outcome::Failed;
            }
            let mut hidden = false;
            for token in file.tokens(node).windows(2).filter_map(|pair| match pair {
                [label, colon] if colon.kind == K::Colon && direct_only(&label.text) => Some(label),
                _ => None,
            }) {
                errors.push(file.mark(token.span).error(
                    "E_HIDDEN_CONSENT",
                    "direct-only choice",
                    declaration.clone(),
                ));
                hidden = true;
            }
            if hidden {
                return Outcome::Failed;
            }
        }
        let parameters = self
            .table
            .signatures
            .get(&site.owner)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let check = Check {
            file,
            owner: &site.owner,
            parameters,
            node,
            key,
            value,
        };
        if check.blocked() {
            return Outcome::Blocked;
        }
        match check.run() {
            Ok(fact) => {
                let mut outcome = Outcome::Checked;
                for (mark, atom) in &fact.values {
                    if let Atom::Resource(expected, path) = atom {
                        let reference = self.bind(
                            &site.owner,
                            mark.clone(),
                            path,
                            *expected,
                            definition,
                            errors,
                        );
                        match reference.and_then(|id| self.references.get(&id)) {
                            None => outcome = Outcome::Failed,
                            Some(r)
                                if r.lookup.settled().is_none()
                                    && !matches!(outcome, Outcome::Failed) =>
                            {
                                outcome = Outcome::Deferred;
                            }
                            Some(_) => {}
                        }
                    }
                }
                self.fields.insert((site.clone(), index), fact);
                outcome
            }
            Err((code, mark)) if definition => {
                let mut related = vec![];
                if mark != file.key(node) {
                    related.push(file.key(node));
                }
                related.extend(declaration);
                errors.push(mark.error(code, "shareable setting", related));
                Outcome::Failed
            }
            Err(_) => {
                // Local direct-only choices are owned here. Check written
                // premises now without validating receiver-specific forms.
                if let Some(value) = value {
                    self.premises(file, &site.owner, node, key, value, errors);
                }
                Outcome::Receiver
            }
        }
    }

    fn premises(
        &mut self,
        file: &File<'_>,
        author: &DeclId,
        node: NodeId,
        key: &str,
        value: &AttrVal,
        errors: &mut Vec<Issue>,
    ) {
        let value_node = file.child(node, Role::Value);
        let mut operands = Vec::new();
        if matches!(
            key,
            "relaxed_by" | "without_relaxations" | "unless_relaxed_by"
        ) {
            operands.push((value_node, value));
        }
        if let AttrVal::Expr(Expr::Call { args, .. }) = value {
            let arg_nodes = file
                .doc
                .source
                .nodes
                .iter()
                .enumerate()
                .skip(value_node.0 + 1)
                .take_while(|(_, n)| n.span.start < file.span(value_node).end)
                .filter(|(_, n)| n.role == Role::Argument);
            for (arg, (n, _)) in args.iter().zip(arg_nodes) {
                use faro_syntax::syntax::ast::{AttrItem, AttrKey};
                if let AttrItem::Named {
                    key: AttrKey::Word(name),
                    value,
                } = arg
                {
                    let operand = file.child(NodeId(n), Role::Value);
                    if name == "relaxed_by" {
                        operands.push((operand, value));
                    }
                    if name == "dlq"
                        && let AttrVal::Expr(Expr::FieldPath(p)) = value
                    {
                        self.bind(
                            author,
                            file.node(operand),
                            p,
                            Expected::Message,
                            false,
                            errors,
                        );
                    }
                }
            }
        }
        for (n, v) in operands {
            let mut bind = |at, path: &FieldPath| {
                self.bind(
                    author,
                    file.node(at),
                    path,
                    Expected::Item(Kind::Top(Top::Relaxation)),
                    false,
                    errors,
                );
            };
            match v {
                AttrVal::Expr(Expr::FieldPath(p)) => bind(n, p),
                AttrVal::List { items, .. } => {
                    for (i, child) in items.iter().zip(file.children(n, Role::Value)) {
                        if let AttrVal::Expr(Expr::FieldPath(p)) = i {
                            bind(child, p);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Attach shared reverse-use evidence to definition failures only.
    pub(super) fn affected_uses(
        &self,
        definitions: &[(usize, impl std::borrow::Borrow<DeclId>)],
        errors: &mut [Issue],
        #[cfg(test)] work: &mut Work,
    ) {
        if definitions.is_empty() {
            return;
        }
        // Build a reverse tape once, recording source locations rather than
        // retaining any part of the invalid source graph.
        let mut rows = BTreeMap::new();
        let mut input = Vec::new();
        for (_, start) in definitions {
            let start = start.borrow();
            if self.reverse.contains_key(start) && !rows.contains_key(start) {
                rows.insert(start, input.len());
                input.push(start);
            }
        }
        let mut sites = Vec::new();
        while let Some(current) = input.get(sites.len()).copied() {
            let mut links = Vec::new();
            for (author, site) in self.reverse.get(current).into_iter().flatten() {
                let next = self.reverse.contains_key(author).then(|| {
                    *rows.entry(author).or_insert_with(|| {
                        input.push(author);
                        input.len() - 1
                    })
                });
                links.push((next, site.location.clone()));
                #[cfg(test)]
                {
                    work.evidence += 1;
                }
            }
            sites.push(links);
        }
        let sites: UseSites = sites.into();
        for (index, start) in definitions {
            let start = start.borrow();
            if let Some(row) = rows.get(start)
                && let Some(issue) = errors.get_mut(*index)
            {
                issue.uses = Some((*row, Arc::clone(&sites)));
                #[cfg(test)]
                {
                    work.evidence += 1;
                }
            }
        }
    }

    fn check_exports(
        &self,
        pass: &k2::Pass<'_>,
        errors: &mut Vec<Issue>,
        definitions: &mut Vec<(usize, DeclId)>,
        #[cfg(test)] work: &mut Work,
    ) -> k2::Decisions {
        let decisions = k2::Decisions::evaluate(pass);
        for root in self.exports.keys() {
            let Some(decl) = self.table.declarations.get(root) else {
                continue;
            };
            if decl.audience.local() {
                continue;
            }
            let mut queue = VecDeque::from([(root, 0)]);
            let mut seen = BTreeSet::from([root]);
            let mut tree = ExportTree::new(&decl.mark);
            while let Some((current, parent)) = queue.pop_front() {
                let edges = self
                    .exports
                    .get(current)
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                #[cfg(test)]
                {
                    let stats = work.visited.entry(root.clone()).or_default();
                    stats.0 += 1;
                    stats.1 += edges.len();
                }
                for edge in edges {
                    let Some(reference) = self.references.get(edge) else {
                        continue;
                    };
                    let Some(route) = reference.lookup.settled() else {
                        continue;
                    };
                    if route.target.kind() == Kind::Set {
                        if seen.insert(&route.target) {
                            let child = tree.push(parent, &reference.mark, None);
                            queue.push_back((&route.target, child));
                        }
                    } else if let Some(hidden) = std::iter::once(&route.target)
                        .chain(route.hops.iter())
                        .find(|id| {
                            !self.table.headers.contains_key(*id)
                                && !self.table.available(id, &decl.audience)
                        })
                    {
                        if decisions.withhold_privacy(pass, edge) {
                            continue;
                        }
                        tree.push(parent, &reference.mark, Some(errors.len()));
                        definitions.push((errors.len(), root.clone()));
                        errors.push(decl.mark.error(
                            "E_PRIVATE_IN_PUBLIC_SIGNATURE",
                            "visible dependency",
                            self.table.mark(hidden),
                        ));
                    }
                }
            }
            #[cfg(test)]
            {
                work.evidence += tree.steps.len();
            }
            tree.attach(
                errors,
                #[cfg(test)]
                work,
            );
        }
        decisions
    }
}

/// The BFS selects a single shortest predecessor for each helper. The
/// children of each row interleave leaks and helpers in written order.
struct ExportTree {
    steps: Vec<(Option<usize>, Location)>,
    children: Vec<Vec<usize>>,
    issues: Vec<Option<usize>>,
}

impl ExportTree {
    fn new(root: &Mark) -> Self {
        Self {
            steps: vec![(None, root.location.clone())],
            children: vec![vec![]],
            issues: vec![None],
        }
    }

    fn push(&mut self, parent: usize, mark: &Mark, issue: Option<usize>) -> usize {
        let index = self.steps.len();
        self.steps.push((Some(parent), mark.location.clone()));
        self.issues.push(issue);
        self.children.push(vec![]);
        if let Some(children) = self.children.get_mut(parent) {
            children.push(index);
        }
        index
    }

    // Child edges originate in one file and appear in source order. No
    // leak is an ancestor of another. DFS therefore gives the lexicographic
    // order of the complete related-site sequences in one linear sweep.
    fn attach(self, errors: &mut [Issue], #[cfg(test)] work: &mut Work) {
        if !self.issues.iter().any(Option::is_some) {
            return;
        }
        let steps: Predecessors = self.steps.into();
        let mut stack = vec![0];
        let mut order = 0;
        while let Some(leaf) = stack.pop() {
            #[cfg(test)]
            {
                work.evidence += 1;
            }
            if let Some(Some(index)) = self.issues.get(leaf)
                && let Some(issue) = errors.get_mut(*index)
            {
                issue.export = Some(ExportTrail {
                    leaf,
                    order,
                    steps: Arc::clone(&steps),
                });
                order += 1;
                #[cfg(test)]
                {
                    work.evidence += 1;
                }
            }
            if let Some(children) = self.children.get(leaf) {
                stack.extend(children.iter().rev().copied());
            }
        }
    }
}
