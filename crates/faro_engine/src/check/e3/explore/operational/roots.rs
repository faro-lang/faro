//! Directed descriptors, admission and shared entry queue.
use super::*;
#[allow(clippy::too_many_lines)]
pub fn explore(engine: &mut Engine<'_>, entry: &DeclId, options: ProofOptions) {
    let mut direction = engine.direction(entry);
    let selected = engine.selected();
    let mut families = admission::families(engine.input, entry, &selected);
    let mut work = EntryLedger::new(options.max_states);
    let mut queue = Queue::new();
    let mut runs = vec![];
    while let Some(unit) = families.next_for(&mut work, engine) {
        let (peer, mut run) = match unit {
            Unit::Plan(p, m) => {
                direction.planned.insert(p.clone());
                (p, m)
            }
            Unit::Rejected(p, gaps) => {
                work.preflight += 1;
                engine.reject(entry, &p, gaps);
                continue;
            }
            Unit::Gap(p, reasons) => {
                let (_, _, length) = work.omitted_families.as_ref().expect("omitted cursor");
                if *length > 1 {
                    work.remaining_descriptors.push((
                        0,
                        direction.selected.len() - length + 1,
                        length - 1,
                    ));
                }
                let mut site = engine.site(&p);
                site.family = Some((entry.clone(), p));
                for r in reasons {
                    let site = engine.seed_site(entry, &site, &r);
                    omit(&mut engine.report, engine.input, entry, None, &site, &r);
                }
                continue;
            }
            Unit::Impossible(peer) => {
                engine
                    .report
                    .directions
                    .roots
                    .insert((entry.clone(), peer), vec![]);
                continue;
            }
        };
        if &peer != entry {
            engine.inventory_blocks(&peer);
        }
        let family = (entry.clone(), peer.clone());
        let mut root = engine.site(entry);
        root.family = Some(family.clone());
        if !engine.observers(entry, &run, &root) {
            work.preflight += 1;
            continue;
        }
        let model = run.admission.as_mut().expect("admitted");
        let repeat = engine.report.directions.duplicate_initial;
        engine.report.directions.configure(model);
        if repeat {
            assert!(model.extra_initial_states.is_empty());
            model
                .extra_initial_states
                .push(model.machines.iter().map(|m| m.initial).collect());
        }
        let _guard = audit::SearchScope::enter(model, search_owners(engine.input));
        let actors = engine.report.directions.edition.actors();
        let policies = match actors
            .then(|| {
                engine
                    .report
                    .directions
                    .bind_policies(engine.input, &family, model)
            })
            .transpose()
        {
            Ok(policies) => policies,
            Err(gap) => {
                let reason = Reason::from(&gap);
                omit(
                    &mut engine.report,
                    engine.input,
                    entry,
                    None,
                    &root,
                    &reason,
                );
                continue;
            }
        };
        let driven = policies.as_ref().is_some_and(|p| p.driver.is_some());
        if let Some(driver) = policies.as_ref().and_then(|p| p.driver.as_ref())
            && driver.uncovered > 0
        {
            let mut slot = engine.site(&driver.slots);
            slot.family = Some(family.clone());
            omit(
                &mut engine.report,
                engine.input,
                entry,
                Some(model),
                &slot,
                &Reason::Unsupported("source_uncovered_slots"),
            );
        }
        if actors && !driven && model.source.is_some() {
            engine.omit_sources(entry, &root);
            continue;
        }
        if !driven && model.source.is_some()
            || !actors
                && model.machines.iter().any(|m| {
                    m.transitions
                        .iter()
                        .any(|t| matches!(t.kind, CompiledTransitionKind::Timer { .. }))
                })
        {
            omit(
                &mut engine.report,
                engine.input,
                entry,
                None,
                &root,
                &Reason::Unsupported("autonomous_events"),
            );
            continue;
        }
        let mut collector = ViolationCollector::new(model, options, None);
        collector.path_checks = engine
            .report
            .lineage()
            .map(|_| replay::hits::Sink::default());
        if engine.report.captures_occurrences() {
            collector.occurrences = Some(feasibility::Occurrences::default());
        }
        collector.checked = true;
        collector.audit = Some(audit::Audit::default());
        let mut trace = vec![];
        let mut visited = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let assignments = 1 + engine.report.directions.additional_seeds.len();
        let shapes = 1 + usize::from(driven || actors && &peer == entry && model.max_actors == 2);
        let configurations = if repeat {
            1
        } else {
            1 + model.extra_initial_states.len()
        };
        let descriptor_count = assignments * shapes * configurations;
        let descriptors = seeds::family(model, usize::from(&peer != entry), actors)
            .take(if repeat { shapes } else { usize::MAX })
            .flat_map(|desc| (0..assignments).map(move |a| (desc.clone(), a)));
        for (i, (desc, assignment)) in descriptors.enumerate() {
            if i > 0
                && let Err(r) = work.descriptor()
            {
                work.deny(
                    "descriptor",
                    &[
                        i / (assignments * shapes),
                        i / assignments % shapes,
                        assignment,
                        i,
                    ],
                    descriptor_count,
                    &r,
                );
                omit(&mut engine.report, engine.input, entry, None, &root, &r);
                break;
            }
            if let Err(r) = engine.seed_width(
                model,
                &desc.actors,
                entry,
                &peer,
                policies
                    .as_ref()
                    .map(|p| p.width(model, &desc.actors))
                    .unwrap_or_default(),
            ) {
                omit(&mut engine.report, engine.input, entry, None, &root, &r);
                continue;
            }
            let pinned = engine.report.directions.assignment(assignment);
            if !seen.insert((desc.clone(), pinned.cloned())) {
                work.duplicate_roots += 1;
                continue;
            }
            if let Err(r) = work.room() {
                work.deny(
                    "root",
                    &[
                        i / (assignments * shapes),
                        i / assignments % shapes,
                        assignment,
                        i,
                    ],
                    descriptor_count,
                    &r,
                );
                omit(&mut engine.report, engine.input, entry, None, &root, &r);
                break;
            }
            work.root_allocations += 1;
            let state = desc.build(model);
            let mut bindings = vec![];
            let mut paid = vec![];
            for (actor, active) in state.actors.iter().enumerate() {
                let id = if active.flow_idx == 0 { entry } else { &peer };
                let mut unresolved = BTreeSet::new();
                let result = engine.seed(
                    &mut work,
                    id,
                    (assignment, actor),
                    &model.flows[usize::from(active.flow_idx)],
                    &machine_view(model, &state, actor),
                    policies
                        .as_ref()
                        .map_or(0, |p| p.width(model, &desc.actors).total())
                        .saturating_add(crate::candidate::operational::limits::worlds(&bindings)),
                    &mut unresolved,
                );
                for reason in unresolved {
                    let site = engine.failed_seed(entry, &root, id);
                    omit(
                        &mut engine.report,
                        engine.input,
                        entry,
                        None,
                        &site,
                        &reason,
                    );
                }
                match result {
                    Ok((space, inputs)) => {
                        bindings.push(space);
                        paid.push(inputs);
                    }
                    Err(reason) => {
                        omit(
                            &mut engine.report,
                            engine.input,
                            entry,
                            None,
                            &root,
                            &reason,
                        );
                        break;
                    }
                }
            }
            if bindings.len() != state.actors.len() || bindings.iter().any(Vec::is_empty) {
                continue;
            }
            if let Err(reason) = crate::candidate::operational::limits::slots(&bindings) {
                omit(
                    &mut engine.report,
                    engine.input,
                    entry,
                    None,
                    &root,
                    &reason,
                );
                continue;
            }
            if policies.is_some() {
                let valid = work.validate(|ledger| {
                    event_checks::root(model, &desc, &state, &bindings);
                    let prefix =
                        &ledger.seed_prefixes[ledger.seed_prefixes.len() - bindings.len()..];
                    engine.verify_seed(
                        model,
                        &desc.machines,
                        &desc.actors,
                        &family,
                        assignment,
                        prefix,
                        &paid,
                        &mut bindings,
                    )
                });
                if !valid {
                    return;
                }
            } else {
                assert_eq!(state, desc.build(model));
            }
            let key = Key::new(state, bindings);
            let node = trace.len();
            if visited.contains_key(&key) {
                work.duplicate_roots += 1;
                continue;
            }
            if let Some(graph) = engine.report.lineage() {
                graph.root(&family, node, &key, &desc, (i, assignment), &work);
            }
            engine
                .report
                .directions
                .roots
                .entry(family.clone())
                .or_default()
                .push((desc.machines, desc.actors, desc.ready));
            if actors {
                engine.report.events.roots += 1;
            }
            visited.insert(key.clone(), node);
            work.states += 1;
            search::enqueue(
                &mut queue,
                runs.len(),
                node,
                key,
                |k| &k.state,
                search::Visit {
                    model,
                    trace: &mut trace,
                    collector: &mut collector,
                },
                None,
            );
            work.frontier = work.frontier.max(queue.len());
            direction.eligible.insert(peer.clone());
        }
        if visited.is_empty() {
            continue;
        }
        runs.push(Execution {
            policies: actors.then(|| {
                engine
                    .report
                    .directions
                    .seeded_policies(engine.input, &family)
            }),
            family,
            owners: search_owners(engine.input),
            run,
            collector,
            visited,
            descriptors: seen,
            trace,
        });
    }
    // A duplicated configuration follows *all* families of the original.
    // Once the first excess closes the cursor, preserve the unbuilt suffix
    // as an ordinal range, without charging or materializing its roots.
    if engine.report.directions.duplicate_initial {
        'repeats: for (ordinal, peer) in direction.selected.iter().enumerate() {
            if work.omitted_families.is_some() {
                work.remaining_descriptors
                    .push((1, ordinal, direction.selected.len() - ordinal));
                break;
            }
            let Some(exec) = runs.iter_mut().find(|exec| &exec.family.1 == peer) else {
                continue;
            };
            let model = exec.run.admission.as_ref().expect("admitted");
            let d = &engine.report.directions;
            let actors = d.edition.actors();
            let skip = 1 + usize::from(
                model.source.is_some() || actors && peer == entry && model.max_actors == 2,
            );
            if actors {
                work.begin(peer, None, None);
            }
            let assignments = d.additional_seeds.len() + 1;
            for (i, (desc, seed)) in seeds::family(model, usize::from(peer != entry), actors)
                .skip(skip)
                .flat_map(|desc| {
                    std::iter::once(d.seed.as_ref())
                        .chain(d.additional_seeds.iter().map(Some))
                        .map(move |seed| (desc.clone(), seed))
                })
                .enumerate()
            {
                if let Err(r) = work.descriptor() {
                    work.deny(
                        "repeat",
                        &[1, i / assignments, i % assignments, i],
                        skip * assignments,
                        &r,
                    );
                    let mut site = engine.site(peer);
                    site.family = Some((entry.clone(), peer.clone()));
                    omit(&mut engine.report, engine.input, entry, None, &site, &r);
                    work.remaining_descriptors.push((
                        1,
                        ordinal,
                        direction.selected.len() - ordinal,
                    ));
                    break 'repeats;
                }

                assert!(
                    !exec.descriptors.insert((desc, seed.cloned())),
                    "changed duplicate descriptor"
                );
                work.duplicate_roots += 1;
            }
        }
    }
    if !queue.is_empty() {
        search::bfs(
            &mut queue,
            &mut runs,
            options,
            None,
            |queue, run, index, node, key, _, expand| {
                run.dispatch(engine, &mut work, queue, index, node, key, options, expand)
            },
        );
    }
    for mut exec in runs {
        deferred::check(engine, &mut exec, options);
        if let Some(checks) = exec.collector.path_checks.take() {
            let graph = engine.report.lineage().expect("active path observer");
            assert!(graph.checks.insert(exec.family.clone(), checks).is_none());
        }
        exec.run.audit = exec.collector.audit.take().expect("collector");
        exec.run.traces = exec.collector.counterexamples;
        let model = exec.run.admission.as_ref().expect("admitted");
        for node in exec
            .run
            .audit
            .roots
            .iter()
            .map(|n| &exec.run.audit.nodes[n])
            .filter(|node| node.visited)
        {
            for (slot, ..) in &node.actors {
                let key = &model.flows[usize::from(*slot)].fqn;
                let id = exec
                    .run
                    .selected
                    .iter()
                    .find(|peer| &peer.kernel_key() == key)
                    .expect("selected actor");
                exec.run.explored.insert(id.clone());
                exec.run.omitted.remove(id);
            }
        }
        if model.source.is_some()
            && exec
                .run
                .audit
                .nodes
                .values()
                .any(|n| n.visited && !n.actors.is_empty())
        {
            exec.run.explored.insert(exec.family.0.clone());
            exec.run.omitted.remove(&exec.family.0);
        }
        if exec.run.explored.contains(&exec.family.1) {
            direction.explored.insert(exec.family.1.clone());
        }
        if engine.report.events.rejection().is_none() {
            if let Some(occurrences) = exec.collector.occurrences.take() {
                engine
                    .report
                    .record_occurrences(&exec.family, occurrences.hits);
            }
            engine.runtime(&exec.family, &exec.run);
        }
        engine.report.runs.insert(exec.family, *exec.run);
    }
    direction.omitted = direction
        .selected
        .iter()
        .filter(|peer| !direction.explored.contains(peer))
        .cloned()
        .collect();
    engine
        .report
        .directions
        .entries
        .insert(entry.clone(), direction);
    work.seal();
    engine.report.ledgers.insert(entry.clone(), work);
}
