// Check both directions of every relation. A frame's path is the sequence of
// authored item ordinals, so sorting by path gives the required output order.
fn links(checked: &CheckedGraph, c: &Contributions) {
    let arena = &c.arena;
    let deps = &c.dependencies;
    let graph = &checked.source;
    assert!(graph.sites.keys().eq(c.targets.keys()));
    assert!(arena.sites.iter().eq(c.targets.keys()));
    let mut roots = BTreeSet::new();
    let mut children = BTreeSet::new();
    let mut expected = BTreeSet::new();
    let mut instances = BTreeMap::<_, Vec<_>>::new();
    let mut selected = BTreeMap::<_, Vec<_>>::new();
    let mut skipped = BTreeMap::<_, Vec<_>>::new();
    let mut forwarded = BTreeMap::<_, Vec<_>>::new();
    let files = identity::File::all(&checked.catalog);
    let index = graph::Index::new(graph, &files);
    for (index_id, frame) in arena.frames.iter().enumerate() {
        instances.entry(frame.site).or_default().push(index_id);
        let id = &arena.sites[frame.site];
        let sig = graph
            .table
            .signatures
            .get(&id.owner)
            .map_or(&[][..], Vec::as_slice);
        assert_eq!(sig.len(), frame.bindings.len());
        if let Some(edge) = frame.parent {
            assert!(edge.caller < index_id);
            assert!(children.insert((edge.caller, edge.ordinal)));
            let caller = &arena.sites[arena.frames[edge.caller].site];
            let spread = &graph.spreads[&(caller.clone(), edge.ordinal)];
            let route = graph.references[&spread.reference]
                .lookup
                .settled()
                .unwrap();
            assert_eq!(route.target, id.owner);
            assert_eq!(spread.args.len(), sig.len());
            for (position, (arg, formal)) in spread.args.iter().zip(sig).enumerate() {
                let slot = Slot {
                    frame: index_id,
                    position,
                };
                let (supplier, value) = match &arg.value {
                    Argument::Default => {
                        assert_eq!((arg.order, arg.label.as_ref()), (None, None));
                        let (mark, scalar) = formal.default.as_ref().unwrap();
                        assert_eq!(mark, &arg.mark);
                        (Supplier::Default, Bound::Concrete(scalar.unwrap()))
                    }
                    Argument::Literal(v) => (Supplier::Literal, Bound::Concrete(*v)),
                    Argument::Forward(from) => {
                        let pos = graph.table.signatures[&caller.owner]
                            .iter()
                            .position(|p| p.name == from.name())
                            .unwrap();
                        assert_eq!(
                            *from,
                            caller
                                .owner
                                .child(Kind::Formal, from.name(), Origin::Authored)
                        );
                        let previous = Slot {
                            frame: edge.caller,
                            position: pos,
                        };
                        forwarded.entry(previous).or_default().push(slot);
                        (
                            Supplier::Forward(previous),
                            arena.binding(previous).unwrap().value,
                        )
                    }
                };
                if formal.default.is_some() {
                    let map = if supplier == Supplier::Default {
                        &mut selected
                    } else {
                        &mut skipped
                    };
                    map.entry((frame.site, position)).or_default().push(slot);
                }
                assert_eq!(arena.binding(slot), Some(Binding { supplier, value }));
            }
        } else {
            assert!(roots.insert(id));
            symbolic(index_id, &frame.bindings);
        }
        for (ordinal, item) in index.input(id).unwrap().1.iter().enumerate() {
            expected.insert((index_id, ordinal, matches!(item, Setting::Spread { .. })));
        }
    }
    assert!(roots.into_iter().eq(c.targets.keys()));
    assert_eq!(instances, deps.instances);
    assert_eq!(selected, deps.selected);
    assert_eq!(skipped, deps.skipped);
    assert_eq!(forwarded, deps.forwarded);
    emitted(c, &index, expected, children);
    references(checked, c, &index);
}
fn emitted(
    c: &Contributions,
    index: &graph::Index<'_>,
    mut expected: BTreeSet<(usize, usize, bool)>,
    children: BTreeSet<(usize, usize)>,
) {
    let arena = &c.arena;
    let graph = index.source;
    let deps = &c.dependencies;
    let mut fields = BTreeMap::<_, Vec<_>>::new();
    let mut outputs = BTreeMap::<_, Vec<_>>::new();
    for (index_id, j) in children {
        assert!(expected.remove(&(index_id, j, true)));
    }
    let mut next = 0;
    let mut receivers: Vec<_> = c.targets.iter().collect();
    receivers.sort_by_cached_key(|(site, _)| {
        (
            site.owner.namespace.join("::"),
            site.owner.owners[0].name.clone(),
            site.ordinal,
        )
    });
    let actual = arena
        .frames
        .iter()
        .filter(|f| f.parent.is_none())
        .map(|f| &arena.sites[f.site]);
    assert!(actual.eq(receivers.iter().map(|(site, _)| *site)));
    for (target, list) in receivers {
        assert_eq!(list.ordered.len(), list.by_key.len());
        let mut last = vec![];
        for (position, out) in list.ordered.iter().enumerate() {
            assert_eq!(out.origin, next);
            next += 1;
            let origin = &arena.fields[out.origin];
            assert!(expected.remove(&(origin.frame, origin.ordinal, false)));
            let mut frame = &arena.frames[origin.frame];
            fields
                .entry((frame.site, origin.ordinal))
                .or_default()
                .push(out.origin);
            let id = &arena.sites[frame.site];
            let key = match &index.input(id).unwrap().1[origin.ordinal] {
                Setting::Named { key, .. } | Setting::Flag { name: key, .. } => key,
                Setting::Spread { .. } => panic!(),
            };
            assert_eq!(list.by_key[key], position);
            let fact = graph.fields.get(&(id.clone(), origin.ordinal));
            let (value, slot) = match fact.map(|r| r.values.as_slice()) {
                Some([(_, Atom::Formal(p))]) => {
                    let pos = graph.table.signatures[&id.owner]
                        .iter()
                        .position(|v| v.name == p.name())
                        .unwrap();
                    assert_eq!(*p, id.owner.child(Kind::Formal, p.name(), Origin::Authored));
                    let slot = Slot {
                        frame: origin.frame,
                        position: pos,
                    };
                    outputs.entry(slot).or_default().push(out.origin);
                    (
                        Value::Scalar(arena.binding(slot).unwrap().value),
                        Some(slot),
                    )
                }
                Some([(_, Atom::Scalar(v))]) => (Value::Scalar(Bound::Concrete(*v)), None),
                Some(_) => (Value::Classified, None),
                None => (Value::Local, None),
            };
            assert_eq!((out.value, origin.slot), (value, slot));
            let mut path = vec![origin.ordinal];
            while let Some(edge) = frame.parent {
                path.push(edge.ordinal);
                frame = &arena.frames[edge.caller];
            }
            assert_eq!(target, &arena.sites[frame.site]);
            path.reverse();
            assert!(path > last);
            last = path;
        }
    }
    assert!(expected.is_empty());
    assert_eq!(next, arena.fields.len());
    assert_eq!(fields, deps.fields);
    assert_eq!(outputs, deps.outputs);
}

