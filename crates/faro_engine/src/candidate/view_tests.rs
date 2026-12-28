use super::*;
mod chains;
mod proofs;
fn exported(rule: &identity::Audience) -> bool {
    rule.covers(&identity::Audience::new(
        &[],
        &faro_syntax::syntax::ast::Visibility::Pub,
    ))
}
fn accessible(model: &CheckedModel, id: &DeclId) -> bool {
    matches!(id.kind(), identity::Kind::Library(_))
        || (0..=id.owners.len()).all(|n| {
            let mut parent = id.clone();
            parent.owners.truncate(n);
            model
                .graph
                .source
                .table
                .declarations
                .get(&parent)
                .is_some_and(|d| exported(&d.audience))
        })
}
#[path = "../../tests/support/views.rs"]
mod views;

fn site(actual: &Site, expected: &diagnostics::Location) -> bool {
    actual.path == expected.path.as_ref()
        && actual.start == expected.span.start
        && actual.end == expected.span.end
        && actual.utf16 == expected.utf16
}
pub(super) fn observe(id: &str, analysis: &Analysis) {
    views::observe(id, analysis, false, |full, public, proof| {
        let issues = match &analysis.result {
            Ok(m) => &m.facts.warnings,
            Err(e) => &e.language_ref().issues,
        };
        assert!(full.details.diagnostics.len() >= issues.len(), "{id}");
        for (d, i) in full.details.diagnostics.iter().zip(issues) {
            assert_eq!(d.code, i.code, "{id}");
            chains::diagnostic(i, d);
            assert!(site(d.primary.as_ref().unwrap(), &i.primary));
            assert_eq!(d.related.len(), i.related_sites().count());
            assert!(
                d.related
                    .iter()
                    .zip(i.related_sites())
                    .all(|(s, l)| site(s, l))
            );
        }
        let Some(p) = proof else { return };
        let raw = &p.raw;
        for view in [full, public] {
            proofs::summary(p, view);
            assert!(proofs::claims_match(raw, view), "{id} {:?}", view.scope);
        }
        assert_eq!(full.verdict, Some(raw.status.into()));
        assert_eq!(
            full.details.configuration.as_ref().unwrap().requested,
            raw.requested
        );
        assert_eq!(full.details.coverage.len(), raw.runs.len());
        assert_eq!(
            full.details.claims.len(),
            raw.inventory.requested.len()
                + raw.inventory.unenforced.len()
                + raw.inventory.conformance.len()
        );
        let visible = |id: &DeclId| accessible(raw.input, id);
        model_facts(raw.input, full, |_| true);
        model_facts(raw.input, public, visible);
        coverage(raw, full, |_| true);
        coverage(raw, public, visible);
        assert_eq!(
            full.details.diagnostics.len(),
            issues.len() + raw.warnings.len()
        );
        let mut allowed = public.details.claims.iter().filter(|c| c.verdict.is_some());
        for (c, key) in full.details.claims.iter().zip(&raw.inventory.requested) {
            let o = &raw.outcomes[key];
            assert_eq!(c.owner, Identity::from(key.operation()));
            assert_eq!(c.entry, key.entry().map(Into::into));
            assert_eq!(c.kind, inspection::claim_kind(key));
            assert_eq!(c.verdict, Some(o.status.into()));
            assert_eq!(c.reasons.len(), o.reasons.len());
            assert_eq!(c.witnesses.len(), o.witnesses.len());
            for (w, source) in c.witnesses.iter().zip(&o.witnesses) {
                assert_eq!(w.code, source.code);
                assert!(site(w.primary.as_ref().unwrap(), &source.primary.location));
                assert_eq!(w.related.len(), source.related.len());
                assert!(
                    w.related
                        .iter()
                        .zip(&source.related)
                        .all(|(s, l)| site(s, &l.location))
                );
            }
            if visible(key.operation()) && key.entry().is_none_or(visible) {
                let row = allowed.next().unwrap();
                assert_eq!(
                    (&row.owner, &row.entry, row.verdict, row.kind),
                    (&c.owner, &c.entry, c.verdict, c.kind)
                );
            } else {
                assert!(public.restricted);
            }
        }
        assert!(allowed.next().is_none());
    });
}
pub(super) fn failed(id: &str, error: crate::catalog::snapshot::LoadError) {
    for s in [Scope::Full, Scope::Public] {
        views::save(id, &s, error.code(), false);
    }
}

