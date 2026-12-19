//! Source provenance and feasible control facts for checked E2 obligations.
use super::{
    CheckedModel, Claim, Conclusion, Context, DeclId, Mark, Method, Outcome, Reason, SmtSolver,
    Trigger, Witness,
};
use crate::{
    candidate::{calls::bounds, receivers::Decl},
    check::{
        e0_resolve::{
            collect::returns,
            flows_cfg::{build_flow_step_adj, collect_flat_flow, first_step_in_items},
        },
        e2_interval::checked::{self, Constraint, Path},
    },
};
use faro_syntax::syntax::{
    ast::{PortDecl, TopEntryKind},
    authored::Role,
};
use std::collections::BTreeSet;

/// Exact signature, actuals, application site, predicates and path guards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::candidate) struct Contract {
    pub signature: DeclId,
    pub site: Mark,
    pub arguments: Vec<Mark>,
    pub constraints: Vec<Mark>,
    pub guards: Vec<Mark>,
    pub method: Method,
}
impl Contract {
    const fn focus(&self) -> Option<&Constraint> {
        match &self.method {
            Method::Call { focus, .. } => focus.as_ref(),
            _ => None,
        }
    }

    /// The failing argument is determined by the constraint before substitution.
    pub(super) fn primary(&self) -> &Mark {
        let ordinal = match self.focus() {
            Some(Constraint::Parameter(i)) => Some(i),
            Some(Constraint::Predicate { operands, .. }) => operands.first(),
            None => None,
        };
        ordinal
            .and_then(|i| self.arguments.get(*i))
            .unwrap_or(&self.site)
    }
    fn related(&self) -> Vec<Mark> {
        let mut related = match self.focus() {
            Some(Constraint::Parameter(i)) => self
                .constraints
                .get(*i)
                .into_iter()
                .cloned()
                .collect::<Vec<_>>(),
            Some(Constraint::Predicate { operands, .. }) => {
                let mut sites = self
                    .constraints
                    .last()
                    .into_iter()
                    .cloned()
                    .collect::<Vec<_>>();
                let mut seen = BTreeSet::new();
                for &i in operands {
                    if !seen.insert(i) {
                        continue;
                    }
                    if self.arguments.get(i) != Some(self.primary()) {
                        sites.extend(self.arguments.get(i).cloned());
                    }
                    sites.extend(self.constraints.get(i).cloned());
                }
                sites
            }
            None => self.constraints.clone(),
        };
        related.extend(self.guards.iter().cloned());
        related
    }
}
pub(in crate::candidate) fn expression(port: &Decl<'_, PortDecl>, last: bool) -> Option<Mark> {
    let d = port.file;
    let body = d.child(port.node, Role::PortBody);
    let mut expressions = d.children(body, Role::Expression);
    let id = if last {
        expressions.last()
    } else {
        expressions.next()
    }?;
    Some(d.node(id))
}
fn predecessors<'a>(
    adj: &std::collections::BTreeMap<&'a str, BTreeSet<&'a str>>,
    step: &'a str,
) -> BTreeSet<&'a str> {
    let mut ancestors = BTreeSet::from([step]);
    let mut reverse = std::collections::BTreeMap::<_, Vec<_>>::new();
    for (&from, edges) in adj {
        for &to in edges {
            reverse.entry(to).or_default().push(from);
        }
    }
    let mut pending = vec![step];
    while let Some(to) = pending.pop() {
        for &from in reverse.get(to).into_iter().flatten() {
            if ancestors.insert(from) {
                pending.push(from);
            }
        }
    }
    ancestors
}

