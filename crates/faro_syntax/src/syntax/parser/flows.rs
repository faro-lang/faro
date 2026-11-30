//! Flow, step, target, outcome, and macro call parsing.

use crate::syntax::ast::{
    CallArg, CompensateSection, ExplicitFlowItem, FlowBody, FlowDecl, FlowMode, LockSpan,
    MacroBodyItem, MacroCall, OutcomeArm, SimpleTarget, StepDecl, StepOutcomeClause, StepTail,
    StepTarget,
};
use crate::syntax::token::TokenKind;

use super::{PResult, Parser, is_macro_body_sync, is_step_sync};

impl Parser {
    pub(super) fn parse_flow_tail(&mut self) -> PResult<FlowDecl> {
        self.expect(TokenKind::KwFlow, "`flow`")?;
        let name = self.expect_ident()?;
        self.expect(TokenKind::Colon, "`:`")?;
        let mode = if self.at_ctx("exemplary") {
            self.bump();
            FlowMode::Exemplary
        } else if self.at_ctx("normative") {
            self.bump();
            FlowMode::Normative
        } else {
            return Err(self.error_here("expected `exemplary` or `normative`"));
        };
        self.expect_ctx("for")?;
        let target = self.parse_ref()?;
        let attrs = if self.eat(TokenKind::LParen) {
            let list = self.parse_attr_list()?;
            self.expect(TokenKind::RParen, "`)`")?;
            list
        } else {
            Vec::new()
        };
        self.expect(TokenKind::LBrace, "`{`")?;
        let description = self.parse_opt_description()?;
        let concurrency = if self.at_ctx("concurrency") && self.at_offset(1, TokenKind::LParen) {
            self.bump();
            self.bump();
            let list = self.parse_attr_list()?;
            self.expect(TokenKind::RParen, "`)`")?;
            Some(list)
        } else {
            None
        };
        let hold_locks = if self.at_ctx("hold_locks") {
            self.bump();
            self.parse_lock_spans()?
        } else {
            Vec::new()
        };
        let enforces = if self.at_ctx("enforces") && self.at_offset(1, TokenKind::LBracket) {
            self.bump();
            self.bump();
            let list = if self.at(TokenKind::RBracket) {
                Vec::new()
            } else {
                self.parse_path_list()?
            };
            self.expect(TokenKind::RBracket, "`]`")?;
            Some(list)
        } else {
            None
        };

        let body = self.parse_flow_body()?;
        self.expect(TokenKind::RBrace, "`}`")?;
        Ok(FlowDecl {
            name,
            mode,
            target,
            attrs,
            description,
            concurrency,
            hold_locks,
            enforces,
            body,
        })
    }

    pub(super) fn parse_flow_body(&mut self) -> PResult<FlowBody> {
        if self.at_ctx("steps") && self.at_offset(1, TokenKind::LBrace) {
            self.bump();
            self.bump();
            let steps = self.parse_recovered_list(Self::parse_step_decl, is_step_sync, |p| {
                p.at(TokenKind::RBrace)
            });
            self.expect(TokenKind::RBrace, "`}`")?;
            let compensate = if self.at_ctx("compensate") {
                self.bump();
                if self.eat(TokenKind::Eq) {
                    Some(CompensateSection::Pattern(self.parse_pattern_call()?))
                } else {
                    self.expect(TokenKind::LBrace, "`{`")?;
                    let comp_steps =
                        self.parse_recovered_list(Self::parse_step_decl, is_step_sync, |p| {
                            p.at(TokenKind::RBrace)
                        });
                    self.expect(TokenKind::RBrace, "`}`")?;
                    Some(CompensateSection::Steps(comp_steps))
                }
            } else {
                None
            };
            Ok(FlowBody::Sectioned { steps, compensate })
        } else {
            let items = self.parse_recovered_list(
                |p| {
                    let is_compensate = if p.at_ctx("step") {
                        p.bump();
                        false
                    } else if p.at_ctx("compensate") {
                        p.bump();
                        true
                    } else {
                        return Err(p.error_here("expected `step` or `compensate`"));
                    };
                    Ok(ExplicitFlowItem {
                        is_compensate,
                        step: p.parse_step_decl()?,
                    })
                },
                |toks, i| {
                    toks[i].kind == TokenKind::Ident
                        && matches!(toks[i].text.as_str(), "step" | "compensate")
                },
                |p| p.at(TokenKind::RBrace),
            );
            Ok(FlowBody::Explicit(items))
        }
    }

