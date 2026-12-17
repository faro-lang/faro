//! Receiver validation on one complete expansion. The graph owns all syntax,
//! routes and source positions. Only destination-dependent facts are added.
use super::{
    Stage, calls, consent,
    diagnostics::{Destination, Diagnostics, Issue, Remedy},
    failure::{Capture, Failure, Producer},
    graph::{CheckedGraph, Index},
    identity::{DeclId, File, Mark, SiteId},
    library,
    origins::{Bound, OriginId},
    parameters::Scalar,
    products, projections, properties, receivers,
    signatures::{Atom, Check, Contextual, FIELDS, Field, Purpose, Shape},
    substitute::{Contribution, Contributions, Value},
};
use faro_syntax::syntax::{
    ast::{AttrVal, Expr, FieldPath},
    authored::{Role, Setting, SiteRole},
};
use std::collections::{BTreeMap, BTreeSet};

/// Original expanded lists and final, typed receiver inputs for this revision.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Lowered {
    /// Includes symbolic roots, applications and immediate suppliers.
    pub expansion: Contributions,
    /// Concrete settings in canonical receiver order.
    pub sites: Vec<(SiteId, Settings)>,
    /// Brackets keyed by their structural declaration.
    pub brackets: BTreeMap<DeclId, usize>,
    /// Exact single-column keys from checked flags or a table constraint.
    pub primary: BTreeMap<DeclId, DeclId>,
    /// Checked generated members and internal links.
    pub products: BTreeMap<DeclId, products::Product>,
    /// Final port signatures with generated contributions in decorator order.
    pub ports: BTreeMap<DeclId, library::Port>,
    /// Lease lowering keyed by machine.
    pub leases: BTreeMap<DeclId, library::Lease>,
    /// Standard invariant and precondition predicates.
    pub predicates: Vec<properties::Predicate>,
    /// Calls in execution-source order within each flow.
    pub calls: Vec<calls::Call>,
}

/// Ordered receiver input, including a deliberate empty list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Data {
    Scalar(Scalar),
    Flag,
    Word(String),
    Tags(Vec<String>),
    Labels(Vec<FieldPath>),
    Resources(Vec<DeclId>),
    Atomic(String, Option<DeclId>),
    Inputs(Vec<usize>),
    Projection(projections::Projection),
    Premises(Vec<Option<DeclId>>),
    Gate(consent::Gate),
}

/// Producer of a checked field or generated effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Source {
    Written(OriginId),
    Generated(Box<library::Origin>),
}

/// One selected signature and its exact contributor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Input {
    /// Static field name.
    pub key: &'static str,
    /// Typed data before implicit defaults.
    pub data: Data,
    /// Pointer into the shared origin graph or a checked invocation.
    pub source: Source,
    /// Original written operands for ordered conflict checks.
    pub operands: Vec<Mark>,
}

/// Concrete settings in application order.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Settings {
    /// Producers in written then generated order.
    pub ordered: Vec<Input>,
    /// Direct field positions.
    pub by_key: BTreeMap<&'static str, usize>,
}
impl Settings {
    /// Find a single unambiguous producer.
    pub fn field(&self, key: &str) -> Option<&Input> {
        self.ordered.get(*self.by_key.get(key)?)
    }
    /// Return the checked value, preserving absence.
    pub fn get(&self, key: &str) -> Option<&Data> {
        Some(&self.field(key)?.data)
    }
    /// Append to a checked, unique slot.
    pub fn push(&mut self, input: Input) {
        self.by_key.insert(input.key, self.ordered.len());
        self.ordered.push(input);
    }
}

/// Read-only index of resolved syntax by original byte occurrence.
pub(super) struct Context<'a> {
    /// Graph and original documents.
    pub index: Index<'a>,
    /// Expanded definitions and applications.
    pub expansion: &'a Contributions,
    /// Settled references in file order. No lookup by consumer spelling.
    pub refs: BTreeMap<(&'a [String], usize), &'a DeclId>,
    /// Typed declarations, including absent bracket owners.
    pub declarations: receivers::Declarations<'a>,
    /// Diagnostic-only capture of selected paths.
    pub capture: Capture<'a>,
    /// Invalid operands suppress only checks which depend on them.
    invalid: BTreeSet<(&'a DeclId, &'static str)>,
    /// Independent errors on this revision.
    pub errors: Vec<Issue>,
}

