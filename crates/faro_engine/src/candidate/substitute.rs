//! Materialization starts only after the checked graph bounds all set
//! instances to depth 32, 4,096 units per root and 1,000,000 overall.
//! The walk follows settled edges and never mutates the authored tree.

use super::{
    Stage,
    binding::Spread,
    dependencies::Dependencies,
    diagnostics::{Category, Diagnostics, Issue, Location, Remedy},
    failure::{Capture, Failure, Producer},
    graph::{CheckedGraph, Index},
    identity::{DeclId, File, Kind, Origin as Source, SiteId},
    origins::{
        Arena, Binding, Bound, Edge, Frame, FrameId, Origin, OriginId, Site, Slot, Supplier,
    },
    parameters::{Argument, Parameter, Scalar, Supplied},
    signatures::{Atom, FIELDS, Fact, Shape},
};
use faro_syntax::syntax::authored::{Setting, SiteRole};
use std::{collections::BTreeMap, sync::Arc};

/// Effective authored value before any receiver checks or implicit defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Value {
    /// Fixed or substituted whole scalar.
    Scalar(Bound),
    /// Original classified operands, with container shape on the source tape.
    Classified,
    /// Inline syntax awaiting its receiver contract, even for an empty list.
    Local,
}

/// One output and its occurrence, in the order received.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Contribution {
    /// Effective field value.
    pub value: Value,
    /// Exact occurrence in the revision-local arena.
    pub origin: OriginId,
}

/// One symbolic or concrete list after in-place spread substitution.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Target {
    /// Contributions in depth-first written order.
    pub ordered: Vec<Contribution>,
    /// Field key to position in the ordered vector.
    pub by_key: BTreeMap<String, usize>,
}

/// Complete output from this revision. An error publishes none of it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Contributions {
    /// Lists keyed by structural receiver, including individual retries.
    pub targets: BTreeMap<SiteId, Target>,
    /// Shared occurrence and immediate forwarding links.
    pub arena: Arena,
    /// Reverse references and distinct default selections.
    pub dependencies: Dependencies,
}

#[cfg(test)]
thread_local! {
    static STARTS: std::cell::Cell<usize> = const {std::cell::Cell::new(0)};
}

/// Consume the number of walks actually begun on this test thread.
#[cfg(test)]
pub(super) fn take_starts() -> usize {
    STARTS.with(|count| count.replace(0))
}

/// Work observed during substitution, independent of stored summaries.
#[cfg(test)]
#[derive(Default)]
pub(super) struct Probe {
    /// Charges at the actual entry, slot and field visits.
    pub totals: super::budget::Totals,
    /// Definition entries including symbolic roots.
    pub entries: usize,
    /// Formal bindings including placeholders.
    pub bindings: usize,
    /// Stored output origins, including inline fields.
    pub origins: usize,
    current: super::budget::Summary,
}

/// Instantiate every checked definition and receiver.
///
/// # Errors
/// Returns ordered diagnostics alone for invalid bindings, outputs or collisions.
pub(super) fn instantiate(graph: &CheckedGraph) -> Result<Contributions, Diagnostics> {
    instantiate_with(
        graph,
        #[cfg(test)]
        &mut Probe::default(),
    )
}