    pub(crate) fn parse_lock_spans(&mut self) -> PResult<Vec<LockSpan>> {
        let mut spans = vec![self.parse_lock_span()?];
        while self.eat(TokenKind::Comma) {
            spans.push(self.parse_lock_span()?);
        }
        Ok(spans)
    }

    pub(super) fn parse_lock_span(&mut self) -> PResult<LockSpan> {
        let lock = self.parse_path()?;
        self.expect_ctx("from")?;
        let from_step = self.expect_ident()?;
        self.expect_ctx("to")?;
        let to_step = self.expect_ident()?;
        Ok(LockSpan {
            lock,
            from_step,
            to_step,
        })
    }

    pub(super) fn parse_step_decl(&mut self) -> PResult<StepDecl> {
        let comments = self.take_comments();
        let name = self.expect_ident()?;
        self.expect(TokenKind::Colon, "`:`")?;
        let tail = self.parse_step_tail()?;
        Ok(StepDecl {
            comments,
            name,
            tail,
        })
    }

    pub(crate) fn parse_step_tail(&mut self) -> PResult<StepTail> {
        let bind = if self.at(TokenKind::Ident) && self.at_offset(1, TokenKind::Eq) {
            let ident = self.expect_ident()?;
            self.bump();
            Some(ident)
        } else {
            None
        };
        let callee = self.parse_ref()?;
        self.expect(TokenKind::LParen, "`(`")?;
        let mut args = Vec::new();
        if !self.at(TokenKind::RParen) {
            args.push(self.parse_call_arg()?);
            while self.eat(TokenKind::Comma) {
                if self.at(TokenKind::RParen) {
                    break;
                }
                args.push(self.parse_call_arg()?);
            }
        }
        self.expect(TokenKind::RParen, "`)`")?;
        let retry = if self.at_ctx("retry") && self.at_offset(1, TokenKind::LParen) {
            self.bump();
            self.bump();
            let list = self.parse_attr_list()?;
            self.expect(TokenKind::RParen, "`)`")?;
            Some(list)
        } else {
            None
        };
        let next = if self.eat(TokenKind::Arrow) {
            Some(self.parse_step_target()?)
        } else {
            None
        };
        let mut outcomes = Vec::new();
        loop {
            if self.eat(TokenKind::Question) {
                let is_fail = if self.at_ctx("fail") {
                    self.bump();
                    true
                } else if self.at_ctx("env") {
                    self.bump();
                    false
                } else {
                    return Err(self.error_here("expected `fail` or `env` after `?`"));
                };
                self.expect(TokenKind::LBracket, "`[`")?;
                let tags = self.parse_tag_list()?;
                self.expect(TokenKind::RBracket, "`]`")?;
                outcomes.push(if is_fail {
                    StepOutcomeClause::PropagateFail(tags)
                } else {
                    StepOutcomeClause::PropagateEnv(tags)
                });
            } else if self.at_ctx("on_fail") && self.at_offset(1, TokenKind::LBrace) {
                self.bump();
                outcomes.push(StepOutcomeClause::OnFail(self.parse_outcome_arm_block()?));
            } else if self.at_ctx("on_env") && self.at_offset(1, TokenKind::LBrace) {
                self.bump();
                outcomes.push(StepOutcomeClause::OnEnv(self.parse_outcome_arm_block()?));
            } else {
                break;
            }
        }
        Ok(StepTail {
            bind,
            callee,
            args,
            retry,
            next,
            outcomes,
        })
    }

    pub(super) fn parse_call_arg(&mut self) -> PResult<CallArg> {
        let name = if self.peek(0).kind.is_word() && self.at_offset(1, TokenKind::Colon) {
            let word = self.expect_word()?;
            self.bump();
            Some(word)
        } else {
            None
        };
        let value = self.parse_expr()?;
        Ok(CallArg { name, value })
    }