impl<'a> Context<'a> {
    /// Distinguish invalid inputs from unwritten fields.
    pub fn invalid(&self, id: &DeclId, key: &str) -> bool {
        self.invalid.contains(&(id, key))
    }
    /// An implicit field or prerequisite failed before producing its value.
    pub fn invalidate(&mut self, id: &'a DeclId, key: &'static str) {
        self.invalid.insert((id, key));
    }
    /// Find the resolved identity of the written reference at a site.
    pub fn reference(&self, at: &Mark) -> Option<&'a DeclId> {
        self.refs
            .get(&(at.ns.as_slice(), at.location.span.start))
            .copied()
    }
    /// Collect settled references within the indicated original operand.
    pub fn within<'b>(&'b self, at: &'b Mark) -> impl Iterator<Item = &'a DeclId> + 'b {
        let span = at.location.span;
        self.refs
            .range((at.ns.as_slice(), span.start)..(at.ns.as_slice(), span.end))
            .map(|(_, id)| *id)
    }
    /// Report a failure on an authored declaration or hook.
    pub fn error(
        &mut self,
        at: &Mark,
        code: &'static str,
        related: impl IntoIterator<Item = Mark>,
    ) {
        let mut issue = at.error(code, "checked destination", related);
        issue.stage = Stage::Destination;
        self.errors.push(issue);
    }

    /// Retain the selected domain independently of the primary source spelling.
    pub fn describe(&mut self, owner: &DeclId, receiver: &str, key: &str) {
        if let Some(issue) = self.errors.last_mut() {
            issue.remedy = Remedy::Destination(Box::new(Destination {
                owner: owner.clone(),
                field: key.into(),
                domain: match (receiver, key) {
                    ("parameter", _) => Some(Shape::TypeExpr),
                    ("port", "env_err") => Some(Shape::Tags),
                    _ => signature(receiver, key).map(|row| row.shape),
                },
            }));
        }
    }

    /// Keep every producer involved in a cross-field disagreement, including
    /// the expansions behind the other operands of a directly written gate.
    pub fn supplier(&mut self, input: &Input) {
        match &input.source {
            Source::Generated(origin) => {
                if let Some(issue) = self.errors.last_mut() {
                    issue.related.push(origin.invocation.location.clone());
                    issue.generated = Some(origin.clone());
                }
            }
            Source::Written(id) => {
                if let Some(producer) = self.producer(*id)
                    && let Some(issue) = self.errors.last_mut()
                {
                    issue.related.extend(producer.path());
                    issue.related.extend(producer.field.value.clone());
                    issue.suppliers.push(producer);
                }
            }
        }
    }

    fn producer(&mut self, origin: OriginId) -> Option<Producer> {
        let o = self.expansion.arena.fields.get(origin)?;
        self.capture.producer(
            &self.index,
            self.expansion,
            o.frame,
            o.ordinal,
            o.slot.map(|s| s.position),
        )
    }

    /// Add the first written producer in a cross-field conflict.
    pub fn attach_first(&mut self, source: &Source) {
        match source {
            Source::Generated(first) => {
                if let Some(issue) = self.errors.last_mut() {
                    issue.related.extend([
                        first.operand.location.clone(),
                        first.invocation.location.clone(),
                    ]);
                    issue.first_generated = Some(first.clone());
                }
            }
            Source::Written(id) => {
                if let Some(first) = self.producer(*id)
                    && let Some(issue) = self.errors.last_mut()
                {
                    issue.related.extend(first.path());
                    issue.related.extend(first.field.value.clone());
                    let failure = if let Some(Failure::Output(later)) = issue.expansion.as_deref() {
                        Failure::Collision {
                            first,
                            later: later.clone(),
                        }
                    } else {
                        Failure::Output(first)
                    };
                    issue.expansion = Some(Box::new(failure));
                }
            }
        }
    }
    /// Retain the field of a generated port effect, whose operand can
    /// simultaneously supply other effects.
    pub fn reject_effect(
        &mut self,
        input: &Input,
        at: &Mark,
        code: &'static str,
        related: impl IntoIterator<Item = Mark>,
    ) {
        self.reject(&input.source, at, code, related);
        if let Source::Generated(origin) = &input.source {
            self.describe(&origin.owner, "port", input.key);
        }
    }

    /// Follow the occurrence through each spread and immediate supplier.
    pub fn reject(
        &mut self,
        source: &Source,
        at: &Mark,
        code: &'static str,
        related: impl IntoIterator<Item = Mark>,
    ) {
        match source {
            Source::Generated(origin) => {
                self.error(
                    at,
                    code,
                    std::iter::once(origin.invocation.clone()).chain(related),
                );
                if let Some(issue) = self.errors.last_mut() {
                    issue.generated = Some(origin.clone());
                }
            }
            Source::Written(id) => {
                let Some(producer) = self.producer(*id) else {
                    self.error(at, code, related);
                    return;
                };
                let mut frame = &producer.frame;
                let mut position = producer.position;
                let mut chain = Vec::new();
                let mut primary = at.clone();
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
                let mut issue = primary.error(code, "receiver signature", []);
                issue.stage = Stage::Destination;
                chain.extend([at.location.clone(), producer.field.key.clone()]);
                chain.extend(producer.field.value.clone());
                chain.extend(frame.scope.owner.mark.clone());
                chain.extend(related.into_iter().map(|m| m.location));
                let mut seen = BTreeSet::new();
                for m in chain {
                    if m != primary.location
                        && seen.insert((m.path.clone(), m.span.start, m.span.end))
                    {
                        issue.related.push(m);
                    }
                }
                let receiver = self.declarations.receiver(&self.index, &frame.scope.site);
                issue.remedy = Remedy::Destination(Box::new(Destination {
                    owner: frame.scope.site.owner.clone(),
                    field: producer.field.name.clone(),
                    domain: signature(receiver, &producer.field.name).map(|r| r.shape),
                }));
                issue.expansion = Some(Box::new(Failure::Output(producer)));
                self.errors.push(issue);
            }
        }
    }

    /// Exact declaration site for a checked resource.
    pub fn mark(&self, id: &DeclId) -> Option<Mark> {
        self.index.source.table.mark(id)
    }
}