/// Walk with an optional test-only accounting probe.
///
/// # Errors
/// Returns the same diagnostics as `instantiate`.
pub(super) fn instantiate_with(
    graph: &CheckedGraph,
    #[cfg(test)] probe: &mut Probe,
) -> Result<Contributions, Diagnostics> {
    #[cfg(test)]
    STARTS.with(|count| count.set(count.get() + 1));
    let files = File::all(&graph.catalog);
    let index = Index::new(&graph.source, &files);
    let sites: BTreeMap<_, _> = graph
        .source
        .sites
        .keys()
        .enumerate()
        .map(|(i, s)| (s, i))
        .collect();
    let mut walk = Walk {
        index,
        formals: BTreeMap::new(),
        sites,
        fields: BTreeMap::new(),
        calls: BTreeMap::new(),
        output: Contributions {
            dependencies: Dependencies::new(&graph.source),
            ..Contributions::default()
        },
        capture: Capture::default(),
        errors: vec![],
        definitions: vec![],
        #[cfg(test)]
        probe,
    };
    walk.prepare();
    let mut roots: Vec<_> = graph.source.sites.iter().collect();
    roots.sort_by_cached_key(|(site, _)| super::budget::root_key(site));
    for (site, mark) in roots {
        if walk.root(site).is_none() {
            let mut issue = mark.error("E_UNRESOLVED_SYMBOL", "complete checked setting", []);
            issue.stage = Stage::Expansion;
            walk.errors.push(issue);
        }
    }
    if walk.errors.is_empty() {
        return Ok(walk.output);
    }
    #[cfg(test)]
    super::binding::k2::tests::cases::measure::expanded_rows(&walk.output.arena);
    let definitions: Vec<_> = walk
        .definitions
        .iter()
        .map(|(index, owner)| (*index, &owner.owner))
        .collect();
    graph.source.affected_uses(
        &definitions,
        &mut walk.errors,
        #[cfg(test)]
        &mut super::binding::Work::default(),
    );
    Err(Diagnostics::new(Stage::Expansion, walk.errors).with_access(&graph.source.table))
}

// Temporary per-invocation producer table. A rejected key does not turn
// into an additional producer at every caller. Unrelated keys still flow.
#[derive(Default)]
struct List<'a> {
    ordered: Vec<(&'a str, Contribution)>,
    first: BTreeMap<&'a str, OriginId>,
    duplicates: std::collections::BTreeSet<&'a str>,
}

struct Walk<'a> {
    index: Index<'a>,
    sites: BTreeMap<&'a SiteId, Site>,
    formals: BTreeMap<DeclId, usize>,
    fields: BTreeMap<(Site, usize), &'a Fact>,
    calls: BTreeMap<(Site, usize), (&'a Spread, &'a SiteId)>,
    output: Contributions,
    errors: Vec<Issue>,
    capture: Capture<'a>,
    definitions: Vec<(usize, &'a SiteId)>,
    #[cfg(test)]
    probe: &'a mut Probe,
}

impl<'a> Walk<'a> {
    // All structural keys are interned once per source. Repeated application
    // uses only dense site, body and slot indices.
    fn prepare(&mut self) {
        for &site in self.sites.keys() {
            self.output.arena.sites.push(site.clone());
        }
        self.output.dependencies.link(&self.index, &self.sites);
        let source = self.index.source;
        for (owner, signature) in &source.table.signatures {
            for (position, parameter) in signature.iter().enumerate() {
                let id = owner.child(Kind::Formal, &parameter.name, Source::Authored);
                self.formals.insert(id, position);
            }
        }
        for ((site, ordinal), fact) in &source.fields {
            if let Some(id) = self.sites.get(site) {
                self.fields.insert((*id, *ordinal), fact);
            }
        }
        for ((site, ordinal), spread) in &source.spreads {
            if let Some(id) = self.sites.get(site)
                && let Some(route) = source
                    .references
                    .get(&spread.reference)
                    .and_then(|r| r.lookup.settled())
                && let Some(&body) = self.index.bodies.get(&route.target)
            {
                self.calls.insert((*id, *ordinal), (spread, body));
            }
        }
    }

    fn root(&mut self, site: &'a SiteId) -> Option<()> {
        #[cfg(test)]
        {
            self.probe.current = super::budget::Summary::default();
        }
        let fields = self.walk(site, None, 0)?;
        #[cfg(test)]
        {
            let summary = self.probe.current;
            self.probe.totals.catalog += summary.work;
            self.probe.totals.roots.insert(site.clone(), summary);
        }
        let mut target = Target::default();
        for (key, field) in fields.ordered {
            target.by_key.insert(key.to_owned(), target.ordered.len());
            target.ordered.push(field);
        }
        self.output.targets.insert(site.clone(), target);
        Some(())
    }

