//! Transform checked facts without rebinding any author-scope name.
#[cfg(test)]
use super::measure;
use super::{
    Access, Activation, CheckedModel, DeclId, Dependency, Identity, Inspection, Origin, Setting,
};
use crate::candidate::{
    destination::{Data, Source},
    diagnostics::Location,
    failure::{Capture, Declaration, Frame, Producer},
    graph::Index,
    headers::Table,
    identity::{File, Kind, Mark},
    origins::Bound,
    parameters::{Argument, Scalar},
    signatures::Atom,
    substitute::Value,
};
use faro_syntax::syntax::authored::SiteRole;

fn record(a: &Access<'_>, id: &DeclId, role: &'static str, at: Option<&Location>) -> Origin {
    Origin {
        role,
        owner: id.into(),
        site: at.and_then(|l| a.site(l, &id.namespace)),
        spelling: at.and_then(|l| a.spelling(l, &id.namespace)),
    }
}
/// The versioned rule and its actual operand in the owning source.
pub(super) fn generated(a: &Access<'_>, o: &crate::candidate::library::Origin) -> Vec<Origin> {
    let mut invocation = record(a, &o.owner, "generated", Some(&o.invocation.location));
    invocation.spelling = Some(format!("{:?} {}", o.rule, o.version));
    vec![
        invocation,
        record(a, &o.owner, "operand", Some(&o.operand.location)),
    ]
}
fn allowed(a: &Access<'_>, d: &Declaration) -> bool {
    a.full()
        || (!d.audience.is_empty()
            && d.audience
                .iter()
                .all(|rule| a.admits(&d.id.namespace, rule)))
}
fn bindings(a: &Access<'_>, frame: &Frame, rows: &mut Vec<Origin>) {
    let Some((caller, call)) = &frame.parent else {
        return;
    };
    let owner = &frame.scope.site.owner;
    for (formal, supply) in frame.scope.formals.iter().zip(&call.arguments) {
        rows.push(record(a, owner, "formal", Some(&formal.mark)));
        if !matches!(supply.argument, Argument::Default)
            && let Some((site, _)) = &formal.default
        {
            rows.push(record(a, owner, "skipped default", Some(site)));
        }
        let (role, who) = match &supply.argument {
            Argument::Default => ("selected default", owner),
            Argument::Literal(_) => ("explicit", &caller.scope.site.owner),
            Argument::Forward(_) => ("forwarded", &caller.scope.site.owner),
        };
        rows.push(record(a, who, role, Some(&supply.operand)));
    }
}

/// Collect applications from the visible receiver to the first hidden hop.
pub(super) fn path(a: &Access<'_>, leaf: &Frame, restricted: &mut bool) -> Vec<Origin> {
    let mut frames =
        std::iter::successors(Some(leaf), |f| f.parent.as_ref().map(|(p, _)| p.as_ref()))
            .collect::<Vec<_>>();
    frames.reverse();
    let mut rows = vec![];
    for frame in frames {
        if !allowed(a, &frame.scope.owner) {
            *restricted = true;
            return rows;
        }
        if let Some((caller, call)) = &frame.parent {
            if !call
                .route
                .hops
                .iter()
                .chain([&call.route.target])
                .all(|d| allowed(a, d))
            {
                *restricted = true;
                return rows;
            }
            rows.push(record(
                a,
                &caller.scope.site.owner,
                "application",
                Some(&call.written),
            ));
            for hop in &call.route.hops {
                rows.push(record(a, &hop.id, "alias", hop.mark.as_ref()));
                if let Some(header) = &hop.header {
                    rows.push(record(a, &hop.id, "import", Some(header)));
                }
            }
            rows.push(record(
                a,
                &call.route.target.id,
                "definition",
                call.route.target.mark.as_ref(),
            ));
            bindings(a, frame, &mut rows);
        } else {
            rows.push(record(
                a,
                &frame.scope.site.owner,
                "receiver",
                frame.scope.owner.mark.as_ref(),
            ));
        }
    }
    rows
}
/// Project one producer occurrence including its definition-scope references.
pub(super) fn chain(a: &Access<'_>, producer: &Producer, restricted: &mut bool) -> Vec<Origin> {
    let mut blocked = false;
    let mut rows = path(a, &producer.frame, &mut blocked);
    if blocked {
        *restricted = true;
        return rows;
    }
    let id = &producer.frame.scope.site.owner;
    let field = &producer.field;
    rows.push(record(a, id, "field", Some(&field.key)));
    if let Some(v) = &field.value {
        rows.push(record(a, id, "value", Some(v)));
    }
    for r in &field.references {
        if !r.hops.iter().chain([&r.target]).all(|d| allowed(a, d)) {
            *restricted = true;
            continue;
        }
        rows.push(record(a, id, "reference", Some(&r.path)));
        for hop in &r.hops {
            rows.push(record(a, &hop.id, "alias", hop.mark.as_ref()));
        }
        rows.push(record(a, &r.target.id, "resource", r.target.mark.as_ref()));
    }
    rows
}