fn model_facts(m: &CheckedModel, v: &Inspection, visible: impl Fn(&DeclId) -> bool) {
    use destination::{Data, Source};
    use parameters::Scalar;
    chains::settings(m, v, &visible);
    assert!(activation_matches(m, v));
    dependencies(m, v, &visible);
    assert!(
        v.details
            .premises
            .iter()
            .map(|p| (p.owner.clone(), &p.description, &p.rationale))
            .eq(m
                .graph
                .source
                .table
                .premises
                .iter()
                .filter(|(id, _)| visible(id))
                .map(|(id, (d, r))| (Identity::from(id), d, r)))
    );
    let mut declarations = v.details.declarations.iter();
    for (id, decl) in &m.graph.source.table.declarations {
        if id.kind() == identity::Kind::Namespace || !visible(id) {
            continue;
        }
        let item = declarations.next().unwrap();
        assert_eq!(item.owner, Identity::from(id));
        if v.scope == Scope::Full {
            assert!(site(item.site.as_ref().unwrap(), &decl.mark.location));
        } else {
            assert!(item.spelling.is_none() && item.site.is_none());
        }
    }
    assert!(declarations.next().is_none());
    let mut settings = v.details.settings.iter();
    for (id, fields) in &m.effective.fields {
        if !visible(id) {
            continue;
        }
        for (key, value) in &fields.values {
            let item = settings.next().unwrap();
            assert_eq!(item.owner, Identity::from(id));
            assert_eq!(item.key, *key);
            match value {
                Data::Word(word) => assert_eq!(item.value, *word),
                Data::Flag => assert_eq!(item.value, "true"),
                Data::Scalar(Scalar::Bool(b)) => assert_eq!(item.value, b.to_string()),
                Data::Scalar(Scalar::Int(n)) => assert_eq!(item.value, n.to_string()),
                Data::Tags(tags) => assert_eq!(item.value, tags.join(", ")),
                Data::Atomic(kind, lock) => {
                    assert_eq!(item.value, *kind);
                    assert_eq!(
                        item.resources,
                        lock.iter()
                            .filter(|l| visible(l))
                            .map(Identity::from)
                            .collect::<Vec<_>>()
                    );
                }
                Data::Resources(ids) => assert_eq!(
                    item.resources,
                    ids.iter()
                        .filter(|r| visible(r))
                        .map(Identity::from)
                        .collect::<Vec<_>>()
                ),
                _ => {}
            }
            if v.scope == Scope::Full {
                let first = &item.chain[0];
                match fields.producers.get(key) {
                    None => assert_eq!(first.role, "destination default"),
                    Some(Source::Written(_)) => assert_eq!(first.role, "receiver"),
                    Some(Source::Generated(o)) => {
                        assert_eq!(first.role, "generated");
                        assert!(site(first.site.as_ref().unwrap(), &o.invocation.location));
                        assert!(site(
                            item.chain[1].site.as_ref().unwrap(),
                            &o.operand.location
                        ));
                    }
                }
            }
        }
    }
}

fn coverage(raw: &evidence::Assessment<'_>, v: &Inspection, visible: impl Fn(&DeclId) -> bool) {
    let mut rows = v.details.coverage.iter();
    for (id, run) in &raw.runs {
        if !visible(id) {
            continue;
        }
        let row = rows.next().unwrap();
        assert_eq!(row.entry, Identity::from(id));
        for (ids, items) in [
            (&run.available, &row.available),
            (&run.selected, &row.selected),
            (&run.explored, &row.explored),
            (&run.omitted, &row.omitted),
        ] {
            assert_eq!(
                *items,
                ids.iter()
                    .filter(|i| visible(i))
                    .map(Identity::from)
                    .collect::<Vec<_>>()
            );
        }
        assert!(
            row.seeds.iter().cloned().eq(run
                .peer_seeds
                .iter()
                .filter(|(id, _)| visible(id))
                .map(|(id, path)| (Identity::from(id), format!("{path:?}"))))
        );
        if v.scope == Scope::Full
            && let Ok(model) = &run.admission
        {
            let search = row.search.as_ref().unwrap();
            assert_eq!(search.roots, run.audit.roots.len());
            assert_eq!(
                search.visited,
                run.audit.nodes.values().filter(|n| n.visited).count()
            );
            assert_eq!(search.frontier, run.audit.frontier);
            assert_eq!(search.capped, run.audit.capped);
            assert_eq!(search.stopped, run.audit.stopped);
            assert_eq!(
                search.depth,
                run.audit
                    .nodes
                    .values()
                    .map(|n| n.depth)
                    .max()
                    .unwrap_or_default()
            );
            assert_eq!(search.initial.len(), run.audit.roots.len());

            for (root, initial) in run.audit.roots.iter().zip(&search.initial) {
                assert_eq!(initial.len(), model.machines.len());
                for ((owner, states), (machine, slots)) in initial
                    .iter()
                    .zip(model.machines.iter().zip(&run.audit.nodes[root].machines))
                {
                    assert_eq!(*owner, Identity::from(raw.reverse[&machine.fqn]));
                    assert!(
                        states
                            .iter()
                            .eq(slots.iter().map(|i| &machine.states[usize::from(*i)]))
                    );
                }
            }
        }
    }
    assert!(rows.next().is_none());
}