/// Original operand attached to an application.
pub(super) struct Written<'a> {
    /// Source occurrence, containing exact document, node, key and container.
    pub check: Check<'a>,
    /// Substituted scalar or original classification.
    pub value: Value,
    /// Selected signature.
    pub row: &'static Field,
    /// Concrete target.
    pub site: &'a SiteId,
}
impl Written<'_> {
    /// Narrowest original value site, or key if a flag.
    pub fn at(&self) -> Mark {
        let c = &self.check;
        c.file.node(c.file.child(c.node, Role::Value))
    }
}

/// Check all destinations before publishing any signatures or generated members.
///
/// # Errors
/// Returns diagnostics alone if any target, hook or dependent call fails.
pub(super) fn validate_targets(
    graph: &CheckedGraph,
    expansion: Contributions,
) -> Result<Lowered, Diagnostics> {
    let files = File::all(&graph.catalog);
    let index = Index::new(&graph.source, &files);
    let refs = graph
        .source
        .references
        .iter()
        .filter_map(|(id, r)| {
            Some((
                (id.author.namespace.as_slice(), id.offset),
                &r.lookup.settled()?.target,
            ))
        })
        .collect();
    let mut ctx = Context {
        declarations: receivers::Declarations::new(&index),
        index,
        refs,
        expansion: &expansion,
        capture: Capture::default(),
        invalid: BTreeSet::new(),
        errors: vec![],
    };
    let mut sites = vec![];
    let mut brackets = BTreeMap::new();
    let mut roots = expansion
        .targets
        .iter()
        .filter(|(site, _)| site.role != SiteRole::Definition)
        .collect::<Vec<_>>();
    roots.sort_by_cached_key(|(site, _)| super::budget::root_key(site));
    for (site, target) in roots {
        let receiver = ctx.declarations.receiver(&ctx.index, site);
        let mut settings = Settings::default();
        for contribution in &target.ordered {
            if let Some(input) = ctx.input(site, receiver, contribution) {
                settings.push(input);
            }
        }
        if site.role == SiteRole::Retry
            && !target.by_key.contains_key("on")
            && let Some(mark) = ctx.index.source.sites.get(site)
        {
            let clause =
                if let Some((file, _)) = ctx.index.input(site)
                    && let Some((_, s)) = ctx.index.source.inputs.get(site)
                    && let Some(list) = file.doc.source.sites.get(*s)
                    && let Some(token) =
                        file.doc.source.nodes.get(list.node.0).and_then(|n| {
                            file.doc.source.tokens.get(n.tokens.start.saturating_sub(1))
                        })
                    && token.text == "retry"
                {
                    file.mark(token.span)
                } else {
                    mark.clone()
                };
            ctx.error(&clause, "E_ATTR_REQUIRED", ctx.mark(&site.owner));
            ctx.describe(&site.owner, receiver, "on");
        }
        if site.role == SiteRole::Bracket && ctx.declarations.is_direct(site) {
            brackets.insert(site.owner.clone(), sites.len());
        }
        sites.push((site.clone(), settings));
    }
    let inputs = receivers::Inputs {
        sites: &sites,
        brackets: &brackets,
    };
    receivers::validate(&mut ctx, &inputs);
    let products = products::construct(&mut ctx, &inputs);
    let ports = library::ports(&mut ctx, &inputs);
    let leases = library::leases(&mut ctx, &inputs, &ports);
    receivers::dispatch(&mut ctx, &inputs, &products, &leases);
    let predicates = properties::lower(&mut ctx, &inputs, &products, &leases);
    let calls = calls::bind(&mut ctx, &products, &ports);
    if !ctx.errors.is_empty() {
        return Err(Diagnostics::new(Stage::Destination, ctx.errors));
    }
    let primary = ctx.declarations.primary;
    Ok(Lowered {
        expansion,
        sites,
        brackets,
        primary,
        products,
        ports,
        leases,
        predicates,
        calls,
    })
}

