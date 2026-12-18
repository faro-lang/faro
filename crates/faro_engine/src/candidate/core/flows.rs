//! Channel-specific propagation through steps and nested block handlers.
use super::{Actor, Context, Effective, Facts, File, Lowered, Mark, Retry, Signature, edges};
use crate::{
    candidate::{activation::field_mark, destination::Data, parameters::Scalar},
    check::e0_resolve::{
        flows::CONFLICT,
        flows_cfg::{FlatFlowIndex, collect_flat_flow},
    },
};
use faro_syntax::syntax::{
    ast_flow::{CatchAction, CatchBlock, FlowDecl, ScopedBlock, StepTransfer, TerminalTransfer},
    authored::{NodeId, Role},
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Body<'a> {
    pub flow: &'a FlowDecl,
    pub file: &'a File<'a>,
    pub node: NodeId,
}

struct Failure<'a> {
    tag: &'a str,
    environment: bool,
    origin: Mark,
    channel: Mark,
}

struct Routing<'a> {
    file: &'a File<'a>,
    entry: &'a Signature,
    target: Mark,
    flat: &'a FlatFlowIndex<'a>,
}
impl Routing<'_> {
    fn terminal(&self, ctx: &mut Context<'_>, at: &Mark, end: &TerminalTransfer) {
        let code = match end {
            TerminalTransfer::ReturnOk(None) if self.entry.output => "E_TYPE_MISMATCH",
            TerminalTransfer::ReturnLogicErr(tag) if !self.entry.logic.contains_key(tag) => {
                "E_UNHANDLED_PORT_OUTCOME"
            }
            TerminalTransfer::ReturnEnvErr(tag) if !self.entry.env.contains_key(tag) => {
                "E_UNHANDLED_PORT_OUTCOME"
            }
            TerminalTransfer::Goto(to)
                if !self.flat.label_to_entry_step.contains_key(to.as_str()) =>
            {
                "E_UNRESOLVED_SYMBOL"
            }
            _ => return,
        };
        ctx.error(at, code, [self.target.clone()]);
    }
    fn transfer(&self, ctx: &mut Context<'_>, at: &Mark, t: Option<&StepTransfer>) {
        match t {
            Some(StepTransfer::IfElse {
                branches,
                else_branch,
            }) => {
                for (_, end) in branches {
                    self.terminal(ctx, at, end);
                }
                self.terminal(ctx, at, else_branch);
            }
            Some(StepTransfer::Terminal(end)) => self.terminal(ctx, at, end),
            None => {}
        }
    }
    fn route<'a>(
        &self,
        ctx: &mut Context<'_>,
        site: &Mark,
        catch: Option<&CatchBlock>,
        mut failures: Vec<Failure<'a>>,
        outer: &[&ScopedBlock],
        pending: &mut BTreeMap<usize, Vec<Failure<'a>>>,
    ) {
        let mut handled = BTreeMap::new();
        for arm in catch.iter().flat_map(|c| &c.arms) {
            let at = self.file.mark(arm.span);
            for tag in &arm.tags {
                if let Some(first) = handled.insert(tag.as_str(), at.clone()) {
                    ctx.error(&at, "E_DUPLICATE_OUTCOME_TAG", [first, site.clone()]);
                    continue;
                }
                let mut found = false;
                for f in failures.iter().filter(|f| f.tag == tag) {
                    found = true;
                    let channel = if f.environment {
                        &self.entry.env
                    } else {
                        &self.entry.logic
                    };
                    if matches!(arm.action, CatchAction::Rethrow) && !channel.contains_key(tag) {
                        ctx.error(
                            &at,
                            "E_UNHANDLED_PORT_OUTCOME",
                            [f.channel.clone(), self.target.clone()],
                        );
                        break;
                    }
                }
                if !found {
                    ctx.error(
                        &at,
                        "E_UNKNOWN_OUTCOME_TAG",
                        [site.clone(), self.target.clone()],
                    );
                }
            }
            if let CatchAction::Transfer(end) = &arm.action {
                self.terminal(ctx, &at, end);
            }
        }
        failures.retain(|f| !handled.contains_key(f.tag));
        if let Some(parent) = outer.last() {
            pending.entry(parent.span.end).or_default().extend(failures);
        } else {
            for f in failures {
                ctx.error(
                    &f.origin,
                    "E_UNHANDLED_PORT_OUTCOME",
                    [f.channel, self.target.clone()],
                );
            }
        }
    }
}