fn scalar(v: Scalar) -> String {
    match v {
        Scalar::Bool(n) => n.to_string(),
        Scalar::Int(n) => n.to_string(),
    }
}

/// Keep visible operands in semantic order with a single withholding flag.
pub(super) fn operands<'a>(
    a: &Access<'_>,
    table: &Table,
    ids: impl IntoIterator<Item = &'a DeclId>,
    restricted: &mut bool,
) -> Vec<Identity> {
    ids.into_iter()
        .filter_map(|id| {
            if a.visible(table, id) {
                Some(id.into())
            } else {
                *restricted = true;
                None
            }
        })
        .collect()
}

fn value(
    a: &Access<'_>,
    input: &CheckedModel,
    id: &DeclId,
    data: &Data,
    row: &mut Setting,
) -> String {
    let mut resources = vec![];
    let result = match data {
        Data::Scalar(n) => scalar(*n),
        Data::Flag => "true".into(),
        Data::Word(w) => w.clone(),
        Data::Tags(tags) => tags.join(", "),
        Data::Labels(labels) => labels
            .iter()
            .map(|v| {
                let mut path = v.path.segments.join("::");
                for part in &v.fields {
                    path.push('.');
                    path.push_str(part);
                }
                path
            })
            .collect::<Vec<_>>()
            .join(", "),
        Data::Resources(ids) => {
            resources.extend_from_slice(ids);
            "resources".into()
        }
        Data::Atomic(kind, lock) => {
            resources.extend(lock.iter().cloned());
            kind.clone()
        }
        Data::Inputs(keys) => {
            let port = input.lowered.ports.get(id);
            keys.iter()
                .filter_map(|i| port?.params.get(*i).map(|p| p.name.as_str()))
                .collect::<Vec<_>>()
                .join(", ")
        }
        Data::Projection(p) => {
            resources.push(p.root.clone());
            resources.extend_from_slice(&p.fields);
            "projection".into()
        }
        Data::Premises(_) => {
            resources = input.effective.expand(id, Some(data));
            "premises".into()
        }
        Data::Gate(g) => {
            resources.extend_from_slice(&g.premises);
            resources.extend(g.dlq.iter().cloned());
            g.choice.clone()
        }
    };
    row.resources = operands(
        a,
        &input.graph.source.table,
        &resources,
        &mut row.restricted,
    );
    result
}

