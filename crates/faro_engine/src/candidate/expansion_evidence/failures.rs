// Reconstruct each failure's producer boundaries from the authored graph.
// The paired fixture separately pins the primary and ordered related spans.
fn declaration_link(g: &CheckedGraph, actual: &failure::Declaration, expected: &identity::DeclId) {
    assert_eq!(&actual.id, expected);
    let table = &g.source.table;
    assert_eq!(
        actual.mark.as_ref(),
        table.declarations.get(expected).map(|d| &d.mark.location)
    );
    assert_eq!(
        actual.header.as_ref(),
        table.headers.get(expected).map(|h| &h.reference.location)
    );
    for at in actual.mark.iter().chain(&actual.header) {
        source(at, &g.catalog.0);
    }
}

fn failed_route(g: &CheckedGraph, actual: &failure::Resolution, id: &identity::RefId) {
    let reference = &g.source.references[id];
    let route = reference.lookup.settled().unwrap();
    assert_eq!(actual.path, reference.mark.location);
    assert_eq!(actual.path.span.start, id.offset);
    source(&actual.path, &g.catalog.0);
    declaration_link(g, &actual.target, &route.target);
    assert_eq!(actual.hops.len(), route.hops.len());
    for (hop, expected) in actual.hops.iter().zip(&route.hops) {
        declaration_link(g, hop, expected);
    }
}

fn failed_frame<'a>(g: &CheckedGraph, frame: &'a failure::Frame) -> &'a failure::Frame {
    let scope = &frame.scope;
    let site = &scope.site;
    declaration_link(g, &scope.owner, &site.owner);
    assert_eq!(scope.list, g.source.sites[site].location);
    source(&scope.list, &g.catalog.0);
    let signature = g
        .source
        .table
        .signatures
        .get(&site.owner)
        .map_or(&[][..], Vec::as_slice);
    assert_eq!(scope.formals.len(), signature.len());
    for (slot, expected) in scope.formals.iter().zip(signature) {
        assert_eq!(slot.name.as_ref(), expected.name);
        assert_eq!(slot.domain, expected.domain.unwrap());
        assert_eq!(slot.mark, expected.mark.location);
        assert_eq!(
            slot.default,
            expected
                .default
                .as_ref()
                .map(|(m, v)| (m.location.clone(), v.unwrap()))
        );
        source(&slot.mark, &g.catalog.0);
    }
    let Some((caller, call)) = &frame.parent else {
        return frame;
    };
    let spread = &g.source.spreads[&(caller.scope.site.clone(), call.ordinal)];
    assert_eq!(call.written, spread.written.location);
    assert_eq!(spread.reference.author, caller.scope.site.owner);
    failed_route(g, &call.route, &spread.reference);
    assert_eq!(call.route.target.id, site.owner);
    assert_eq!(call.arguments.len(), signature.len());
    assert_eq!(call.arguments.len(), spread.args.len());
    for ((arg, expected), formal) in call.arguments.iter().zip(&spread.args).zip(signature) {
        assert_eq!(arg.argument, expected.value);
        assert_eq!(arg.operand, expected.mark.location);
        source(&arg.operand, &g.catalog.0);
        match &arg.argument {
            Argument::Default => {
                assert!(arg.label.is_none());
                assert_eq!(arg.operand, formal.default.as_ref().unwrap().0.location);
            }
            Argument::Literal(_) | Argument::Forward(_) => {
                let (order, at) = arg.label.as_ref().unwrap();
                assert_eq!(Some(*order), expected.order);
                assert_eq!(*at, expected.label.as_ref().unwrap().location);
                assert_eq!(source(at, &g.catalog.0), formal.name);
            }
        }
        if let Argument::Forward(outer) = &arg.argument {
            assert_eq!(outer.parent().as_ref(), Some(&caller.scope.site.owner));
            assert_eq!(outer.kind(), Kind::Formal);
            assert_eq!(outer.name(), source(&arg.operand, &g.catalog.0));
        }
    }
    failed_frame(g, caller)
}