fn retry(ctx: &mut Context<'_>, l: &Lowered, r: &Retry, site: &Mark, available: &BTreeSet<&str>) {
    let Some(field) = r
        .source
        .and_then(|i| l.sites.get(i))
        .and_then(|(_, s)| s.field("on"))
    else {
        return;
    };
    let mut seen = BTreeMap::new();
    for (i, tag) in r.tags.iter().enumerate() {
        let at = field.operands.get(i).unwrap_or(site);
        if let Some(first) = seen.insert(tag, at) {
            ctx.reject(
                &field.source,
                at,
                "E_DUPLICATE_OUTCOME_TAG",
                [first.clone(), site.clone()],
            );
        } else if !available.contains(tag.as_str()) {
            ctx.reject(&field.source, at, "E_UNKNOWN_OUTCOME_TAG", [site.clone()]);
        }
    }
}

fn policy(l: &Lowered, source: Option<usize>) -> Retry {
    let Some((_, settings)) = source.and_then(|i| l.sites.get(i)) else {
        return Retry {
            source: None,
            tags: vec![],
            attempts: 1,
        };
    };
    let tags = match settings.get("on") {
        Some(Data::Tags(tags)) => tags.clone(),
        _ => vec![],
    };
    let attempts = match settings.get("max_attempts") {
        Some(Data::Scalar(Scalar::Int(n))) => *n,
        _ => 2,
    };
    Retry {
        source,
        tags,
        attempts,
    }
}