fn call(input: &CheckedModel, ctx: &Context<'_>, step: &DeclId) -> Option<(Conclusion, Contract)> {
    let call = input.lowered.calls.iter().find(|c| c.step == *step)?;
    let id = step.parent()?;
    let d = ctx.declarations.entries.get(&id)?;
    let TopEntryKind::Flow(flow) = &d.body.kind else {
        return None;
    };
    let flat = collect_flat_flow(flow);
    let first = first_step_in_items(&flow.steps.as_ref()?.items)?;
    let adj = build_flow_step_adj(flow, &flat);
    let mut work = vec![first];
    let mut reachable = BTreeSet::new();
    while let Some(next) = work.pop() {
        // A back edge reached only after this call cannot guard its first execution.
        if reachable.insert(next) && next != step.name() {
            work.extend(adj.get(next).into_iter().flatten().copied());
        }
    }
    let row = flat.steps.iter().find(|r| r.step.name == step.name())?;
    let entry = ctx
        .declarations
        .ports
        .get(&input.facts.actors.get(&id)?.target)?;
    let callee = ctx.declarations.ports.get(&call.target)?;
    let mut guards = vec![];
    if entry
        .body
        .body
        .as_ref()
        .is_some_and(|b| b.requires.is_some())
    {
        guards.push(expression(entry, false)?);
    }
    let ancestors = predecessors(&adj, &row.step.name);
    let entry_types = bounds::params(ctx, &input.facts.actors.get(&id)?.target);
    let seed = checked::seed(entry.body, &entry_types);
    for s in &flat.steps {
        if (s.step.transfer.is_some() || s.step.catch.is_some())
            && (ancestors.contains(s.step.name.as_str())
                || (!reachable.contains(row.step.name.as_str())
                    && s.step.span.end <= row.step.span.start))
            && s.step.name != row.step.name
            && reachable.contains(s.step.name.as_str())
        {
            guards.push(d.file.mark(s.step.span));
        }
    }
    let path = if !reachable.contains(row.step.name.as_str()) || seed == Path::Unreachable {
        Path::Unreachable
    } else if row.step.name == first
        && entry.body.params.is_empty()
        && guards.is_empty()
        && row.enclosing_blocks.is_empty()
        && input.drivers(&id).is_empty()
    {
        Path::Admitted
    } else {
        Path::Unsettled
    };
    let args = call
        .actuals
        .iter()
        .zip(&row.step.args)
        .map(|((i, _), arg)| (*i, &arg.value))
        .collect::<Vec<_>>();
    let mut constraints = vec![];
    for &(i, _) in &args {
        constraints.push(callee.file.mark(callee.body.params.get(i)?.span));
    }
    if callee
        .body
        .body
        .as_ref()
        .is_some_and(|b| b.requires.is_some())
    {
        constraints.push(expression(callee, false)?);
    }
    let (result, method) = checked::call(
        entry.body,
        callee.body,
        &args,
        path,
        entry_types,
        &bounds::params(ctx, &call.target),
    );
    Some((
        result,
        Contract {
            signature: call.target.clone(),
            site: call.site.clone(),
            arguments: call.actuals.iter().map(|(_, m)| m.clone()).collect(),
            constraints,
            guards,
            method,
        },
    ))
}
fn result(
    ctx: &Context<'_>,
    port: &DeclId,
    solver: &mut dyn SmtSolver,
) -> Option<(Conclusion, Contract)> {
    let d = ctx.declarations.ports.get(port)?;
    let ok = returns(d.body)?.ok.as_ref()?;
    let (result, method) = checked::realizability(
        d.body,
        &bounds::params(ctx, port),
        bounds::result(ctx, port)?,
        solver,
    );
    let mut guards = vec![];
    if d.body.body.as_ref()?.requires.is_some() {
        guards.push(expression(d, false)?);
    }
    Some((
        result,
        Contract {
            signature: port.clone(),
            site: expression(d, true)?,
            arguments: vec![],
            constraints: vec![d.file.mark(ok.span)],
            guards,
            method,
        },
    ))
}
fn returned(
    input: &CheckedModel,
    ctx: &Context<'_>,
    flow: &DeclId,
    offset: usize,
) -> Option<(Conclusion, Contract)> {
    let exit = bounds::exits(ctx, flow)
        .into_iter()
        .find(|e| e.mark.location.span.start == offset)?;
    let target = &input.facts.actors.get(flow)?.target;
    let entry = ctx.declarations.ports.get(target)?;
    let ok = returns(entry.body)?.ok.as_ref()?;
    let params = bounds::params(ctx, target);
    let mut path = Path::Unsettled;
    let mut guards = vec![exit.guard];
    if let Some(step) = exit
        .step
        .and_then(|name| input.graph.source.table.member(flow, name))
    {
        let (precondition, proof) = call(input, ctx, step)?;
        // A reachable invocation establishes no successful continuation if
        // its own input contract failed or is still unsettled.
        if precondition != Conclusion::Proved {
            guards.extend(proof.constraints.iter().cloned());
        }
        guards.extend(proof.guards);
        let port = ctx.declarations.ports.get(&proof.signature)?;
        let body = port.body.body.as_ref();
        let sig = input.facts.signatures.get(&proof.signature)?;
        let plain = body.is_none_or(|b| b.requires.is_none() && b.ensures.is_none())
            && sig.env.is_empty()
            && sig.logic.is_empty()
            && returns(port.body).is_none_or(|r| {
                r.ok.as_ref().is_some_and(|ok| ok.guard.is_none())
                    && bounds::result(ctx, &proof.signature).is_some_and(|t| checked::inhabited(&t))
            })
            && !sig.external
            && ["reads", "writes", "acquires", "releases"].iter().all(|k| {
                input
                    .effective
                    .get(&proof.signature)
                    .resources(k)
                    .is_empty()
            })
            && !input
                .effective
                .get(&proof.signature)
                .producers
                .contains_key("atomic")
            && !ctx.declarations.machines.values().any(|d| {
                ctx.within(&d.file.mark(d.body.span))
                    .any(|p| p == &proof.signature)
            });
        if let Method::Call { path: p, .. } = proof.method
            && (p == Path::Unreachable
                || (precondition == Conclusion::Proved
                    && exit.unconditional
                    && plain
                    && ok.guard.is_none()))
        {
            path = p;
        }
    }
    let (result, method) =
        checked::check_return(&params, bounds::result(ctx, target)?, exit.value, path);
    Some((
        result,
        Contract {
            signature: target.clone(),
            site: exit.mark.clone(),
            arguments: vec![exit.mark],
            constraints: vec![entry.file.mark(ok.span)],
            guards,
            method,
        },
    ))
}