fn references(checked: &CheckedGraph, c: &Contributions, index: &graph::Index<'_>) {
    let deps = &c.dependencies;
    let r = &checked.catalog.0;
    let graph = &checked.source;
    let mut operands = BTreeMap::<_, Vec<_>>::new();
    let mut containing = BTreeMap::new();
    for (index_id, id) in c.arena.sites.iter().enumerate() {
        let (file, items) = index.input(id).unwrap();
        source(&graph.sites[id].location, r);
        for (ord, item) in items.iter().enumerate() {
            let node = match item {
                Setting::Spread {
                    node,
                    path,
                    actuals,
                } => {
                    let spread = &graph.spreads[&(id.clone(), ord)];
                    assert_eq!(spread.reference.path, path.segments);
                    assert_eq!(spread.reference.author, id.owner);
                    assert_eq!(spread.written, file.node(*node));
                    source(&spread.written.location, r);
                    if let Some(actuals) = actuals {
                        assert_eq!(
                            actuals.args.len(),
                            spread.args.iter().filter(|a| a.order.is_some()).count()
                        );
                        for (order, actual) in actuals.args.iter().enumerate() {
                            let arg = spread.args.iter().find(|a| a.order == Some(order)).unwrap();
                            assert_eq!(arg.label, Some(file.key(actual.node)));
                            assert_eq!(arg.mark, file.node(file.child(actual.node, Role::Operand)));
                            assert_eq!(
                                source(&arg.label.as_ref().unwrap().location, r),
                                actual.label
                            );
                            source(&arg.mark.location, r);
                        }
                    }
                    *node
                }
                Setting::Flag { node, .. } | Setting::Named { node, .. } => {
                    if let Some(fact) = graph.fields.get(&(id.clone(), ord)) {
                        assert_eq!(fact.key_mark, file.key(*node));
                        assert_eq!(source(&fact.key_mark.location, r), fact.key);
                        for (m, _) in &fact.values {
                            source(&m.location, r);
                        }
                    }
                    *node
                }
            };
            let span = file.span(node);
            for (n, use_id) in deps.written.iter().enumerate() {
                if let Written::Reference(reference) = use_id
                    && reference.author == id.owner
                    && (span.start..span.end).contains(&reference.offset)
                {
                    operands.entry((index_id, ord)).or_default().push(n);
                    assert!(containing.insert(n, (index_id, ord)).is_none());
                }
            }
        }
    }
    assert_eq!(deps.operands, operands);
    assert_eq!(deps.containing, containing);
    reverse_routes(checked, c);
}
fn reverse_routes(checked: &CheckedGraph, c: &Contributions) {
    let graph = &checked.source;
    let deps = &c.dependencies;
    let r = &checked.catalog.0;
    let mut resolved = BTreeMap::<_, Vec<_>>::new();
    let mut absent = BTreeMap::<_, Vec<_>>::new();
    let mut refs = BTreeSet::new();
    let mut headers = BTreeSet::new();
    for (index_id, written) in deps.written.iter().enumerate() {
        let route = match written {
            Written::Reference(id) => {
                assert!(refs.insert(id));
                let reference = &graph.references[id];
                assert_eq!(reference.mark.location.span.start, id.offset);
                let spelling = source(&reference.mark.location, r);
                assert!(!spelling.is_empty());
                reference.lookup.settled().unwrap()
            }
            Written::Header(id) => {
                assert!(headers.insert(id));
                if let Some(target) = graph.table.imports.get(id) {
                    resolved.entry(target.clone()).or_default().push(index_id);
                    continue;
                }
                graph.table.uses[id].settled().unwrap()
            }
        };
        assert!(!route.conditional);
        for hop in route.hops.iter().chain([&route.target]) {
            resolved.entry(hop.clone()).or_default().push(index_id);
        }
        for missing in &route.absent {
            absent.entry(missing.clone()).or_default().push(index_id);
        }
    }
    assert!(refs.into_iter().eq(graph.references.keys()));
    assert_eq!(
        headers.len(),
        graph.table.imports.len() + graph.table.uses.len()
    );
    assert_eq!(deps.resolved, resolved);
    assert_eq!(deps.absent, absent);
}

fn symbolic(index_id: usize, bindings: &[Binding]) {
    for (position, b) in bindings.iter().enumerate() {
        assert_eq!(
            *b,
            Binding {
                supplier: Supplier::Symbolic,
                value: Bound::Symbol(Slot {
                    frame: index_id,
                    position
                })
            }
        );
    }
}