    fn walk(&mut self, site: &'a SiteId, parent: Option<Edge>, depth: usize) -> Option<List<'a>> {
        let definition = site.role == SiteRole::Definition;
        let depth = depth.checked_add(usize::from(definition))?;
        let mut result = List::default();
        let id = *self.sites.get(site)?;
        let frame = self.output.arena.frames.len();
        self.output.arena.frames.push(Frame {
            site: id,
            parent,
            bindings: vec![],
        });
        self.output
            .dependencies
            .instances
            .entry(id)
            .or_default()
            .push(frame);
        if definition {
            #[cfg(test)]
            {
                self.probe.entries += 1;
                self.probe.current.depth = self.probe.current.depth.max(depth);
                self.probe.current.work += 1;
            }
            if !self.bind(frame, site, parent)? {
                return Some(result);
            }
        }
        let (_, items) = self.index.input(site)?;
        for (ordinal, item) in items.iter().enumerate() {
            let key = match item {
                Setting::Named { key, .. } | Setting::Flag { name: key, .. } => key.as_str(),
                Setting::Spread { .. } => {
                    let &(_, body) = self.calls.get(&(id, ordinal))?;
                    let edge = Edge {
                        caller: frame,
                        ordinal,
                    };
                    let nested = self.walk(body, Some(edge), depth)?;
                    for (key, field) in nested.ordered {
                        if !nested.duplicates.contains(key) {
                            self.insert(&mut result, frame, key, field)?;
                        }
                    }
                    continue;
                }
            };
            let fact = self.fields.get(&(id, ordinal)).copied();
            if definition && fact.is_none() {
                return None;
            }
            #[cfg(test)]
            if definition {
                self.probe.current.work +=
                    super::budget::item_work(&self.index, site, item, fact?)?;
            }
            self.emit(&mut result, frame, key, ordinal, fact)?;
        }
        Some(result)
    }

    fn spread(&self, edge: Edge) -> Option<&'a Spread> {
        let caller = self.output.arena.frames.get(edge.caller)?;
        Some(self.calls.get(&(caller.site, edge.ordinal))?.0)
    }

    fn bind(&mut self, frame: FrameId, site: &SiteId, parent: Option<Edge>) -> Option<bool> {
        let signature = self.index.source.table.signatures.get(&site.owner)?;
        let call = match parent {
            None => None,
            Some(edge) => {
                let spread = self.spread(edge)?;
                if spread.args.len() != signature.len() {
                    return None;
                }
                Some((edge.caller, spread))
            }
        };
        let mut valid = true;
        for (position, formal) in signature.iter().enumerate() {
            #[cfg(test)]
            {
                self.probe.bindings += 1;
                self.probe.current.work += 1;
            }
            let slot = Slot { frame, position };
            let binding = if let Some((caller, spread)) = call {
                self.argument(slot, formal, caller, spread.args.get(position)?)?
            } else {
                Binding {
                    supplier: Supplier::Symbolic,
                    value: Bound::Symbol(slot),
                }
            };
            self.output
                .arena
                .frames
                .get_mut(frame)?
                .bindings
                .push(binding);
            if let Bound::Concrete(value) = binding.value
                && !formal.domain?.accepts(value)
            {
                valid = false;
                self.range(slot, None, value)?;
            }
        }
        Some(valid)
    }

