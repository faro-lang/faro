//! Reconstruct the expected ordered observations from captured producer
//! frames and semantic operands, without calling the projection routines.
use super::*;
use diagnostics::Location;
use failure::{Declaration, Failure, Frame, Producer};
use parameters::Argument;
fn point(l: &Location) -> Site {
    Site {
        path: l.path.to_string(),
        start: l.span.start,
        end: l.span.end,
        utf16: l.utf16,
    }
}
fn origin(full: bool, role: &'static str, owner: &DeclId, location: Option<&Location>) -> Origin {
    let at = location.filter(|_| full);
    Origin {
        role,
        owner: owner.into(),
        site: at.map(point),
        spelling: at.map(|l| {
            let text = &l.revision.files[l.path.as_ref()].text;
            text[l.span.start..l.span.end].to_owned()
        }),
    }
}
fn generated(o: &library::Origin, full: bool) -> Vec<Origin> {
    let mut first = origin(full, "generated", &o.owner, Some(&o.invocation.location));
    first.spelling = Some(format!("{:?} {}", o.rule, o.version));
    vec![
        first,
        origin(full, "operand", &o.owner, Some(&o.operand.location)),
    ]
}
fn visible(d: &Declaration) -> bool {
    !d.audience.is_empty() && d.audience.iter().all(super::exported)
}
// A parent failure blocks every more distant hop. Definition and operand
// occurrences differ even when their owners happen to be the same.
fn frames(frame: &Frame, full: bool, expected: &mut Vec<Origin>) -> bool {
    let owner = &frame.scope.site.owner;
    let Some((parent, edge)) = &frame.parent else {
        if !full && !visible(&frame.scope.owner) {
            return false;
        }
        expected.push(origin(
            full,
            "receiver",
            owner,
            frame.scope.owner.mark.as_ref(),
        ));
        return true;
    };
    if !frames(parent, full, expected) {
        return false;
    }
    if !full
        && (!visible(&frame.scope.owner)
            || !visible(&edge.route.target)
            || edge.route.hops.iter().any(|d| !visible(d)))
    {
        return false;
    }
    let caller = &parent.scope.site.owner;
    expected.push(origin(full, "application", caller, Some(&edge.written)));
    for hop in &edge.route.hops {
        expected.push(origin(full, "alias", &hop.id, hop.mark.as_ref()));
        if let Some(at) = &hop.header {
            expected.push(origin(full, "import", &hop.id, Some(at)));
        }
    }
    expected.push(origin(
        full,
        "definition",
        &edge.route.target.id,
        edge.route.target.mark.as_ref(),
    ));
    assert_eq!(frame.scope.formals.len(), edge.arguments.len());
    for (formal, actual) in frame.scope.formals.iter().zip(&edge.arguments) {
        expected.push(origin(full, "formal", owner, Some(&formal.mark)));
        if let Some((skipped, _)) = &formal.default
            && !matches!(actual.argument, Argument::Default)
        {
            expected.push(origin(full, "skipped default", owner, Some(skipped)));
        }
        let (role, who) = match actual.argument {
            Argument::Default => ("selected default", owner),
            Argument::Literal(_) => ("explicit", caller),
            Argument::Forward(_) => ("forwarded", caller),
        };
        expected.push(origin(full, role, who, Some(&actual.operand)));
    }
    true
}
fn written(p: &Producer, full: bool) -> (Vec<Origin>, bool) {
    let mut rows = vec![];
    if !frames(&p.frame, full, &mut rows) {
        return (rows, true);
    }
    let id = &p.frame.scope.site.owner;
    rows.push(origin(full, "field", id, Some(&p.field.key)));
    if let Some(v) = &p.field.value {
        rows.push(origin(full, "value", id, Some(v)));
    }
    let mut restricted = false;
    for r in &p.field.references {
        if !full && (!visible(&r.target) || r.hops.iter().any(|d| !visible(d))) {
            restricted = true;
            continue;
        }
        rows.push(origin(full, "reference", id, Some(&r.path)));
        rows.extend(
            r.hops
                .iter()
                .map(|d| origin(full, "alias", &d.id, d.mark.as_ref())),
        );
        rows.push(origin(
            full,
            "resource",
            &r.target.id,
            r.target.mark.as_ref(),
        ));
    }
    (rows, restricted)
}
pub(super) fn diagnostic(issue: &diagnostics::Issue, d: &Diagnostic) {
    let mut expected = vec![];
    if let Some(g) = &issue.first_generated {
        expected.push(generated(g, true));
    }
    let mut operands = Vec::new();
    match issue.expansion.as_deref() {
        Some(Failure::Collision { first, later }) => operands.extend([first, later]),
        Some(Failure::Output(p)) => operands.push(p),
        _ => {}
    }
    expected.extend(
        operands
            .into_iter()
            .chain(&issue.suppliers)
            .map(|p| written(p, true).0),
    );
    if let Some(g) = &issue.generated {
        expected.push(generated(g, true));
    }
    if let Some(Failure::Binding { frame, .. }) = issue.expansion.as_deref() {
        let mut path = vec![];
        assert!(frames(frame, true, &mut path));
        expected.push(path);
    }
    for route in &issue.routes {
        expected.push(
            route
                .hops
                .iter()
                .chain([&route.target])
                .map(|id| origin(true, "candidate", id, None))
                .collect(),
        );
    }
    assert_eq!(d.producers, expected, "{}", issue.code);
}
fn scalar(n: parameters::Scalar) -> String {
    match n {
        parameters::Scalar::Int(v) => v.to_string(),
        parameters::Scalar::Bool(v) => v.to_string(),
    }
}