struct Fields<'a, 'v> {
    input: &'a CheckedModel,
    access: &'v Access<'v>,
    index: Index<'a>,
    capture: Capture<'a>,
}
impl Fields<'_, '_> {
    fn written(&mut self, origin: usize) -> Option<Producer> {
        let expansion = &self.input.lowered.expansion;
        let o = expansion.arena.fields.get(origin)?;
        self.capture.producer(
            &self.index,
            expansion,
            o.frame,
            o.ordinal,
            o.slot.map(|s| s.position),
        )
    }
    fn field(&mut self, id: &DeclId, key: &str, data: &Data, source: Option<&Source>) -> Setting {
        let a = self.access;
        let mut row = Setting {
            owner: id.into(),
            key: key.into(),
            value: String::new(),
            resources: vec![],
            chain: vec![],
            restricted: false,
        };
        row.value = value(a, self.input, id, data, &mut row);
        match source {
            None => row.chain.push(record(a, id, "destination default", None)),
            Some(Source::Written(i)) => {
                if let Some(p) = self.written(*i) {
                    row.chain = chain(a, &p, &mut row.restricted);
                } else {
                    row.restricted = true;
                }
            }
            Some(Source::Generated(o)) => {
                if a.visible(&self.index.source.table, &o.owner) {
                    row.chain = generated(a, o);
                } else {
                    row.restricted = true;
                }
            }
        }
        row
    }
    fn symbolic(&mut self, id: &DeclId, key: &str, origin: usize, bound: Value) -> Option<Setting> {
        let a = self.access;
        let producer = self.written(origin)?;
        let mut restricted = false;
        let chain = chain(a, &producer, &mut restricted);
        let resources = operands(
            a,
            &self.index.source.table,
            producer.field.references.iter().map(|r| &r.target.id),
            &mut restricted,
        );
        let list = &producer.frame.scope.site;
        let fact = self
            .index
            .source
            .fields
            .get(&(list.clone(), producer.field.ordinal));
        let value = match bound {
            Value::Scalar(Bound::Concrete(n)) => scalar(n),
            Value::Scalar(Bound::Symbol(_)) => "parameter".into(),
            _ => fact.and_then(|f| f.values.first()).map_or_else(
                || "setting".into(),
                |(_, atom)| match atom {
                    Atom::Flag => "true".into(),
                    Atom::Scalar(n) => scalar(*n),
                    Atom::Keyword(w) | Atom::Tag(w) => w.clone(),
                    Atom::Resource(..) if key == "atomic" => "lock".into(),
                    _ => "setting".into(),
                },
            ),
        };
        Some(Setting {
            owner: id.into(),
            key: key.into(),
            value,
            resources,
            chain,
            restricted,
        })
    }
}
fn append(out: &mut Inspection, row: Setting) {
    out.restricted |= row.restricted;
    #[cfg(test)]
    measure::stage("setting", out.details.settings.len());
    out.details.settings.push(row);
}
fn activation(a: &Access<'_>, input: &CheckedModel, out: &mut Inspection) {
    let table = &input.graph.source.table;
    for (flow, actor) in &input.facts.actors {
        if !a.selected(flow) || !a.visible(table, flow) {
            continue;
        }
        let mut restricted = false;
        let premises = operands(a, table, &actor.active, &mut restricted);
        let veto = operands(
            a,
            table,
            actor.ledger.negatives.iter().chain(&actor.lifted),
            &mut restricted,
        );
        out.restricted |= restricted;
        if a.visible(table, &actor.target) {
            #[cfg(test)]
            measure::stage("activation", out.details.activation.len());
            out.details.activation.push(Activation {
                actor: flow.into(),
                operation: flow.into(),
                owner: (&actor.target).into(),
                field: "active",
                used: "ledger".into(),
                active: true,
                premises,
                missing: vec![],
                veto,
                restricted,
            });
        } else {
            out.restricted = true;
        }
        for d in &actor.decisions {
            if !a.visible(table, &d.owner) || !a.visible(table, &d.operation) {
                out.restricted = true;
                continue;
            }
            let mut hidden = false;
            let premises = operands(
                a,
                table,
                d.request.iter().flat_map(|g| &g.premises),
                &mut hidden,
            );
            let missing = operands(a, table, &d.missing, &mut hidden);
            let veto = operands(a, table, &d.veto, &mut hidden);
            out.restricted |= hidden;
            #[cfg(test)]
            measure::stage("activation", out.details.activation.len());
            out.details.activation.push(Activation {
                actor: flow.into(),
                operation: (&d.operation).into(),
                owner: (&d.owner).into(),
                field: d.field,
                used: d.used.clone(),
                active: d.active(),
                premises,
                missing,
                veto,
                restricted: hidden,
            });
        }
    }
}
fn dependencies(a: &Access<'_>, input: &CheckedModel, index: &Index<'_>, out: &mut Inspection) {
    let facts = super::column_values::indexed(input, index);
    let projection = super::column_values::Projection::from(facts);
    let source = &input.graph.source;
    let table = &source.table;
    let selection = super::column_values::Selection::new(&projection, table, a);
    let mut add = |kind, consumer: &DeclId, target: &DeclId, hops: &[DeclId], mark: &Mark| {
        #[cfg(test)]
        measure::dependency(kind, consumer);
        macro_rules! test {
            ($name:literal,$id:expr,$value:expr) => {{
                let yes = $value;
                #[cfg(test)]
                measure::access_check("o", concat!("test.", $name), $id, yes);
                yes
            }};
        }
        if !test!("selected", consumer, a.selected(consumer))
            || !test!("visible", consumer, a.visible(table, consumer))
        {
            return;
        }
        if !test!("visible", target, a.visible(table, target))
            || hops
                .iter()
                .any(|id| !test!("visible", id, a.visible(table, id)))
        {
            out.restricted = true;
            return;
        }
        let site = a.site(&mark.location, &mark.ns);
        #[cfg(test)]
        {
            measure::projected_site(site.is_some());
            measure::stage("dependency", out.details.dependencies.len());
        }
        out.details.dependencies.push(Dependency {
            kind,
            consumer: consumer.into(),
            target: target.into(),
            route: hops.iter().map(Into::into).collect(),
            site,
        });
    };
    for (id, r) in &source.references {
        if selection.suppresses(id) {
            continue;
        }
        if let Some(route) = r.lookup.settled() {
            add("reference", &id.author, &route.target, &route.hops, &r.mark);
        }
    }
    for (alias, header) in &table.headers {
        if let Some(target) = table.imports.get(alias) {
            add("import", alias, target, &[], &header.reference);
        }
        if let Some(r) = table
            .uses
            .get(alias)
            .and_then(super::super::routes::Lookup::settled)
        {
            add("use", alias, &r.target, &r.hops, &header.reference);
        }
    }
    // Graph edges identify endpoints and one witness, not all the
    // resolution and producer hops that authorized the operation. Only
    // reconstruct author-bound references in a narrowed traversal.
    let full = a.full();
    #[cfg(test)]
    measure::check("o", "test.full", full);
    if !full {
        selection.append(out);
        return;
    }
    let edges = &input.facts.edges;
    for (kind, graph) in [
        ("import edge", &edges.imports),
        ("component", &edges.components),
        ("foreign key", &edges.foreign),
        ("lock order", &edges.locks),
    ] {
        for (from, targets) in graph {
            for edge in targets {
                add(kind, from, &edge.to, &[], &edge.evidence);
            }
        }
    }
    selection.append(out);
}