fn activation_matches(m: &CheckedModel, v: &Inspection) -> bool {
    let visible = |id: &DeclId| v.scope == Scope::Full || accessible(m, id);
    let mut expected = vec![];
    for (id, actor) in &m.facts.actors {
        if !visible(id) {
            continue;
        }
        let mut add = |operation: &DeclId,
                       owner: &DeclId,
                       field,
                       used: &str,
                       active,
                       premises: Vec<&DeclId>,
                       missing: Vec<&DeclId>,
                       veto: Vec<&DeclId>| {
            if !visible(operation) || !visible(owner) {
                return;
            }
            let restricted = premises
                .iter()
                .chain(&missing)
                .chain(&veto)
                .any(|p| !visible(p));
            let select = |items: Vec<&DeclId>| {
                items
                    .into_iter()
                    .filter(|p| visible(p))
                    .map(Identity::from)
                    .collect()
            };
            expected.push(Activation {
                actor: id.into(),
                operation: operation.into(),
                owner: owner.into(),
                field,
                used: used.into(),
                active,
                restricted,
                premises: select(premises),
                missing: select(missing),
                veto: select(veto),
            });
        };
        add(
            id,
            &actor.target,
            "active",
            "ledger",
            true,
            actor.active.iter().collect(),
            vec![],
            actor.ledger.negatives.iter().chain(&actor.lifted).collect(),
        );
        for d in &actor.decisions {
            add(
                &d.operation,
                &d.owner,
                d.field,
                &d.used,
                d.request.is_some() && d.missing.is_empty() && d.veto.is_empty(),
                d.request.iter().flat_map(|gate| &gate.premises).collect(),
                d.missing.iter().collect(),
                d.veto.iter().collect(),
            );
        }
    }
    expected == v.details.activation && (v.restricted || !expected.iter().any(|r| r.restricted))
}

fn dependencies(m: &CheckedModel, v: &Inspection, show: &impl Fn(&DeclId) -> bool) {
    let source = &m.graph.source;
    let table = &source.table;
    let mut rows = v.details.dependencies.iter();
    let mut expect =
        |kind: &str, from: &DeclId, to: &DeclId, via: &[DeclId], mark: &identity::Mark| {
            if !show(from) {
                return;
            }
            if !show(to) || !via.iter().all(show) {
                assert!(v.restricted);
                return;
            }
            let row = rows.next().unwrap();
            assert_eq!(row.kind, kind);
            assert_eq!(row.consumer, Identity::from(from));
            assert_eq!(row.target, Identity::from(to));
            assert!(row.route.iter().cloned().eq(via.iter().map(Identity::from)));
            if v.scope == Scope::Full {
                assert!(site(row.site.as_ref().unwrap(), &mark.location));
            } else {
                assert!(row.site.is_none());
            }
        };
    for (key, binding) in &source.references {
        if let Some(r) = binding.lookup.settled() {
            expect("reference", &key.author, &r.target, &r.hops, &binding.mark);
        }
    }
    for (alias, h) in &table.headers {
        if let Some(id) = table.imports.get(alias) {
            expect("import", alias, id, &[], &h.reference);
        }
        if let Some(route) = table.uses.get(alias).and_then(routes::Lookup::settled) {
            expect("use", alias, &route.target, &route.hops, &h.reference);
        }
    }
    if v.scope == Scope::Full {
        let e = &m.facts.edges;
        for (kind, graph) in [
            ("import edge", &e.imports),
            ("component", &e.components),
            ("foreign key", &e.foreign),
            ("lock order", &e.locks),
        ] {
            for (id, edges) in graph {
                for edge in edges {
                    expect(kind, id, &edge.to, &[], &edge.evidence);
                }
            }
        }
    }
    assert!(rows.next().is_none());
}
pub(super) fn adversarial(a: &Analysis) {
    let p = a
        .assess(&Scope::Full, &ClaimRequest::All, ProofOptions::default())
        .unwrap();
    let mut v = p
        .inspect(&Scope::Full, &Selection::All, usize::MAX)
        .unwrap();
    assert!(activation_matches(p.raw.input, &v));
    v.details.activation.pop().unwrap();
    assert!(!activation_matches(p.raw.input, &v));
    assert!(proofs::claims_match(&p.raw, &v));
    let witness = v
        .details
        .claims
        .iter_mut()
        .flat_map(|c| &mut c.witnesses)
        .find(|w| !w.trace.is_empty())
        .unwrap();
    witness.trace.clear();
    assert!(!proofs::claims_match(&p.raw, &v));
}