    fn argument(
        &mut self,
        slot: Slot,
        formal: &Parameter,
        caller: FrameId,
        argument: &Supplied,
    ) -> Option<Binding> {
        let arena = &self.output.arena;
        let reverse = &mut self.output.dependencies;
        if formal.default.is_some() {
            let index = if argument.value == Argument::Default {
                &mut reverse.selected
            } else {
                &mut reverse.skipped
            };
            index
                .entry((arena.frames.get(slot.frame)?.site, slot.position))
                .or_default()
                .push(slot);
        }
        let (supplier, value) = match &argument.value {
            Argument::Default => (
                Supplier::Default,
                Bound::Concrete(formal.default.as_ref()?.1?),
            ),
            Argument::Literal(value) => (Supplier::Literal, Bound::Concrete(*value)),
            Argument::Forward(id) => {
                let outer = Slot {
                    frame: caller,
                    position: *self.formals.get(id)?,
                };
                reverse.forwarded.entry(outer).or_default().push(slot);
                (Supplier::Forward(outer), arena.binding(outer)?.value)
            }
        };
        Some(Binding { supplier, value })
    }

    fn emit(
        &mut self,
        list: &mut List<'a>,
        frame: FrameId,
        key: &'a str,
        ordinal: usize,
        fact: Option<&Fact>,
    ) -> Option<()> {
        let site = self.output.arena.frames.get(frame)?.site;
        let mut slot = None;
        let value = match fact {
            None => Value::Local,
            Some(fact) => match fact.values.as_slice() {
                [(_, Atom::Scalar(value))] => Value::Scalar(Bound::Concrete(*value)),
                [(_, Atom::Formal(id))] => {
                    let source = Slot {
                        frame,
                        position: *self.formals.get(id)?,
                    };
                    let bound = self.output.arena.binding(source)?.value;
                    if let Bound::Concrete(value) = bound && !FIELDS.iter().any(|row| {
                        row.shareable
                            && row.key == fact.key
                            && matches!(row.shape, Shape::Scalar(domain) if domain.accepts(value))
                    }) {
                        self.range(source, Some((ordinal, fact)), value)?;
                        return Some(());
                    }
                    slot = Some(source);
                    Value::Scalar(bound)
                }
                _ => Value::Classified,
            },
        };
        let origin = self.output.arena.fields.len();
        self.output.arena.fields.push(Origin {
            frame,
            ordinal,
            slot,
        });
        let reverse = &mut self.output.dependencies;
        reverse
            .fields
            .entry((site, ordinal))
            .or_default()
            .push(origin);
        if let Some(slot) = slot {
            reverse.outputs.entry(slot).or_default().push(origin);
        }
        #[cfg(test)]
        {
            self.probe.origins += 1;
        }
        self.insert(list, frame, key, Contribution { value, origin })
    }

    fn insert(
        &mut self,
        list: &mut List<'a>,
        frame: FrameId,
        key: &'a str,
        field: Contribution,
    ) -> Option<()> {
        if let Some(first) = list.first.get(key) {
            list.duplicates.insert(key);
            // The common owner is itself visited once as a root. Report
            // there and attach its reverse uses, never again per caller.
            if self.output.arena.frames.get(frame)?.parent.is_none() {
                let first = self.producer(*first)?;
                let later = self.producer(field.origin)?;
                let right = later.path();
                let mut issue = self.issue(
                    right.first()?,
                    Category::Composition,
                    "E_DUPLICATE_ATTR",
                    later.field.name.clone(),
                    None,
                )?;
                issue.related = first
                    .path()
                    .into_iter()
                    .chain(right.into_iter().skip(1))
                    .collect();
                issue.expansion = Some(Box::new(Failure::Collision { first, later }));
                self.report(frame, issue)?;
            }
        } else {
            list.first.insert(key, field.origin);
            list.ordered.push((key, field));
        }
        Some(())
    }

    fn producer(&mut self, id: OriginId) -> Option<Producer> {
        let origin = self.output.arena.fields.get(id)?;
        self.capture.producer(
            &self.index,
            &self.output,
            origin.frame,
            origin.ordinal,
            origin.slot.map(|s| s.position),
        )
    }

