//! Reverse reachability is computed only after the family has closed.
use super::*;
pub(super) fn check(engine: &mut Engine<'_>, exec: &mut Execution, options: ProofOptions) {
    let Some(driver) = exec.policies.as_ref().and_then(|p| p.driver.as_ref()) else {
        return;
    };
    let Ok(model) = &exec.run.admission else {
        return;
    };
    let Some(audit) = exec.collector.audit.as_ref() else {
        return;
    };
    let family = &exec.family;
    if driver.uncovered != 0
        || audit.capped
        || audit.stopped
        || audit.nodes.values().any(|n| !n.visited)
        || engine.report.omitted_family(family)
    {
        return;
    }
    let n = audit.nodes.len();
    let mut reverse = vec![vec![]; n];
    let mut settled = vec![false; n];
    for (&node, state) in &audit.nodes {
        settled[node] = state.quiescent;
    }
    let events = &mut engine.report.events;
    for (i, edge) in events.edges.iter().enumerate() {
        if &edge.family == family && !events.adversarial.contains(&i) {
            let Some(dest) = edge.destination else { return };
            reverse[dest].push(edge.parent);
        }
    }
    for edge in &events.deliveries {
        if &edge.family == family && edge.channel != 2 && edge.accepted {
            let Some(dest) = edge.destination else { return };
            reverse[dest].push(edge.node);
        }
    }
    sources::reverse_closure(&reverse, &mut settled);
    for (owner, node) in &events.deferred {
        if owner != family || settled[*node] {
            continue;
        }
        let state = &events.states[&(owner.clone(), *node)];
        events.inescapable.insert((owner.clone(), *node));
        exec.collector.audit.as_mut().unwrap().current = *node;
        let observe = exec.collector.path_checks.is_some();
        event_checks::triggers::observe(
            model,
            Some((state, true)),
            *node,
            options,
            &mut exec.collector,
            |batch| {
                batch.path_checks = observe.then(replay::hits::Sink::default);
                invariants::check_quiescence(
                    model,
                    state,
                    *node,
                    &exec.trace,
                    options.max_trace_steps,
                    None,
                    n,
                    batch,
                );
            },
        );
    }
}