impl<'a> Context<'a> {
    fn input(
        &mut self,
        site: &'a SiteId,
        receiver: &'static str,
        item: &Contribution,
    ) -> Option<Input> {
        let arena = &self.expansion.arena;
        let origin = arena.fields.get(item.origin)?;
        let frame = arena.frames.get(origin.frame)?;
        let body = arena.sites.get(frame.site)?;
        let (file, items) = self.index.input(body)?;
        let (node, key, value) = match items.get(origin.ordinal)? {
            Setting::Named { node, key, value } => (*node, key.as_str(), Some(value)),
            Setting::Flag { node, name } => (*node, name.as_str(), None),
            Setting::Spread { .. } => return None,
        };
        let source = Source::Written(item.origin);
        let check = Check {
            file,
            owner: &body.owner,
            parameters: &[],
            node,
            key,
            value,
        };
        let row = signature(receiver, key);
        let Some(row) = row else {
            self.reject(&source, &file.key(node), placement(key), []);
            return None;
        };
        if matches!(key, "per" | "dedup_key")
            && self.declarations.malformed_payload.contains(&site.owner)
            && matches!(value,Some(AttrVal::Expr(Expr::FieldPath(p))) if p.path.segments==["payload"])
        {
            return None;
        }
        let w = Written {
            check,
            row,
            value: item.value,
            site,
        };
        let result = match row.shape {
            Shape::Unknown => Err(("E_UNKNOWN_ATTR", file.key(node))),
            Shape::Retired => Err(("E_RETIRED_FIELD", file.key(node))),
            Shape::Premises | Shape::Consent => consent::direct(self, &w),
            Shape::Words(_)
                if !row.gates.is_empty()
                    && matches!(value, Some(AttrVal::Expr(Expr::Call { .. }))) =>
            {
                consent::direct(self, &w)
            }
            _ => self.ordinary(&w, body, origin.ordinal),
        };
        match result {
            Ok((data, operands)) => Some(Input {
                key: row.key,
                data,
                source,
                operands,
            }),
            Err((code, mark)) => {
                self.invalid.insert((&site.owner, row.key));
                let related = self.declarations.context_marks(self, site, key);
                self.reject(&source, &mark, code, related);
                None
            }
        }
    }

    fn ordinary(&self, w: &Written<'_>, body: &SiteId, ordinal: usize) -> Validation {
        let row = w.row;
        let at = w.at();
        if let Value::Scalar(Bound::Concrete(s)) = w.value {
            if let (Shape::Scalar(super::parameters::Domain::Int(lo, hi)), Scalar::Int(n)) =
                (row.shape, s)
                && !(lo..=hi).contains(&n)
            {
                return Err(("E_ATTR_RANGE", at));
            }
            return Ok((Data::Scalar(s), vec![at]));
        }
        let local;
        let atoms = if let Some(fact) = self.index.source.fields.get(&(body.clone(), ordinal))
            && fact.receivers.iter().any(|r| r.0 == row.receiver)
        {
            &fact.values
        } else {
            if w.check
                .value
                .and_then(crate::expand::patterns::attr_val_simple_word)
                .is_some_and(|s| row.gates.contains(&s))
            {
                return Err(("E_GATE_REQUIRED", at));
            }
            local = w.check.validate(row).map_err(|(code, m)| {
                if row.shape == Shape::Grouping
                    && matches!(w.check.value, Some(AttrVal::Expr(Expr::FieldPath(_))))
                {
                    ("E_INVALID_PER_PATH", m)
                } else {
                    (code, m)
                }
            })?;
            &local
        };
        self.typed(w, atoms)
    }

