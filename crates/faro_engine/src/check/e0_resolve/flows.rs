//! Flow step, outcome, lock-span, and target validation for `E0`.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{
    CompensateSection, FlowBody, FlowDecl, Ref, SimpleTarget, StepDecl, StepOutcomeClause,
    StepTarget, TopEntryKind,
};

use super::visibility_helpers::is_visible;
use super::{ItemLookup, PortSummary, ResolvedCatalog, SymbolKind};

pub(super) fn check_flows(catalog: &Catalog, resolved: &mut ResolvedCatalog) {
    let mut new_diags = Vec::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Flow(flow) = &entry.kind else {
                continue;
            };
            check_single_flow(resolved, ns, &cf.rel_path, flow, entry.span, &mut new_diags);
        }
    }
    resolved.diagnostics.extend(new_diags);
}

#[allow(clippy::too_many_lines)]
pub(super) fn check_single_flow(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    flow: &FlowDecl,
    span: Span,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let entry_port = resolved.resolve_port(ns, &flow.target);
    if let Some(port) = entry_port {
        if !is_visible(&port.vis, &port.ns, ns) {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_VISIBILITY_VIOLATION",
                    span,
                    format!(
                        "flow `{}` targets inaccessible port `{}`",
                        flow.name,
                        format_ref(&flow.target)
                    ),
                ),
            ));
        }
    } else if matches!(
        resolved.lookup_item(ns, &flow.target.field_path.path),
        ItemLookup::InaccessibleReexport
    ) {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_VISIBILITY_VIOLATION",
                span,
                format!(
                    "flow `{}` targets inaccessible port `{}`",
                    flow.name,
                    format_ref(&flow.target)
                ),
            ),
        ));
    } else {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_UNRESOLVED_SYMBOL",
                span,
                format!(
                    "flow `{}` targets unresolved port `{}`",
                    flow.name,
                    format_ref(&flow.target)
                ),
            ),
        ));
    }
    let has_normal_step = match &flow.body {
        FlowBody::Explicit(items) => items.iter().any(|it| !it.is_compensate),
        FlowBody::Sectioned { steps, .. } => !steps.is_empty(),
    };
    if !has_normal_step {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_EMPTY_FLOW",
                span,
                format!("flow `{}` must contain at least one normal step", flow.name),
            ),
        ));
    }
    let steps = collect_flow_steps(flow);
    let step_map: BTreeMap<&str, &StepDecl> = steps.iter().map(|s| (s.name.as_str(), *s)).collect();

    // Check hold_locks validity and external(...) ports (C4).
    for lock_span in &flow.hold_locks {
        match resolved.lookup_item(ns, &lock_span.lock) {
            ItemLookup::Found(lns, lname) => {
                if !resolved
                    .symbols
                    .get(&lns)
                    .and_then(|t| t.get(&lname))
                    .is_some_and(|s| s.kind == SymbolKind::Lock)
                {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_UNRESOLVED_SYMBOL",
                            span,
                            format!(
                                "flow `{}` hold_locks `{}` is not a lock",
                                flow.name,
                                lock_span.lock.segments.join("::")
                            ),
                        ),
                    ));
                }
            }
            ItemLookup::NotFound => {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_UNRESOLVED_SYMBOL",
                        span,
                        format!(
                            "flow `{}` holds unknown lock `{}`",
                            flow.name,
                            lock_span.lock.segments.join("::")
                        ),
                    ),
                ));
            }
            ItemLookup::InaccessibleReexport => {}
        }
        if !step_map.contains_key(lock_span.from_step.as_str()) {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNRESOLVED_SYMBOL",
                    span,
                    format!(
                        "flow `{}` hold_locks references unknown step `{}`",
                        flow.name, lock_span.from_step
                    ),
                ),
            ));
        }
        if !step_map.contains_key(lock_span.to_step.as_str()) {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNRESOLVED_SYMBOL",
                    span,
                    format!(
                        "flow `{}` hold_locks references unknown step `{}`",
                        flow.name, lock_span.to_step
                    ),
                ),
            ));
        }
        if step_map.contains_key(lock_span.from_step.as_str())
            && step_map.contains_key(lock_span.to_step.as_str())
        {
            if let Some(covered) =
                collect_span_steps(flow, &step_map, &lock_span.from_step, &lock_span.to_step)
            {
                for step_name in covered {
                    if let Some(step) = step_map.get(step_name.as_str())
                        && let Some(callee) = resolved.resolve_port(ns, &step.tail.callee)
                        && callee.has_external
                    {
                        diags.push((
                            rel_path.to_owned(),
                            Diagnostic::error(
                                "E_LOCK_HELD_ACROSS_EXTERNAL_IO",
                                span,
                                format!(
                                    "flow `{}` holds lock `{}` across external port `{}.{}` in step `{}`",
                                    flow.name,
                                    lock_span.lock.segments.join("::"),
                                    callee.comp,
                                    callee.name,
                                    step.name
                                ),
                            ),
                        ));
                    }
                }
            } else {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_INVALID_LOCK_SPAN",
                        span,
                        format!(
                            "flow `{}` hold_locks `{}` cannot reach step `{}` from `{}`",
                            flow.name,
                            lock_span.lock.segments.join("::"),
                            lock_span.to_step,
                            lock_span.from_step
                        ),
                    ),
                ));
            }
        }
    }

    // Check enforces targets exist and resolve to Invariant symbols.
    if let Some(enforces) = &flow.enforces {
        for inv_path in enforces {
            match resolved.lookup_item(ns, inv_path) {
                ItemLookup::Found(ins, iname) => {
                    if !resolved
                        .symbols
                        .get(&ins)
                        .and_then(|t| t.get(&iname))
                        .is_some_and(|s| s.kind == SymbolKind::Invariant)
                    {
                        diags.push((
                            rel_path.to_owned(),
                            Diagnostic::error(
                                "E_UNRESOLVED_SYMBOL",
                                span,
                                format!(
                                    "flow `{}` enforces `{}` which is not an invariant",
                                    flow.name,
                                    inv_path.segments.join("::")
                                ),
                            ),
                        ));
                    }
                }
                ItemLookup::NotFound => {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_UNRESOLVED_SYMBOL",
                            span,
                            format!(
                                "flow `{}` enforces unknown invariant `{}`",
                                flow.name,
                                inv_path.segments.join("::")
                            ),
                        ),
                    ));
                }
                ItemLookup::InaccessibleReexport => {}
            }
        }
    }

    // Check step outcome routing & outcome kind matching (X1, B6).
    for step in steps {
        check_step_outcomes(
            resolved, ns, rel_path, &flow.name, entry_port, step, &step_map, span, diags,
        );
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn check_step_outcomes(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    flow_name: &str,
    entry_port: Option<&PortSummary>,
    step: &StepDecl,
    step_map: &BTreeMap<&str, &StepDecl>,
    span: Span,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let mut handled_fails = BTreeSet::new();
    let mut handled_envs = BTreeSet::new();
    for clause in &step.tail.outcomes {
        match clause {
            StepOutcomeClause::PropagateFail(tags) => {
                for t in tags {
                    handled_fails.insert(t.clone());
                    if let Some(ep) = entry_port
                        && !ep.fails.contains(t)
                    {
                        diags.push((
                            rel_path.to_owned(),
                            Diagnostic::error(
                                "E_OUTCOME_KIND_MISMATCH",
                                span,
                                format!(
                                    "step `{}` propagates fail {t} not in entry port `{}` fails",
                                    step.name, ep.name
                                ),
                            ),
                        ));
                    }
                }
            }
            StepOutcomeClause::PropagateEnv(tags) => {
                for t in tags {
                    handled_envs.insert(t.clone());
                    if let Some(ep) = entry_port
                        && !ep.env.contains(t)
                    {
                        diags.push((
                            rel_path.to_owned(),
                            Diagnostic::error(
                                "E_OUTCOME_KIND_MISMATCH",
                                span,
                                format!(
                                    "step `{}` propagates env {t} not in entry port `{}` env",
                                    step.name, ep.name
                                ),
                            ),
                        ));
                    }
                }
            }
            StepOutcomeClause::OnFail(arms) => {
                for arm in arms {
                    handled_fails.insert(arm.tag.clone());
                    check_simple_target_kind(
                        entry_port,
                        &step.name,
                        &arm.target,
                        step_map,
                        rel_path,
                        span,
                        diags,
                    );
                }
            }
            StepOutcomeClause::OnEnv(arms) => {
                for arm in arms {
                    handled_envs.insert(arm.tag.clone());
                    check_simple_target_kind(
                        entry_port,
                        &step.name,
                        &arm.target,
                        step_map,
                        rel_path,
                        span,
                        diags,
                    );
                }
            }
        }
    }
    if let Some(next) = &step.tail.next {
        check_step_target(
            entry_port, &step.name, next, step_map, rel_path, span, diags,
        );
    }

    if let Some(callee) = resolved.resolve_port(ns, &step.tail.callee) {
        if !is_visible(&callee.vis, &callee.ns, ns) {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_VISIBILITY_VIOLATION",
                    span,
                    format!(
                        "flow `{flow_name}` step `{}` calls inaccessible port `{}`",
                        step.name,
                        format_ref(&step.tail.callee)
                    ),
                ),
            ));
        }
        check_unhandled_callee_outcomes(
            callee,
            flow_name,
            &step.name,
            &handled_fails,
            &handled_envs,
            rel_path,
            span,
            diags,
        );
    } else if matches!(
        resolved.lookup_item(ns, &step.tail.callee.field_path.path),
        ItemLookup::InaccessibleReexport
    ) {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_VISIBILITY_VIOLATION",
                span,
                format!(
                    "flow `{flow_name}` step `{}` calls inaccessible port `{}`",
                    step.name,
                    format_ref(&step.tail.callee)
                ),
            ),
        ));
    } else {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_UNRESOLVED_SYMBOL",
                span,
                format!(
                    "flow `{flow_name}` step `{}` calls unresolved port `{}`",
                    step.name,
                    format_ref(&step.tail.callee)
                ),
            ),
        ));
    }
}

