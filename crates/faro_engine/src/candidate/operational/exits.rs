//! Every incoming assignment is an independent exit obligation.
use super::{
    Claim, Domain, Engine, Eval, Value, channels, domains, evidence, limits,
    paths::{Alternative, Frame},
    values::{MISSING, Result, THEORY},
};
use crate::check::{
    e0_resolve::{collect::returns, flows_cfg::collect_flat_flow},
    e3::{explore::ExitKind, model::operational::Channel},
};
use faro_syntax::syntax::{
    ast::TopEntryKind,
    ast_flow::{CatchAction, StepTransfer, TerminalTransfer as Terminal},
};
impl Engine<'_> {
    #[allow(clippy::too_many_lines)]
    pub fn exit(&mut self, frame: &Frame<'_>, alt: &Alternative, exit: &ExitKind) -> Result<()> {
        if *exit == ExitKind::Crashed {
            return Ok(());
        }
        let flow = frame.flow;
        let target = &self.input.facts.actors[flow].target;
        let port = &self.ctx.declarations.ports[target];
        let d = &self.ctx.declarations.entries[flow];
        let TopEntryKind::Flow(decl) = &d.body.kind else {
            unreachable!()
        };
        let flat = collect_flat_flow(decl);
        let info = flat.steps.get(frame.pc).ok_or(MISSING)?;
        let mut scope_end = None;
        let mut site = alt.site.clone();
        let mut term = None;
        let mut transfer_site = None;
        let mut handler = None;
        match &alt.choice.channel {
            Channel::Ok => {
                if let Some((transfer, scope)) = info
                    .step
                    .transfer
                    .as_ref()
                    .map(|t| (t, info.step.span))
                    .or_else(|| {
                        info.enclosing_blocks
                            .iter()
                            .rev()
                            .find_map(|b| b.transfer.as_ref().map(|t| (t, b.span)))
                    })
                {
                    scope_end = Some(scope.end);
                    if self.report.directions.edition.actors() {
                        let offset = match transfer {
                            StepTransfer::Terminal(_) => 0,
                            StepTransfer::IfElse { branches, .. } => {
                                branches.len().saturating_sub(alt.arm)
                            }
                        };
                        transfer_site = terminal_site(d.file, scope, offset);
                    }
                    term = Some(match transfer {
                        StepTransfer::Terminal(t) => t,
                        StepTransfer::IfElse {
                            branches,
                            else_branch,
                        } => branches.get(alt.arm).map_or(else_branch, |(_, t)| t),
                    });
                }
            }
            Channel::Logic(tag) | Channel::Environment(tag) => {
                let step = info.step.catch.as_ref();
                if let Some(arm) = std::iter::once(step.filter(|_| !alt.boundary_error))
                    .chain(
                        info.enclosing_blocks
                            .iter()
                            .rev()
                            .skip_while(|b| {
                                alt.boundary_error
                                    && self.report.directions.edition.actors()
                                    && !info.enclosing_txns.contains(&&b.target)
                            })
                            .map(|b| b.catch.as_ref()),
                    )
                    .chain(std::iter::once(step.filter(|_| {
                        alt.boundary_error && !self.report.directions.edition.actors()
                    })))
                    .flatten()
                    .flat_map(|c| &c.arms)
                    .find(|arm| arm.tags.contains(tag))
                {
                    site.mark = d.file.mark(arm.span);
                    handler = Some(site.mark.clone());
                    if self.report.directions.edition.actors() {
                        transfer_site = terminal_site(d.file, arm.span, 0);
                    }
                    if let CatchAction::Transfer(t) = &arm.action {
                        term = Some(t);
                    } else if let Some(token) = d.file.doc.source.tokens.iter().find(|t| {
                        t.text == "rethrow"
                            && t.span.start >= arm.span.start
                            && t.span.end <= arm.span.end
                    }) {
                        site.mark = d.file.mark(token.span);
                    }
                }
            }
        }
        if let Some(mark) = transfer_site {
            let at = mark.location;
            let events = &mut self.report.events;
            events.exits.insert(
                events.edges.len(),
                crate::check::e3::model::checked::Occurrence {
                    owner: flow.clone(),
                    site: (at.path, at.span.start, at.span.end),
                },
            );
        }
        let mut owner = Claim::Safety(flow.clone());
        let value = if let (ExitKind::Ok, Some(Terminal::ReturnOk(Some(e)))) = (exit, term) {
            let index = self.flow_reads(flow)?;
            site.mark = index
                .terminal(
                    scope_end,
                    alt.arm,
                    handler.as_ref().map(|m| m.location.span.start),
                )?
                .clone();
            if let Some(exact) = self
                .report
                .owners
                .returns
                .get(&(flow.clone(), site.mark.location.span.start))
            {
                owner = exact.clone();
            }
            let reads = index.returned(&site.mark, frame.pc, alt.choice.channel == Channel::Ok)?;
            Some((e, reads))
        } else {
            None
        };
        self.report.reach(&owner);
        let domain = if *exit == ExitKind::Ok {
            limits::measured(0, domains::measured_output(self.ctx, target, limits::SLOTS))?.0
        } else {
            Domain::Void
        };
        let wanted = match exit {
            ExitKind::Ok => Channel::Ok,
            ExitKind::LogicErr(t) => Channel::Logic(t.clone()),
            ExitKind::EnvErr(t) => Channel::Environment(t.clone()),
            ExitKind::Crashed => unreachable!(),
        };
        let condition = channels(port.body).into_iter().find(|(c, _)| c == &wanted);
        let exit_view = self.scoped(flow, frame.machines);
        let mut failed = false;
        for w in &alt.space {
            let eval = Eval {
                input: &w.inputs,
                world: w,
                result: None,
                machines: &exit_view,
            };
            let supplied = value
                .as_ref()
                .map(|(e, reads)| eval.observed_in(e, reads, &mut |_| {}))
                .transpose()
                .map(|v| v.unwrap_or(Value::Void));
            let invocation = Eval {
                machines: &w.invocation,
                ..eval
            };
            let guard = condition
                .as_ref()
                .map_or(Ok(false), |(_, g)| invocation.holds(*g));
            let mut gaps = vec![];
            let mut invalid = false;
            let result = match supplied {
                Ok(v) if *exit == ExitKind::Ok => Some(match v.bind(&domain) {
                    Ok(v) => v,
                    Err(v) => {
                        invalid = true;
                        v
                    }
                }),
                Ok(v) => Some(v),
                Err(r) => {
                    gaps.push((r, None));
                    None
                }
            };
            match guard {
                Err(r) => gaps.push((r, None)),
                Ok(false) => invalid = result.is_some(),
                Ok(true) if !invalid && *exit == ExitKind::Ok && result.is_some() => {
                    let checked = (Eval {
                        result: result.as_ref(),
                        ..invocation
                    })
                    .holds(port.body.body.as_ref().and_then(|b| b.ensures.as_ref()));
                    match checked {
                        Ok(valid) => invalid = !valid,
                        Err(r) => gaps.push((r, evidence::contracts::expression(port, true))),
                    }
                }
                Ok(true) => {}
            }
            let complete = gaps.is_empty();
            for (r, mark) in gaps {
                self.report.conditions.push((
                    site.clone(),
                    "exit",
                    w.inputs.clone(),
                    result.clone(),
                    Err(r.clone()),
                ));
                let mut origin = site.clone();
                if let Some(mark) = mark {
                    origin.related = vec![site.mark.clone()];
                    origin.mark = mark;
                }
                super::dependencies::omit(
                    &mut self.report,
                    self.input,
                    &site.family.as_ref().ok_or(THEORY)?.0,
                    Some(frame.model),
                    &origin,
                    &r,
                );
            }
            if complete || invalid {
                self.report.conditions.push((
                    site.clone(),
                    "exit",
                    w.inputs.clone(),
                    result.clone(),
                    Ok(!invalid),
                ));
            }
            if invalid && !failed {
                failed = true;
                let mut site = site.clone();
                self.report
                    .check(&owner, &site, "bad_return", w.inputs.clone(), result);
                let mut related = vec![];
                if *exit == ExitKind::Ok {
                    if port.body.body.as_ref().is_some_and(|b| b.ensures.is_some()) {
                        related.extend(evidence::contracts::expression(port, true));
                    }
                    related.extend(self.output_type(target));
                    if matches!(owner, Claim::Return(..)) {
                        related.extend(
                            handler
                                .clone()
                                .or_else(|| self.prior(&site))
                                .or_else(|| self.callee(&site)),
                        );
                    }
                } else {
                    if handler.is_none()
                        && let Some(at) = site
                            .step
                            .as_ref()
                            .and_then(|step| self.extent(step, "return", None))
                    {
                        site.mark = at;
                    }
                    if let Some(r) = returns(port.body) {
                        let outcome=r.logic_err.iter().chain(&r.env_err).flatten().find(|o|matches!(&wanted,Channel::Logic(t)|Channel::Environment(t) if t==&o.tag));
                        related.extend(outcome.and_then(|o| self.condition(target, o.span)));
                    }
                }
                self.report
                    .fail(&owner, &site, "E_CONTRACT_MISMATCH", related);
            }
        }
        Ok(())
    }
}

/// The checked transfer is the final production of its lexical scope. Count
/// backwards over its arms so nested catches and earlier steps cannot alias it.
fn terminal_site(
    file: &crate::candidate::identity::File<'_>,
    scope: faro_syntax::diag::Span,
    offset: usize,
) -> Option<super::Mark> {
    use faro_syntax::syntax::token::TokenKind;
    let tokens = &file.doc.source.tokens;
    let (begin, head) = tokens
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, t)| {
            t.span.start >= scope.start
                && t.span.end <= scope.end
                && matches!(
                    t.kind,
                    TokenKind::KwGoto | TokenKind::KwReturn | TokenKind::KwRethrow
                )
        })
        .nth(offset)?;
    if head.kind == TokenKind::KwRethrow {
        return Some(file.mark(head.span));
    }
    if head.kind != TokenKind::KwReturn {
        return None;
    }
    let mut depth = 0usize;
    for token in &tokens[begin..] {
        if token.span.end > scope.end {
            return None;
        }
        match token.kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(file.mark(head.span.merge(token.span)));
                }
            }
            _ => {}
        }
    }
    None
}