    fn typed(&self, w: &Written<'_>, atoms: &[(Mark, Atom)]) -> Validation {
        let at = w.at();
        let row = w.row;
        let bad = || ("E_ATTR_TYPE", at.clone());
        let refs = || {
            atoms
                .iter()
                .filter(|(_, a)| matches!(a, Atom::Resource(..)))
                .map(|(m, _)| self.reference(m).cloned().ok_or_else(bad))
                .collect::<Result<Vec<_>, _>>()
        };
        let data = match row.shape {
            Shape::Inputs => {
                let keys = atoms.iter().map(|(m, a)| match a {
                    Atom::Context(Contextual::InputKey, p) => Ok((m, p)),
                    _ => Err(bad()),
                });
                let slots = self.declarations.keys(&w.site.owner, keys, "E_ATTR_TYPE")?;
                return Ok((Data::Inputs(slots), vec![at]));
            }
            Shape::Tags | Shape::Tag => Data::Tags(
                atoms
                    .iter()
                    .map(|(_, a)| {
                        if let Atom::Tag(t) = a {
                            Ok(t.clone())
                        } else {
                            Err(bad())
                        }
                    })
                    .collect::<Result<_, _>>()?,
            ),
            Shape::Labels => Data::Labels(
                atoms
                    .iter()
                    .map(|(_, a)| {
                        if let Atom::Label(t) = a {
                            Ok(t.clone())
                        } else {
                            Err(bad())
                        }
                    })
                    .collect::<Result<_, _>>()?,
            ),
            Shape::Resource(_) | Shape::Resources(_) => Data::Resources(refs()?),
            _ => match atoms.first().ok_or_else(bad)? {
                (_, Atom::Flag) => Data::Flag,
                (_, Atom::Scalar(s)) => Data::Scalar(*s),
                (_, Atom::Keyword(word)) if row.shape == Shape::Atomic => {
                    Data::Atomic(word.clone(), refs()?.pop())
                }
                (_, Atom::Keyword(word)) => Data::Word(word.clone()),
                (m, Atom::Resource(..)) => {
                    Data::Resources(vec![self.reference(m).ok_or_else(bad)?.clone()])
                }
                (m, Atom::Context(context, path)) => Data::Projection(
                    self.declarations
                        .project(self, w.site, *context, path)
                        .ok_or_else(|| {
                            (
                                if row.key == "per" {
                                    "E_INVALID_PER_PATH"
                                } else {
                                    "E_INVALID_PROJECTION"
                                },
                                m.clone(),
                            )
                        })?,
                ),
                _ => return Err(bad()),
            },
        };
        Ok((data, atoms.iter().map(|(m, _)| m.clone()).collect()))
    }
}

/// One checked setting or a source-local failure.
pub(super) type Validation = Result<(Data, Vec<Mark>), (&'static str, Mark)>;

fn signature(receiver: &str, key: &str) -> Option<&'static Field> {
    let lookup = |target: &str| {
        FIELDS.iter().find(|r| {
            r.receiver == target
                && r.key == key
                && !matches!(r.purpose, Purpose::Body | Purpose::Invocation)
        })
    };
    lookup(receiver).or_else(|| match receiver {
        "lease" => lookup("machine"),
        "fk column" => lookup("column"),
        _ => None,
    })
}
fn placement(key: &str) -> &'static str {
    if FIELDS
        .iter()
        .any(|r| r.key == key && r.shape == Shape::Consent)
    {
        "E_GATE_INVALID"
    } else if FIELDS
        .iter()
        .any(|r| r.key == key && r.shape != Shape::Unknown)
    {
        "E_ATTR_TARGET"
    } else {
        "E_UNKNOWN_ATTR"
    }
}