fn failed_field(g: &CheckedGraph, producer: &failure::Producer) {
    let files = identity::File::all(&g.catalog);
    let index = graph::Index::new(&g.source, &files);
    let field = &producer.field;
    let site = &producer.frame.scope.site;
    let (file, items) = index.input(site).unwrap();
    let (node, name, value) = match &items[field.ordinal] {
        Setting::Flag { node, name } => (*node, name, None),
        Setting::Named { node, key, .. } => (
            *node,
            key,
            Some(file.node(file.child(*node, Role::Value)).location),
        ),
        Setting::Spread { .. } => panic!(),
    };
    assert_eq!(field.name.as_ref(), name);
    assert_eq!(field.key, file.key(node).location);
    assert_eq!(field.value, value);
    let binding = g
        .source
        .fields
        .get(&(site.clone(), field.ordinal))
        .and_then(|fact| {
            if let [(_, Atom::Formal(id))] = fact.values.as_slice() {
                assert_eq!(id.parent().as_ref(), Some(&site.owner));
                Some(
                    g.source.table.signatures[&site.owner]
                        .iter()
                        .position(|p| p.name == id.name())
                        .unwrap(),
                )
            } else {
                None
            }
        });
    assert_eq!(binding, producer.position);
    let span = file.span(node);
    let refs: Vec<_> = g
        .source
        .references
        .keys()
        .filter(|id| id.author == site.owner && (span.start..span.end).contains(&id.offset))
        .collect();
    assert_eq!(field.references.len(), refs.len());
    for (route, id) in field.references.iter().zip(refs) {
        failed_route(g, route, id);
    }
}

fn occurrence(p: &failure::Producer) -> Vec<&Location> {
    let mut at = vec![&p.field.key];
    let mut frame = &p.frame;
    while let Some((caller, call)) = &frame.parent {
        at.push(&call.written);
        frame = caller;
    }
    at.reverse();
    at
}

fn failure_paths(g: &CheckedGraph, errors: &Diagnostics) {
    for issue in &errors.issues {
        let (mut current, mut slot, mut related) = match issue.expansion.as_deref().unwrap() {
            Failure::Collision { first, later } => {
                assert_eq!(issue.code, DUP);
                for p in [first, later] {
                    failed_field(g, p);
                    assert_eq!(p.field.name, first.field.name);
                }
                let root = failed_frame(g, &first.frame);
                assert!(Arc::ptr_eq(
                    &root.scope,
                    &failed_frame(g, &later.frame).scope
                ));
                let left = occurrence(first);
                let right = occurrence(later);
                assert_eq!(right[0], &issue.primary);
                assert!(
                    left.into_iter()
                        .chain(right.into_iter().skip(1))
                        .eq(&issue.related)
                );
                continue;
            }
            Failure::Binding { frame, position } => {
                assert_eq!(issue.code, BIND);
                let current = frame.parent.as_ref().unwrap();
                assert_eq!(current.1.arguments[*position].operand, issue.primary);
                (frame, *position, vec![])
            }
            Failure::Output(p) => {
                assert_eq!(issue.code, RANGE);
                failed_field(g, p);
                (
                    &p.frame,
                    p.position.unwrap(),
                    vec![&p.field.key, p.field.value.as_ref().unwrap()],
                )
            }
        };
        let root = failed_frame(g, current);
        loop {
            let (caller, call) = current.parent.as_ref().unwrap();
            let arg = &call.arguments[slot];
            related.push(&current.scope.formals[slot].mark);
            if let Some((_, label)) = &arg.label {
                related.push(label);
            }
            if arg.operand != issue.primary {
                related.push(&arg.operand);
            }
            related.push(&call.written);
            let Argument::Forward(from) = &arg.argument else {
                if issue.code == RANGE {
                    assert_eq!(issue.primary, arg.operand);
                }
                assert!(caller.parent.is_none());
                break;
            };
            current = caller;
            slot = current
                .scope
                .formals
                .iter()
                .position(|f| f.name.as_ref() == from.name())
                .unwrap();
        }
        related.extend(&root.scope.owner.mark);
        assert!(related.into_iter().eq(&issue.related));
    }
}