pub(super) fn format_ref(r: &Ref) -> String {
    let mut out = r.field_path.path.segments.join("::");
    for f in &r.field_path.fields {
        out.push('.');
        out.push_str(f);
    }
    out
}

pub(super) fn check_step_target(
    entry_port: Option<&PortSummary>,
    step_name: &str,
    next: &StepTarget,
    step_map: &BTreeMap<&str, &StepDecl>,
    rel_path: &str,
    span: Span,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    match next {
        StepTarget::Simple(t) => {
            check_simple_target_kind(entry_port, step_name, t, step_map, rel_path, span, diags);
        }
        StepTarget::Conditional { arms, else_target } => {
            for (_, t) in arms {
                check_simple_target_kind(entry_port, step_name, t, step_map, rel_path, span, diags);
            }
            check_simple_target_kind(
                entry_port,
                step_name,
                else_target,
                step_map,
                rel_path,
                span,
                diags,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_unhandled_callee_outcomes(
    callee: &PortSummary,
    flow_name: &str,
    step_name: &str,
    handled_fails: &BTreeSet<String>,
    handled_envs: &BTreeSet<String>,
    rel_path: &str,
    span: Span,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    for f in &callee.fails {
        if !handled_fails.contains(f) {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNHANDLED_PORT_OUTCOME",
                    span,
                    format!(
                        "flow `{flow_name}` step `{step_name}` does not handle fail {f} from `{}.{}`",
                        callee.comp, callee.name
                    ),
                ),
            ));
        }
    }
    for e in &callee.env {
        if !handled_envs.contains(e) {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNHANDLED_PORT_OUTCOME",
                    span,
                    format!(
                        "flow `{flow_name}` step `{step_name}` does not handle env {e} from `{}.{}`",
                        callee.comp, callee.name
                    ),
                ),
            ));
        }
    }
}