pub(super) fn check(
    input: &CheckedModel,
    ctx: &Context<'_>,
    claim: &Claim,
    solver: &mut dyn SmtSolver,
) -> Outcome {
    let call_claim = matches!(claim, Claim::Call(_));
    let evidence = if let Claim::Return(id, offset) = claim {
        returned(input, ctx, id, *offset)
    } else if call_claim {
        call(input, ctx, claim.operation())
    } else {
        result(ctx, claim.operation(), solver)
    };
    let Some((result, contract)) = evidence else {
        return Outcome::unknown(Reason::MissingEvidence("contract"));
    };
    let mut reasons = BTreeSet::new();
    let mut witnesses = vec![];
    let trigger = match result {
        // Universal containment discharges the conditional obligation without
        // establishing that the call itself executes.
        Conclusion::Proved
            if matches!(
                contract.method,
                Method::Call {
                    path: Path::Unsettled,
                    ..
                }
            ) =>
        {
            Trigger::Undetermined
        }
        Conclusion::Proved => Trigger::Reached,
        Conclusion::Unreachable => Trigger::Unreachable,
        Conclusion::Unresolved => {
            reasons.insert(match &contract.method {
                Method::Query { .. } => Reason::MissingEvidence("solver"),
                _ => Reason::MissingEvidence("feasibility"),
            });
            Trigger::Undetermined
        }
        Conclusion::Violated => {
            let code = if call_claim {
                "E_REQUIRES_VIOLATED"
            } else {
                "E_CONTRACT_MISMATCH"
            };
            witnesses.push(Witness {
                code,
                primary: contract.primary().clone(),
                related: contract.related(),
                runtime: None,
            });
            Trigger::Reached
        }
    };
    let mut out = Outcome::finish(trigger, witnesses, reasons);
    out.contract = Some(contract);
    out
}