    pub(crate) fn parse_step_target(&mut self) -> PResult<StepTarget> {
        if self.eat(TokenKind::KwWhen) {
            let mut arms = Vec::new();
            let cond = self.parse_expr()?;
            self.expect(TokenKind::FatArrow, "`=>`")?;
            let target = self.parse_simple_target()?;
            arms.push((cond, target));
            loop {
                self.expect(TokenKind::Pipe, "`|`")?;
                if self.eat(TokenKind::KwElse) {
                    self.expect(TokenKind::FatArrow, "`=>`")?;
                    let else_target = self.parse_simple_target()?;
                    return Ok(StepTarget::Conditional { arms, else_target });
                }
                self.expect(TokenKind::KwWhen, "`when`")?;
                let next_cond = self.parse_expr()?;
                self.expect(TokenKind::FatArrow, "`=>`")?;
                let next_target = self.parse_simple_target()?;
                arms.push((next_cond, next_target));
            }
        }
        Ok(StepTarget::Simple(self.parse_simple_target()?))
    }

    pub(super) fn parse_simple_target(&mut self) -> PResult<SimpleTarget> {
        if self.at_offset(1, TokenKind::LParen) {
            if self.at_ctx("ok") {
                self.bump();
                self.bump();
                let expr = if self.at(TokenKind::RParen) {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                self.expect(TokenKind::RParen, "`)`")?;
                return Ok(SimpleTarget::Ok(expr));
            }
            if self.at_ctx("err") {
                self.bump();
                self.bump();
                let tag = self.expect_tag()?;
                self.expect(TokenKind::RParen, "`)`")?;
                return Ok(SimpleTarget::Err(tag));
            }
            if self.at_ctx("env") {
                self.bump();
                self.bump();
                let tag = self.expect_tag()?;
                self.expect(TokenKind::RParen, "`)`")?;
                return Ok(SimpleTarget::Env(tag));
            }
        }
        Ok(SimpleTarget::Step(self.expect_ident()?))
    }

    pub(crate) fn parse_outcome_arm_block(&mut self) -> PResult<Vec<OutcomeArm>> {
        self.expect(TokenKind::LBrace, "`{`")?;
        let mut arms = Vec::new();
        while !self.at(TokenKind::RBrace) && !self.at(TokenKind::Eof) {
            let tag = self.expect_tag()?;
            self.expect(TokenKind::FatArrow, "`=>`")?;
            let target = self.parse_simple_target()?;
            self.eat(TokenKind::Comma);
            arms.push(OutcomeArm { tag, target });
        }
        self.expect(TokenKind::RBrace, "`}`")?;
        Ok(arms)
    }

    pub(super) fn parse_macro_tail(&mut self) -> PResult<MacroCall> {
        let path = self.parse_path()?;
        self.expect(TokenKind::Bang, "`!`")?;
        let name = self.expect_ident()?;
        self.expect(TokenKind::LParen, "`(`")?;
        let attrs = if self.at(TokenKind::RParen) {
            Vec::new()
        } else {
            self.parse_attr_list()?
        };
        self.expect(TokenKind::RParen, "`)`")?;
        let body = if self.eat(TokenKind::LBrace) {
            let items =
                self.parse_recovered_list(Self::parse_macro_body_item, is_macro_body_sync, |p| {
                    p.at(TokenKind::RBrace)
                });
            self.expect(TokenKind::RBrace, "`}`")?;
            Some(items)
        } else {
            None
        };
        Ok(MacroCall {
            path,
            name,
            attrs,
            body,
        })
    }

    pub(crate) fn parse_macro_body_item(&mut self) -> PResult<MacroBodyItem> {
        if self.at_ctx("description") && self.at_offset(1, TokenKind::StrLit) {
            self.bump();
            return Ok(MacroBodyItem::Description(self.expect_str()?));
        }
        let name = self.expect_word()?;
        let item = if self.eat(TokenKind::Colon) {
            MacroBodyItem::Field {
                name,
                ty: self.parse_type_expr()?,
            }
        } else if self.eat(TokenKind::Eq) {
            MacroBodyItem::Assign {
                name,
                val: self.parse_attr_val()?,
            }
        } else {
            return Err(self.error_here("expected `:` or `=` in macro body item"));
        };
        let _ = self.eat(TokenKind::Comma) || self.eat(TokenKind::Semi);
        Ok(item)
    }
}