pub(super) fn check_simple_target_kind(
    entry_port: Option<&PortSummary>,
    step_name: &str,
    target: &SimpleTarget,
    step_map: &BTreeMap<&str, &StepDecl>,
    rel_path: &str,
    span: Span,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    if let SimpleTarget::Step(dest) = target
        && !step_map.contains_key(dest.as_str())
    {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_UNRESOLVED_SYMBOL",
                span,
                format!("step `{step_name}` jumps to unknown step `{dest}`"),
            ),
        ));
        return;
    }
    let Some(ep) = entry_port else {
        return;
    };
    match target {
        SimpleTarget::Err(tag) if !ep.fails.contains(tag) => {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_OUTCOME_KIND_MISMATCH",
                    span,
                    format!(
                        "step `{step_name}` returns err({tag}) which is not in entry port `{}` fails",
                        ep.name
                    ),
                ),
            ));
        }
        SimpleTarget::Env(tag) if !ep.env.contains(tag) => {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_OUTCOME_KIND_MISMATCH",
                    span,
                    format!(
                        "step `{step_name}` returns env({tag}) which is not in entry port `{}` env",
                        ep.name
                    ),
                ),
            ));
        }
        _ => {}
    }
}

pub fn collect_flow_steps(flow: &FlowDecl) -> Vec<&StepDecl> {
    match &flow.body {
        FlowBody::Explicit(items) => items.iter().map(|i| &i.step).collect(),
        FlowBody::Sectioned { steps, compensate } => {
            let mut out: Vec<&StepDecl> = steps.iter().collect();
            if let Some(CompensateSection::Steps(cs)) = compensate {
                out.extend(cs.iter());
            }
            out
        }
    }
}