/// Project declarations, settings, dependencies and activated behavior.
pub(super) fn project(a: &Access<'_>, input: &CheckedModel, out: &mut Inspection) {
    let table = &input.graph.source.table;
    if a.full() {
        let totals = &input.graph.budget;
        #[cfg(test)]
        measure::stage("expansion", 0);
        out.details.expansion = Some((
            totals.catalog,
            totals
                .roots
                .values()
                .map(|s| s.depth)
                .max()
                .unwrap_or_default(),
        ));
    }
    let files = File::all(&input.graph.catalog);
    let mut fields = Fields {
        access: a,
        input,
        index: Index::new(&input.graph.source, &files),
        capture: Capture::default(),
    };
    for (id, d) in &table.declarations {
        if id.kind() == Kind::Namespace || !a.selected(id) || !a.visible(table, id) {
            continue;
        }
        #[cfg(test)]
        measure::stage("declaration", out.details.declarations.len());
        out.details
            .declarations
            .push(record(a, id, "declaration", Some(&d.mark.location)));
    }
    for (id, (description, rationale)) in &table.premises {
        if a.selected(id) && a.visible(table, id) {
            #[cfg(test)]
            if a.operational()
                && !table
                    .mark(id)
                    .is_some_and(|mark| a.file(&mark.ns, &mark.location.path))
            {
                out.restricted = true;
                continue;
            }
            #[cfg(test)]
            measure::stage("premise", out.details.premises.len());
            out.details.premises.push(super::Premise {
                owner: id.into(),
                description: description.clone(),
                rationale: rationale.clone(),
            });
        }
    }
    for (id, values) in &input.effective.fields {
        if !a.selected(id) || !a.visible(table, id) {
            continue;
        }
        for (key, data) in &values.values {
            append(out, fields.field(id, key, data, values.producers.get(key)));
        }
    }
    for (site, settings) in &input.lowered.sites {
        if site.role == SiteRole::Concurrency
            || !a.selected(&site.owner)
            || !a.visible(table, &site.owner)
            || input
                .lowered
                .brackets
                .get(&site.owner)
                .is_some_and(|&i| input.lowered.sites.get(i).is_some_and(|(s, _)| s == site))
        {
            continue;
        }
        for field in &settings.ordered {
            append(
                out,
                fields.field(&site.owner, field.key, &field.data, Some(&field.source)),
            );
        }
    }
    for (site, target) in &input.lowered.expansion.targets {
        if site.role != SiteRole::Definition
            || !a.selected(&site.owner)
            || !a.visible(table, &site.owner)
        {
            continue;
        }
        for (key, index) in &target.by_key {
            if let Some(c) = target.ordered.get(*index)
                && let Some(row) = fields.symbolic(&site.owner, key, c.origin, c.value)
            {
                append(out, row);
            }
        }
    }
    activation(a, input, out);
    dependencies(a, input, &fields.index, out);
}