fn expected_value(
    m: &CheckedModel,
    id: &DeclId,
    data: &destination::Data,
) -> (String, Vec<DeclId>) {
    use destination::Data;
    let text = match data {
        Data::Word(word) => word.clone(),
        Data::Flag => "true".into(),
        Data::Scalar(n) => scalar(*n),
        Data::Tags(tags) => tags.join(", "),
        Data::Atomic(kind, lock) => return (kind.clone(), lock.iter().cloned().collect()),
        Data::Resources(ids) => return ("resources".into(), ids.to_vec()),
        Data::Labels(labels) => labels
            .iter()
            .map(|l| {
                std::iter::once(l.path.segments.join("::"))
                    .chain(l.fields.iter().cloned())
                    .collect::<Vec<_>>()
                    .join(".")
            })
            .collect::<Vec<_>>()
            .join(", "),
        Data::Inputs(indices) => indices
            .iter()
            .map(|i| m.lowered.ports[id].params[*i].name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        Data::Projection(p) => {
            return (
                "projection".into(),
                std::iter::once(&p.root).chain(&p.fields).cloned().collect(),
            );
        }
        Data::Premises(_) => return ("premises".into(), m.effective.expand(id, Some(data))),
        Data::Gate(g) => {
            return (
                g.choice.clone(),
                g.premises.iter().chain(&g.dlq).cloned().collect(),
            );
        }
    };
    (text, vec![])
}

fn symbolic(
    m: &CheckedModel,
    p: &Producer,
    key: &str,
    bound: substitute::Value,
) -> (String, Vec<DeclId>) {
    use origins::Bound;
    use signatures::Atom;
    use substitute::Value;
    let refs = p
        .field
        .references
        .iter()
        .map(|r| r.target.id.clone())
        .collect();
    let atom = m
        .graph
        .source
        .fields
        .get(&(p.frame.scope.site.clone(), p.field.ordinal))
        .and_then(|f| f.values.first())
        .map(|(_, a)| a);
    let value = match (bound, atom) {
        (Value::Scalar(Bound::Concrete(n)), _) => scalar(n),
        (Value::Scalar(Bound::Symbol(_)), _) => "parameter".into(),
        (_, Some(Atom::Scalar(n))) => scalar(*n),
        (_, Some(Atom::Flag)) => "true".into(),
        (_, Some(Atom::Keyword(w) | Atom::Tag(w))) => w.clone(),
        (_, Some(Atom::Resource(..))) if key == "atomic" => "lock".into(),
        _ => "setting".into(),
    };
    (value, refs)
}

pub(super) fn settings(m: &CheckedModel, v: &Inspection, show: &impl Fn(&DeclId) -> bool) {
    use destination::Source;
    use faro_syntax::syntax::authored::SiteRole;
    let full = v.scope == Scope::Full;
    let files = identity::File::all(&m.graph.catalog);
    let index = graph::Index::new(&m.graph.source, &files);
    let mut capture = failure::Capture::default();
    let expansion = &m.lowered.expansion;
    let mut rows = v.details.settings.iter();
    let mut check = |id: &DeclId,
                     key: &str,
                     source: Option<&Source>,
                     data: Result<&destination::Data, substitute::Value>| {
        if !show(id) {
            return;
        }
        let row = rows.next().unwrap();
        assert_eq!((&row.owner, row.key.as_str()), (&Identity::from(id), key));
        let mut expected = data.ok().map(|d| expected_value(m, id, d));
        let (chain, hidden) = match source {
            None => (vec![origin(full, "destination default", id, None)], false),
            Some(Source::Generated(o)) if show(&o.owner) => (generated(o, full), false),
            Some(Source::Generated(_)) => (vec![], true),
            Some(Source::Written(i)) => {
                let at = &expansion.arena.fields[*i];
                let producer = capture
                    .producer(
                        &index,
                        expansion,
                        at.frame,
                        at.ordinal,
                        at.slot.map(|s| s.position),
                    )
                    .unwrap();
                if let Err(bound) = data {
                    expected = Some(symbolic(m, &producer, key, bound));
                }
                written(&producer, full)
            }
        };
        assert_eq!(row.chain, chain, "{key}");
        let (value, refs) = expected.unwrap();
        assert_eq!(row.value, value);
        assert!(
            row.resources
                .iter()
                .cloned()
                .eq(refs.iter().filter(|r| show(r)).map(Identity::from))
        );
        assert_eq!(row.restricted, hidden || refs.iter().any(|r| !show(r)));
        if row.restricted {
            assert!(row.restricted && v.restricted);
        }
    };
    for (id, fields) in &m.effective.fields {
        for (key, data) in &fields.values {
            check(id, key, fields.producers.get(key), Ok(data));
        }
    }
    for (i, (at, fields)) in m.lowered.sites.iter().enumerate() {
        if at.role == SiteRole::Concurrency || m.lowered.brackets.get(&at.owner) == Some(&i) {
            continue;
        }
        for item in &fields.ordered {
            check(&at.owner, item.key, Some(&item.source), Ok(&item.data));
        }
    }
    for (at, target) in &expansion.targets {
        if at.role == SiteRole::Definition {
            for (key, i) in &target.by_key {
                check(
                    &at.owner,
                    key,
                    Some(&Source::Written(target.ordered[*i].origin)),
                    Err(target.ordered[*i].value),
                );
            }
        }
    }
    assert!(rows.next().is_none());
}