pub fn build_flow_step_adj<'a>(
    flow: &'a FlowDecl,
    step_map: &BTreeMap<&'a str, &'a StepDecl>,
    stop_step: Option<&str>,
) -> BTreeMap<&'a str, BTreeSet<&'a str>> {
    let mut fallthrough: BTreeMap<&'a str, &'a str> = BTreeMap::new();
    match &flow.body {
        FlowBody::Sectioned { steps, .. } => {
            for pair in steps.windows(2) {
                fallthrough.insert(pair[0].name.as_str(), pair[1].name.as_str());
            }
        }
        FlowBody::Explicit(items) => {
            let normal: Vec<&StepDecl> = items
                .iter()
                .filter(|it| !it.is_compensate)
                .map(|it| &it.step)
                .collect();
            for pair in normal.windows(2) {
                fallthrough.insert(pair[0].name.as_str(), pair[1].name.as_str());
            }
        }
    }

    let mut adj: BTreeMap<&'a str, BTreeSet<&'a str>> = BTreeMap::new();
    for (&name, &step) in step_map {
        if stop_step == Some(name) {
            continue;
        }
        let mut targets: Vec<&'a str> = Vec::new();
        match &step.tail.next {
            Some(StepTarget::Simple(SimpleTarget::Step(n))) => targets.push(n.as_str()),
            Some(StepTarget::Conditional { arms, else_target }) => {
                for (_, t) in arms {
                    if let SimpleTarget::Step(n) = t {
                        targets.push(n.as_str());
                    }
                }
                if let SimpleTarget::Step(n) = else_target {
                    targets.push(n.as_str());
                }
            }
            Some(StepTarget::Simple(_)) => {}
            None => {
                if let Some(&next_name) = fallthrough.get(name) {
                    targets.push(next_name);
                }
            }
        }
        for clause in &step.tail.outcomes {
            if let StepOutcomeClause::OnFail(arms) | StepOutcomeClause::OnEnv(arms) = clause {
                for arm in arms {
                    if let SimpleTarget::Step(n) = &arm.target {
                        targets.push(n.as_str());
                    }
                }
            }
        }
        for target in targets {
            if step_map.contains_key(target) {
                adj.entry(name).or_default().insert(target);
            }
        }
    }
    adj
}

pub fn collect_span_steps(
    flow: &FlowDecl,
    step_map: &BTreeMap<&str, &StepDecl>,
    from_step: &str,
    to_step: &str,
) -> Option<Vec<String>> {
    if !step_map.contains_key(from_step) || !step_map.contains_key(to_step) {
        return None;
    }
    let adj = build_flow_step_adj(flow, step_map, Some(to_step));
    let mut rev_adj: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (&from, nexts) in &adj {
        for &target in nexts {
            rev_adj.entry(target).or_default().insert(from);
        }
    }

    let mut fwd: BTreeSet<&str> = BTreeSet::new();
    let mut stack = vec![from_step];
    while let Some(cur) = stack.pop() {
        if !fwd.insert(cur) || cur == to_step {
            continue;
        }
        if let Some(nexts) = adj.get(cur) {
            for &n in nexts {
                stack.push(n);
            }
        }
    }
    if !fwd.contains(to_step) {
        return None;
    }

    let mut bwd: BTreeSet<&str> = BTreeSet::new();
    let mut rstack = vec![to_step];
    while let Some(cur) = rstack.pop() {
        if !bwd.insert(cur) {
            continue;
        }
        if let Some(prevs) = rev_adj.get(cur) {
            for &p in prevs {
                rstack.push(p);
            }
        }
    }

    Some(fwd.intersection(&bwd).map(|s| (*s).to_owned()).collect())
}