// Extra controls use real checked catalogs and the same comparison as every
// registered failure. Deliberately change facts while keeping spans equal.
fn check_failed_paths() {
    fn failed(files: &[&str]) -> (CheckedGraph, Diagnostics) {
        let cases = Case::new("paths", DUP, files);
        let input = Snapshot::synthetic(&cases.files).unwrap();
        let catalog = versions::validate(&input).unwrap();
        let graph = binding::collect(&catalog).unwrap();
        let checked = graph::preflight((catalog, graph)).unwrap();
        let errors = super::analyze(input).result.unwrap_err().language();
        assert_eq!(errors.stage, Stage::Expansion);
        assert_eq!(errors.issues.len(), 1);
        failure_paths(&checked, &errors);
        (checked, errors)
    }

    let (graph, mut errors) = failed(&[
        "namespace App::Platform::Policies\npub attrs serialized = [...guarded]\nattrs guarded = [atomic: lock(gate)]\npub lock gate",
        "namespace App::Orders\nuse App::Platform::Policies::serialized as protected_write\nlock gate\ncomponent ledger { [...protected_write, atomic: none] port write() }",
    ]);
    let Failure::Collision { first, later } = errors.issues[0].expansion.as_deref_mut().unwrap()
    else {
        panic!()
    };
    let rev = &graph.catalog.0;
    assert_eq!(source(later.field.value.as_ref().unwrap(), rev), "none");
    assert_eq!(
        source(first.field.value.as_ref().unwrap(), rev),
        "lock(gate)"
    );
    assert_eq!(first.frame.scope.site.owner.name(), "guarded");
    assert_eq!(
        first.field.references[0].target.id.namespace,
        ["App", "Platform", "Policies"]
    );
    assert_eq!(first.field.references[0].target.id.name(), "gate");
    let (wrapper, inner) = Arc::make_mut(&mut first.frame).parent.as_mut().unwrap();
    assert_eq!(source(&inner.written, rev), "...guarded");
    let (receiver, outer) = Arc::make_mut(wrapper).parent.as_mut().unwrap();
    assert_eq!(receiver.scope.site.owner.name(), "write");
    assert_eq!(outer.route.target.id.name(), "serialized");
    assert_eq!(outer.route.hops[0].id.name(), "protected_write");
    Arc::make_mut(outer).route.hops.clear();
    assert!(std::panic::catch_unwind(|| failure_paths(&graph, &errors)).is_err());

    let (graph, mut errors) = failed(&[
        "namespace A\npub attrs p(n: Int = 5) = [rank: n]",
        "namespace B\nuse A::p as other\n[...A::p(), ...other(n: 5)] lock gate",
    ]);
    let Failure::Collision { first, later } = errors.issues[0].expansion.as_deref_mut().unwrap()
    else {
        panic!()
    };
    assert_eq!(first.position, Some(0));
    assert_eq!(later.position, Some(0));
    assert!(Arc::ptr_eq(&first.field, &later.field));
    assert_eq!(
        first.frame.parent.as_ref().unwrap().1.arguments[0].argument,
        Argument::Default
    );
    let explicit = &mut Arc::make_mut(&mut later.frame).parent.as_mut().unwrap().1;
    assert_eq!(explicit.route.hops[0].id.name(), "other");
    assert_eq!(
        explicit.arguments[0].argument,
        Argument::Literal(Scalar::Int(5))
    );
    Arc::make_mut(explicit).arguments[0].argument = Argument::Default;
    assert!(std::panic::catch_unwind(|| failure_paths(&graph, &errors)).is_err());

    let (graph, errors) = failed(&[
        "namespace A\npub attrs low(n: Int(1..16)) = [max_attempts: n]",
        "namespace Api\npub import A::{low as limit}",
        "namespace B\nuse Api::limit as other\nattrs outer(m: Int = 5) = [...other(n: m)]\n[...outer(m: 17)] lock gate",
    ]);
    let Failure::Binding { frame, position } = errors.issues[0].expansion.as_deref().unwrap()
    else {
        panic!()
    };
    assert_eq!(
        frame.scope.formals[*position].domain,
        super::parameters::Domain::Int(1, 16)
    );
    let (caller, edge) = frame.parent.as_ref().unwrap();
    assert_eq!(
        edge.route
            .hops
            .iter()
            .map(|hop| hop.id.name())
            .collect::<Vec<_>>(),
        ["other", "limit"]
    );
    assert_eq!(source(&edge.arguments[0].operand, &graph.catalog.0), "m");
    assert_eq!(
        caller.scope.formals[0].default.as_ref().unwrap().1,
        Scalar::Int(5)
    );
    assert_eq!(
        caller.parent.as_ref().unwrap().1.arguments[0].argument,
        Argument::Literal(Scalar::Int(17))
    );
}