    fn formal(&self, slot: Slot) -> Option<&'a Parameter> {
        let arena = &self.output.arena;
        let site = arena.sites.get(arena.frames.get(slot.frame)?.site)?;
        self.index
            .source
            .table
            .signatures
            .get(&site.owner)?
            .get(slot.position)
    }

    // Follow immediate suppliers back to the first concrete binding.
    // The error belongs to the owner writing that call. Every more distant
    // occurrence is a use of this same definition error.
    fn range(&mut self, slot: Slot, field: Option<(usize, &Fact)>, value: Scalar) -> Option<()> {
        let arena = &self.output.arena;
        let mut cursor = slot;
        let mut links = vec![];
        let owner = loop {
            let edge = arena.frames.get(cursor.frame)?.parent?;
            let spread = self.spread(edge)?;
            let argument = spread.args.get(cursor.position)?;
            links.push((self.formal(cursor)?, spread, argument));
            if let Supplier::Forward(previous) = arena.binding(cursor)?.supplier {
                cursor = previous;
            } else {
                break edge.caller;
            }
        };
        let root = arena.frames.get(owner)?;
        if root.parent.is_some() {
            return Some(());
        }
        let Scalar::Int(n) = value else { return None };
        let root_site = root.site;
        let (_, _, binding) = *links.first()?;
        let mut issue = if let Some((ordinal, fact)) = field {
            let producer = self.capture.producer(
                &self.index,
                &self.output,
                slot.frame,
                ordinal,
                Some(slot.position),
            )?;
            let supply = &links.last()?.2.mark;
            let mut issue = self.issue(
                &supply.location,
                Category::Signature,
                "E_ATTR_RANGE",
                producer.field.name.clone(),
                Some(n),
            )?;
            issue.expansion = Some(Box::new(Failure::Output(producer)));
            issue.related.push(fact.key_mark.location.clone());
            issue.related.push(fact.values.first()?.0.location.clone());
            issue
        } else {
            let frame = self
                .capture
                .frame(self.index.source, &self.output, slot.frame)?;
            let mut issue = self.issue(
                &binding.mark.location,
                Category::Parameter,
                "E_ARGUMENT_RANGE",
                frame.scope.formals.get(slot.position)?.name.clone(),
                Some(n),
            )?;
            issue.expansion = Some(Box::new(Failure::Binding {
                frame,
                position: slot.position,
            }));
            issue
        };
        for (formal, spread, arg) in links {
            issue.related.push(formal.mark.location.clone());
            if let Some(label) = &arg.label {
                issue.related.push(label.location.clone());
            }
            if arg.mark.location != issue.primary {
                issue.related.push(arg.mark.location.clone());
            }
            issue.related.push(spread.written.location.clone());
        }
        let site = self.output.arena.sites.get(root_site)?;
        if let Some(target) = self.index.source.table.declarations.get(&site.owner) {
            issue.related.push(target.mark.location.clone());
        }
        self.report(owner, issue)
    }

    fn issue(
        &mut self,
        primary: &Location,
        category: Category,
        code: &'static str,
        key: Arc<str>,
        number: Option<i128>,
    ) -> Option<Issue> {
        Some(Issue::authored(
            category,
            code,
            Stage::Expansion,
            primary.clone(),
            self.capture.namespace(primary, &self.index)?,
            Remedy::Expansion { key, number },
        ))
    }

    fn report(&mut self, frame: FrameId, issue: Issue) -> Option<()> {
        let arena = &self.output.arena;
        let site = arena.sites.get(arena.frames.get(frame)?.site)?;
        if site.role == SiteRole::Definition {
            self.definitions
                .push((self.errors.len(), *self.sites.get_key_value(site)?.0));
        }
        self.errors.push(issue);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        candidate::{Status, analyze, binding, diagnostics::Location, graph},
        catalog::{
            snapshot::{Snapshot, Source},
            versions,
        },
    };
    use std::{fmt::Write as _, sync::Arc};

    fn input(text: &str) -> Snapshot {
        Snapshot::synthetic(&[Source {
            path: "a.faro".into(),
            text: format!("namespace A\n{text}"),
        }])
        .unwrap()
    }

    fn failure(text: &str) -> Diagnostics {
        let analysis = analyze(input(text));
        assert_eq!(
            analysis.status().expect("unexpected refusal"),
            Status::Invalid(Stage::Expansion)
        );
        let errors = analysis.result.unwrap_err().language();
        assert!(errors.retained.is_empty());
        errors
    }

    fn written(at: &Location) -> &str {
        let file = &at.revision.files[at.path.as_ref()];
        assert_eq!(
            file.map.utf16_to_byte(&file.text, at.utf16.start),
            at.span.start
        );
        assert_eq!(
            file.map.utf16_to_byte(&file.text, at.utf16.end),
            at.span.end
        );
        &file.text[at.span.start..at.span.end]
    }

    #[test]
    fn one_shared_collision_per_key_and_independent_targets() {
        let errors = failure(
            "/* 🚦 */ attrs base = [pure, nondet]
attrs left = [...base]
attrs right = [...base]
attrs diamond = [...left, ...right]
attrs unused = [...diamond]
[...diamond] lock first
[...left, ...left] lock second
[...left, ...left] lock third",
        );
        assert_eq!(errors.issues.len(), 6);
        for (pair, issues) in errors.issues.chunks_exact(2).enumerate() {
            for (issue, key) in issues.iter().zip(["pure", "nondet"]) {
                assert_eq!(issue.code, "E_DUPLICATE_ATTR");
                assert_eq!(
                    issue.remedy,
                    Remedy::Expansion {
                        key: key.into(),
                        number: None
                    }
                );
                assert_eq!(
                    written(&issue.primary),
                    if pair == 0 { "...right" } else { "...left" }
                );
                let mut expected = vec!["...left", "...base", key, "...base", key];
                if pair == 0 {
                    expected.extend(["...diamond", "...diamond"]);
                }
                assert_eq!(
                    issue.related_sites().map(written).collect::<Vec<_>>(),
                    expected
                );
                assert!(issue.primary.span.start > issue.related[0].span.start);
            }
        }
        assert!(errors.issues[2].primary.span.start < errors.issues[4].primary.span.start);
    }

    #[test]
    fn narrowing_is_local_to_a_binding_and_its_suppliers() {
        let errors = failure(
            "attrs inner(n: Int(1..9)) = [max_attempts: n]
attrs bridge(p: Int) = [...inner(n: p)]
attrs outer(q: Int = 0) = [...bridge(p: q)]
attrs broken = [...outer()]
attrs affected = [...broken]
[...outer(q: 0)] lock a
[...outer(q: 0)] lock b",
        );
        assert_eq!(errors.issues.len(), 3);
        for issue in &errors.issues {
            assert_eq!(issue.code, "E_ARGUMENT_RANGE");
            assert_eq!(written(&issue.primary), "p");
            assert_eq!(
                issue
                    .related
                    .iter()
                    .take(6)
                    .map(written)
                    .collect::<Vec<_>>(),
                ["n: Int(1..9)", "n", "...inner(n: p)", "p: Int", "p", "q"]
            );
            assert_eq!(written(&issue.related[6]), "...bridge(p: q)");
            assert_eq!(written(&issue.related[7]), "q: Int = 0");
        }
        let mut owners: Vec<_> = errors
            .issues
            .iter()
            .map(|issue| written(issue.related.last().unwrap()))
            .collect();
        owners.sort_unstable();
        assert_eq!(owners, ["a", "b", "broken"]);
        let shared = errors.issues.iter().find(|i| i.uses.is_some()).unwrap();
        assert_eq!(written(shared.related_sites().last().unwrap()), "...broken");
    }

    #[test]
    fn distinguish_symbols_bindings_and_unclassified_inline_fields() {
        let text = format!(
            "attrs options(x: Int, y: Int) = [instances: x, max_actors: y]
attrs reverse(a: Int, b: Int) = [...options(y: a, x: b)]
[...reverse(b: {}, a: 3), relaxed_by: [], reentrant: false, local_value: f(x: 2)] lock local",
            i128::MAX
        );
        let expand = |text: &str| {
            let source = input(text);
            crate::candidate::check_destination(
                &source,
                &[
                    "E_ATTR_TARGET",
                    "E_ATTR_TARGET",
                    "E_ATTR_TARGET",
                    "E_UNKNOWN_ATTR",
                ],
            );
            crate::candidate::expanded(&source).unwrap()
        };
        let (graph, output) = expand(&text);
        let target = |name: &str| {
            output
                .targets
                .iter()
                .find(|(site, _)| site.owner.name() == name)
                .unwrap()
                .1
        };
        let symbolic = target("reverse");
        for (field, position) in symbolic.ordered.iter().zip([1, 0]) {
            let Value::Scalar(Bound::Symbol(placeholder)) = field.value else {
                panic!()
            };
            assert_eq!(placeholder.position, position);
            let slot = output.arena.fields[field.origin].slot.unwrap();
            assert_eq!(
                output.arena.binding(slot).unwrap().supplier,
                Supplier::Forward(placeholder)
            );
            assert_eq!(output.dependencies.forwarded[&placeholder], [slot]);
            assert_eq!(output.dependencies.outputs[&slot], [field.origin]);
        }
        let local = target("local");
        assert_eq!(local.by_key.len(), 5);
        assert!(!local.by_key.contains_key("rank"));
        let int = |n| Value::Scalar(Bound::Concrete(Scalar::Int(n)));
        assert_eq!(
            local.ordered.iter().map(|f| f.value).collect::<Vec<_>>(),
            [
                int(i128::MAX),
                int(3),
                Value::Local,
                Value::Scalar(Bound::Concrete(Scalar::Bool(false))),
                Value::Local
            ]
        );
        let at = &output.arena.fields[local.ordered[4].origin];
        let site = &output.arena.sites[output.arena.frames[at.frame].site];
        let (_, list) = graph.source.inputs[site];
        let doc = &graph.catalog.1["a.faro"].source;
        let Setting::Named { node, .. } = doc.sites[list].items[at.ordinal] else {
            panic!()
        };
        let span = doc.nodes[node.0].span;
        assert_eq!(&doc.text[span.start..span.end], "local_value: f(x: 2)");
        let edited = expand(&text.replace("a: 3", "a: 4"));
        assert!(!Arc::ptr_eq(&graph.catalog.0, &edited.0.catalog.0));
        assert_ne!(output, edited.1);
    }

    #[test]
    fn counts_all_repeated_instances_before_one_shared_error() {
        let mut text = String::from("attrs w0 = [pure]\n");
        for level in 1..=10 {
            writeln!(text, "attrs w{level} = [...w{0}, ...w{0}]", level - 1).unwrap();
        }
        let catalog = versions::validate(&input(&text)).unwrap();
        let source = binding::collect(&catalog).unwrap();
        let checked = graph::preflight((catalog, source)).unwrap();
        let mut probe = Probe::default();
        let failed = instantiate_with(&checked, &mut probe).unwrap_err();
        assert_eq!(failed.issues.len(), 1);
        assert_eq!(written(&failed.issues[0].primary), "...w0");
        assert_eq!(probe.totals, checked.budget);
        assert_eq!(
            (probe.entries, probe.origins, probe.bindings),
            (4083, 2047, 0)
        );
        assert_eq!(probe.totals.catalog, 6130);
        take_starts();
        text.push_str("attrs w11 = [...w10, ...w10]");
        let failed = analyze(input(&text)).result.unwrap_err().language();
        assert_eq!(take_starts(), 0);
        assert_eq!(failed.stage, Stage::Preflight);
        assert_eq!(failed.issues[0].code, "E_POLICY_ROOT_WORK");
    }
}