#[derive(Default)]
struct Handlers<'a> {
    pending: BTreeMap<usize, Vec<Failure<'a>>>,
    eligible: BTreeMap<usize, BTreeSet<&'a str>>,
    policies: BTreeMap<usize, Retry>,
}
struct Steps<'a> {
    nodes: &'a BTreeMap<usize, NodeId>,
    source: &'a dyn Fn(&usize) -> Option<usize>,
    signatures: &'a BTreeMap<crate::candidate::identity::DeclId, Signature>,
}
impl<'a> Handlers<'a> {
    fn steps(
        &mut self,
        ctx: &mut Context<'_>,
        l: &Lowered,
        e: &Effective,
        actor: &mut Actor,
        routing: &Routing<'_>,
        steps: &Steps<'a>,
    ) {
        let file = routing.file;
        for info in &routing.flat.steps {
            let step = info.step;
            let Some(&node) = steps.nodes.get(&step.span.end) else {
                continue;
            };
            let at = file.node(file.child(node, Role::FieldPath));
            let Some(port) = ctx.reference(&at) else {
                continue;
            };
            let Some(sig) = steps.signatures.get(port) else {
                continue;
            };
            actor.port(ctx, e, l, port, &at);
            if sig.output && step.bind.is_none() {
                ctx.error(&at, "E_UNBOUND_STEP_OUTPUT", ctx.mark(port));
            }
            let direct = (steps.source)(&step.span.end);
            let inherited = info
                .enclosing_blocks
                .iter()
                .rev()
                // Transaction retries cover the transaction itself. They
                // neither replace nor invalidate a lexical lock retry.
                .filter(|b| !info.enclosing_txns.contains(&&b.target))
                .find_map(|b| (steps.source)(&b.span.end).map(|s| (b.span.end, s)));
            let mut r = policy(l, direct);
            if direct.is_some() {
                retry(
                    ctx,
                    l,
                    &r,
                    &at,
                    &sig.env.keys().map(String::as_str).collect(),
                );
            } else if let Some((end, s)) = inherited {
                r = policy(l, Some(s));
                self.eligible
                    .entry(end)
                    .or_default()
                    .extend(sig.env.keys().map(String::as_str));
            }
            self.policies.insert(step.span.end, r);
            let failures = [(true, &sig.env), (false, &sig.logic)]
                .into_iter()
                .flat_map(|(environment, channel)| {
                    channel.iter().map(move |(tag, m)| (tag, m, environment))
                })
                .map(|(tag, m, environment)| Failure {
                    tag,
                    environment,
                    origin: at.clone(),
                    channel: m.clone(),
                })
                .collect();
            routing.route(
                ctx,
                &at,
                step.catch.as_ref(),
                failures,
                &info.enclosing_blocks,
                &mut self.pending,
            );
            routing.transfer(ctx, &file.mark(step.span), step.transfer.as_ref());
        }
    }
}
pub(super) fn check(
    ctx: &mut Context<'_>,
    l: &Lowered,
    e: &Effective,
    facts: &mut Facts,
    actor: &mut Actor,
    body: &Body<'_>,
) {
    let file = body.file;
    let flat = collect_flat_flow(body.flow);
    let nodes = crate::candidate::calls::flow_nodes(file, body.node);
    let Some(entry) = facts.signatures.get(&actor.target) else {
        return;
    };
    let Some(target) = ctx.mark(&actor.target) else {
        return;
    };
    let routing = Routing {
        file,
        entry,
        target,
        flat: &flat,
    };
    if !flat.steps.iter().any(|s| !s.in_compensate) {
        ctx.error(
            &file.node(body.node),
            "E_EMPTY_FLOW",
            [routing.target.clone()],
        );
    }
    let id = &actor.flow.clone();

    let mut blocks = BTreeMap::new();
    let source = |end: &usize| {
        nodes
            .get(end)
            .and_then(|n| e.occurrences.get(&(id.namespace.clone(), *n)))
            .copied()
    };

    let mut collected = Handlers::default();
    collected.steps(
        ctx,
        l,
        e,
        actor,
        &routing,
        &Steps {
            nodes: &nodes,
            source: &source,
            signatures: &facts.signatures,
        },
    );
    let Handlers {
        mut pending,
        mut policies,
        mut eligible,
    } = collected;
    for info in flat.blocks.iter().rev() {
        let b = info.block;
        let end = b.span.end;
        let Some(&node) = nodes.get(&end) else {
            continue;
        };
        let at = file.node(file.child(node, Role::FieldPath));
        let Some(resource) = ctx.reference(&at) else {
            continue;
        };
        blocks.insert(end, resource.clone());
        let mut failures = pending.remove(&end).unwrap_or_default();
        let mut available = eligible.remove(&end).unwrap_or_default();
        if info.is_transaction {
            if e.get(resource).values.contains_key("isolation")
                && actor.choose(ctx, e, resource, &at, resource, "isolation")
            {
                let channel =
                    field_mark(ctx, e, resource, "isolation").unwrap_or_else(|| at.clone());
                failures.push(Failure {
                    tag: CONFLICT,
                    environment: true,
                    origin: file.mark(b.span),
                    channel,
                });
            }
            actor.choose(ctx, e, resource, &at, resource, "commit_outcome");
            available.extend(failures.iter().filter(|f| f.environment).map(|f| f.tag));
        }
        let r = policy(l, source(&end));
        retry(ctx, l, &r, &at, &available);
        policies.insert(end, r);
        routing.route(
            ctx,
            &at,
            b.catch.as_ref(),
            failures,
            &info.enclosing_blocks,
            &mut pending,
        );
        routing.transfer(ctx, &file.mark(b.span), b.transfer.as_ref());
    }
    facts.blocks.insert(id.clone(), blocks);
    facts.retries.insert(id.clone(), policies);
    edges::locks(ctx, facts, e, l, body, &flat, id);
}
