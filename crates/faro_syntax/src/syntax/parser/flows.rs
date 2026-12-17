//! Parsers for `flow`, `concurrency`, `steps`, `compensate`, scoped `transaction`/`lock` blocks,
//! `retry`, `catch`, and `if / else` transfers in `.faro` v0.2
//! (`docs/lang/03-faro-v0.2-syntax-spec.md` §3.7, §5).

use crate::diag::Span;
use crate::syntax::ast::AttrItem;
use crate::syntax::ast_flow::{
    CallArg, CatchAction, CatchArm, CatchBlock, CompensateSection, ConcurrencyBlock, FlowDecl,
    FlowStepItem, ScopedBlock, StepBlock, StepDecl, StepTransfer, TerminalTransfer,
};
use crate::syntax::parser::{PResult, Parser, is_flow_step_sync};
use crate::syntax::token::{Comment, TokenKind};

impl Parser {
    pub(super) fn parse_flow_tail(&mut self) -> PResult<FlowDecl> {
        record!(self, Flow, Self::read_flow_tail)
    }

    fn read_flow_tail(&mut self) -> PResult<FlowDecl> {
        let start = self.expect(TokenKind::KwFlow, "`flow`")?.span.start;
        #[cfg(feature = "m9-stage")]
        let name_span = self.peek(0).span;
        let name = self.expect_ident()?;
        self.expect(TokenKind::KwFor, "`for`")?;
        let target = self.parse_field_path()?;
        self.expect(TokenKind::LBrace, "`{`")?;

        let mut concurrency = None;
        let mut steps = None;
        let mut compensate = None;

        while !self.at(TokenKind::RBrace) && !self.at(TokenKind::Eof) {
            if self.check_trailing_doc_before(&[TokenKind::RBrace, TokenKind::Eof]) {
                break;
            }
            let mut section_comments = self.reject_doc_comments_here();
            section_comments.extend(self.take_comments());

            match self.peek(0).kind {
                TokenKind::KwConcurrency => {
                    if concurrency.is_some() {
                        return Err(
                            self.duplicate_section("duplicate `concurrency` block in `flow`")
                        );
                    }
                    concurrency = Some(record!(self, Section, |p: &mut Self| p
                        .parse_concurrency_block(section_comments))?);
                }
                TokenKind::KwSteps => {
                    if steps.is_some() {
                        return Err(self.duplicate_section("duplicate `steps` block in `flow`"));
                    }
                    steps = Some(record!(self, Section, |p: &mut Self| p
                        .parse_step_block(TokenKind::KwSteps, section_comments))?);
                }
                TokenKind::KwCompensate => {
                    if compensate.is_some() {
                        return Err(
                            self.duplicate_section("duplicate `compensate` section in `flow`")
                        );
                    }
                    compensate = Some(record!(self, Section, |p: &mut Self| p
                        .parse_compensate_section(section_comments))?);
                }
                _ => {
                    return Err(self.error_here(format!(
                        "expected `concurrency`, `steps`, or `compensate` inside `flow`, found `{}`",
                        self.current_label()
                    )));
                }
            }
        }

        let trailing_comments = self.take_comments();
        let end = self.expect(TokenKind::RBrace, "`}`")?.span.end;
        #[cfg(feature = "m9-stage")]
        if self.authored() && !steps.as_ref().is_some_and(|block| has_step(&block.items)) {
            self.related_sections("E_EMPTY_FLOW", name_span, None);
            self.diagnostics.push(crate::diag::Diagnostic::error(
                "E_EMPTY_FLOW",
                name_span,
                "expected a step outside compensation",
            ));
        }
        Ok(FlowDecl {
            name,
            target,
            concurrency,
            steps,
            compensate,
            trailing_comments,
            span: Span::new(start, end),
        })
    }

    #[cfg(feature = "m9-stage")]
    fn related_sections(&mut self, code: &'static str, primary: Span, kind: Option<TokenKind>) {
        use crate::syntax::authored::{DiagnosticSites, Role};
        let Some(record) = &mut self.recorder else {
            return;
        };
        let Some(flow) = record.parent else {
            return;
        };
        let related = record
            .nodes
            .iter()
            .skip(flow.0)
            .filter(|n| n.parent == Some(flow) && n.role == Role::Section)
            .filter_map(|n| self.tokens.get(n.tokens.start))
            .filter(|t| kind.is_none_or(|k| k == t.kind))
            .map(|t| t.span)
            .collect();
        record.locations.push(DiagnosticSites {
            code,
            primary,
            related,
        });
    }

    #[cfg(not(feature = "m9-stage"))]
    fn duplicate_section(&self, msg: &str) -> crate::diag::Diagnostic {
        self.error_here(msg)
    }

    #[cfg(feature = "m9-stage")]
    fn duplicate_section(&mut self, msg: &str) -> crate::diag::Diagnostic {
        let mut diagnostic = self.error_here(msg);
        if self.authored() {
            diagnostic.code = "E_DUPLICATE_SECTION";
            self.related_sections(diagnostic.code, diagnostic.span, Some(self.peek(0).kind));
        }
        diagnostic
    }

    fn parse_concurrency_block(&mut self, comments: Vec<Comment>) -> PResult<ConcurrencyBlock> {
        let start = self
            .expect(TokenKind::KwConcurrency, "`concurrency`")?
            .span
            .start;
        #[cfg(feature = "m9-stage")]
        if self.authored() {
            self.settings(crate::syntax::authored::SiteRole::Concurrency)?;
            return Ok(ConcurrencyBlock {
                comments,
                inner_comments: vec![],
                attrs: vec![],
                trailing_comments: vec![],
                span: Span::new(start, self.prev_end(start)),
            });
        }
        self.expect(TokenKind::LBrace, "`{`")?;
        let mut inner_comments = self.reject_doc_comments_here();
        let attrs = if self.at(TokenKind::RBrace) {
            Vec::new()
        } else {
            inner_comments.extend(self.take_comments());
            self.parse_attr_list()?
        };
        let mut trailing_comments = self.reject_doc_comments_here();
        trailing_comments.extend(self.take_comments());
        let end = self.expect(TokenKind::RBrace, "`}`")?.span.end;
        Ok(ConcurrencyBlock {
            comments,
            inner_comments,
            attrs,
            trailing_comments,
            span: Span::new(start, end),
        })
    }

    fn parse_step_block(&mut self, kw: TokenKind, comments: Vec<Comment>) -> PResult<StepBlock> {
        let label = if kw == TokenKind::KwSteps {
            "`steps`"
        } else {
            "`compensate`"
        };
        let start = self.expect(kw, label)?.span.start;
        self.expect(TokenKind::LBrace, "`{`")?;
        let items = self.parse_recovered_list(
            &[TokenKind::RBrace, TokenKind::Eof],
            Self::parse_flow_step_item,
            is_flow_step_sync,
            |p| p.at(TokenKind::RBrace),
        );
        let trailing_comments = self.take_comments();
        let end = self.expect(TokenKind::RBrace, "`}`")?.span.end;
        Ok(StepBlock {
            comments,
            items,
            trailing_comments,
            span: Span::new(start, end),
        })
    }

    fn parse_compensate_section(&mut self, comments: Vec<Comment>) -> PResult<CompensateSection> {
        if self.at_offset(1, TokenKind::Eq) {
            let start = self
                .expect(TokenKind::KwCompensate, "`compensate`")?
                .span
                .start;
            self.bump(); // `=`
            let call = self.parse_pattern_call()?;
            let end = self.prev_end(start);
            Ok(CompensateSection::Pattern {
                comments,
                call,
                span: Span::new(start, end),
            })
        } else {
            Ok(CompensateSection::Steps(
                self.parse_step_block(TokenKind::KwCompensate, comments)?,
            ))
        }
    }

    fn parse_flow_step_item(&mut self) -> PResult<FlowStepItem> {
        record!(self, FlowItem, Self::read_flow_step_item)
    }

    fn read_flow_step_item(&mut self) -> PResult<FlowStepItem> {
        let (comments, description, start) = self.take_doc_and_comments();

        if matches!(
            self.peek(0).kind,
            TokenKind::KwTransaction | TokenKind::KwLock
        ) {
            return self.parse_scoped_block(comments, description, None, start);
        }

        if self.at(TokenKind::Ident)
            && self.at_offset(1, TokenKind::Colon)
            && matches!(
                self.peek(2).kind,
                TokenKind::KwTransaction | TokenKind::KwLock
            )
        {
            let label = self.expect_ident()?;
            self.bump(); // `:`
            return self.parse_scoped_block(comments, description, Some(label), start);
        }

        let step = self.parse_step_decl_with_prefix(comments, description, start)?;
        Ok(FlowStepItem::Step(step))
    }

    fn parse_scoped_block(
        &mut self,
        comments: Vec<Comment>,
        description: Option<String>,
        label: Option<String>,
        start: usize,
    ) -> PResult<FlowStepItem> {
        let is_transaction = self.eat(TokenKind::KwTransaction);
        if !is_transaction {
            self.expect(TokenKind::KwLock, "`lock`")?;
        }
        self.expect(TokenKind::LParen, "`(`")?;
        let target = self.parse_field_path()?;
        self.expect(TokenKind::RParen, "`)`")?;
        self.expect(TokenKind::LBrace, "`{`")?;
        let items = self.parse_recovered_list(
            &[TokenKind::RBrace, TokenKind::Eof],
            Self::parse_flow_step_item,
            is_flow_step_sync,
            |p| p.at(TokenKind::RBrace),
        );
        let trailing_comments = self.take_comments();
        self.expect(TokenKind::RBrace, "`}`")?;

        let retry = self.parse_opt_retry()?;
        let catch = self.parse_opt_catch()?;
        let transfer = self.parse_opt_transfer()?;
        let end = self.prev_end(start);

        let block = ScopedBlock {
            comments,
            description,
            label,
            target,
            items,
            trailing_comments,
            retry,
            catch,
            transfer,
            span: Span::new(start, end),
        };
        if is_transaction {
            Ok(FlowStepItem::Transaction(block))
        } else {
            Ok(FlowStepItem::Lock(block))
        }
    }

    fn parse_step_decl_with_prefix(
        &mut self,
        comments: Vec<Comment>,
        description: Option<String>,
        start: usize,
    ) -> PResult<StepDecl> {
        let name = self.expect_ident()?;
        self.expect(TokenKind::Colon, "`:`")?;
        self.parse_step_after_colon(comments, description, name, start)
    }

    pub(crate) fn parse_step_after_colon(
        &mut self,
        comments: Vec<Comment>,
        description: Option<String>,
        name: String,
        start: usize,
    ) -> PResult<StepDecl> {
        let bind = if self.eat(TokenKind::KwLet) {
            let ident = self.expect_ident()?;
            self.expect(TokenKind::Eq, "`=`")?;
            Some(ident)
        } else {
            None
        };
        let callee = self.parse_field_path()?;
        self.expect(TokenKind::LParen, "`(`")?;
        let args = if self.at(TokenKind::RParen) {
            Vec::new()
        } else {
            self.parse_call_args()?
        };
        self.expect(TokenKind::RParen, "`)`")?;

        let retry = self.parse_opt_retry()?;
        let catch = self.parse_opt_catch()?;
        let transfer = self.parse_opt_transfer()?;
        let end = self.prev_end(start);
        Ok(StepDecl {
            comments,
            description,
            name,
            bind,
            callee,
            args,
            retry,
            catch,
            transfer,
            span: Span::new(start, end),
        })
    }

    fn parse_call_args(&mut self) -> PResult<Vec<CallArg>> {
        let mut args = vec![self.parse_call_arg()?];
        while self.eat(TokenKind::Comma) {
            if self.at(TokenKind::RParen) || self.at(TokenKind::Eof) {
                break;
            }
            args.push(self.parse_call_arg()?);
        }
        Ok(args)
    }

    fn parse_call_arg(&mut self) -> PResult<CallArg> {
        record!(self, StepArgument, Self::read_call_arg)
    }

    fn read_call_arg(&mut self) -> PResult<CallArg> {
        if self.peek(0).kind.is_word() && self.at_offset(1, TokenKind::Colon) {
            let name = self.expect_word()?;
            self.bump();
            let value = self.parse_expr()?;
            Ok(CallArg {
                name: Some(name),
                value,
            })
        } else {
            Ok(CallArg {
                name: None,
                value: self.parse_expr()?,
            })
        }
    }

    fn parse_opt_retry(&mut self) -> PResult<Option<Vec<AttrItem>>> {
        if !(self.at_ctx("retry") && self.at_offset(1, TokenKind::LParen)) {
            return Ok(None);
        }
        self.bump();
        #[cfg(feature = "m9-stage")]
        if self.authored() {
            self.settings(crate::syntax::authored::SiteRole::Retry)?;
            return Ok(None);
        }
        self.expect(TokenKind::LParen, "`(`")?;
        let attrs = self.parse_attr_list()?;
        self.expect(TokenKind::RParen, "`)`")?;
        Ok(Some(attrs))
    }

    fn parse_opt_catch(&mut self) -> PResult<Option<CatchBlock>> {
        if !self.eat(TokenKind::KwCatch) {
            return Ok(None);
        }
        Ok(Some(self.parse_catch_block()?))
    }

    pub(crate) fn parse_catch_block(&mut self) -> PResult<CatchBlock> {
        let start = self.expect(TokenKind::LBrace, "`{`")?.span.start;
        let mut arms = Vec::new();
        while !self.at(TokenKind::RBrace) && !self.at(TokenKind::Eof) {
            if self.check_trailing_doc_before(&[TokenKind::RBrace, TokenKind::Eof]) {
                break;
            }
            let mut comments = self.reject_doc_comments_here();
            comments.extend(self.take_comments());
            let arm_start = self.peek(0).span.start;
            let mut tags = vec![self.expect_tag()?];
            while self.eat(TokenKind::Pipe) {
                tags.push(self.expect_tag()?);
            }
            self.expect(TokenKind::FatArrow, "`=>`")?;
            let action = if self.eat(TokenKind::KwRethrow) {
                CatchAction::Rethrow
            } else {
                CatchAction::Transfer(self.parse_terminal_transfer()?)
            };
            self.optional_separator(true)?;
            let arm_end = self.prev_end(arm_start);
            arms.push(CatchArm {
                comments,
                tags,
                action,
                span: Span::new(arm_start, arm_end),
            });
        }
        let trailing_comments = self.take_comments();
        let end = self.expect(TokenKind::RBrace, "`}`")?.span.end;
        Ok(CatchBlock {
            arms,
            trailing_comments,
            span: Span::new(start, end),
        })
    }

    fn parse_opt_transfer(&mut self) -> PResult<Option<StepTransfer>> {
        if matches!(
            self.peek(0).kind,
            TokenKind::KwGoto | TokenKind::KwReturn | TokenKind::KwIf
        ) {
            Ok(Some(self.parse_step_transfer()?))
        } else {
            Ok(None)
        }
    }

    pub(crate) fn parse_step_transfer(&mut self) -> PResult<StepTransfer> {
        if self.eat(TokenKind::KwIf) {
            let mut branches = Vec::new();
            let cond = self.parse_expr()?;
            let body = self.parse_braced_transfer()?;
            branches.push((cond, body));

            while self.at(TokenKind::KwElse) && self.at_offset(1, TokenKind::KwIf) {
                self.bump();
                self.bump();
                let cond = self.parse_expr()?;
                let body = self.parse_braced_transfer()?;
                branches.push((cond, body));
            }
            self.expect(TokenKind::KwElse, "`else`")?;
            let else_branch = self.parse_braced_transfer()?;
            Ok(StepTransfer::IfElse {
                branches,
                else_branch,
            })
        } else {
            Ok(StepTransfer::Terminal(self.parse_terminal_transfer()?))
        }
    }

    fn parse_braced_transfer(&mut self) -> PResult<TerminalTransfer> {
        self.expect(TokenKind::LBrace, "`{`")?;
        let transfer = self.parse_terminal_transfer()?;
        self.expect(TokenKind::RBrace, "`}`")?;
        Ok(transfer)
    }

    fn parse_terminal_transfer(&mut self) -> PResult<TerminalTransfer> {
        if self.eat(TokenKind::KwGoto) {
            return Ok(TerminalTransfer::Goto(self.expect_ident()?));
        }
        self.expect(TokenKind::KwReturn, "`return`")?;
        if self.at_ctx("ok") {
            self.bump();
            self.expect(TokenKind::LParen, "`(`")?;
            let expr = if self.at(TokenKind::RParen) {
                None
            } else {
                Some(self.parse_expr()?)
            };
            self.expect(TokenKind::RParen, "`)`")?;
            Ok(TerminalTransfer::ReturnOk(expr))
        } else if self.at_ctx("logic_err") {
            self.bump();
            self.expect(TokenKind::LParen, "`(`")?;
            let tag = self.expect_tag()?;
            self.expect(TokenKind::RParen, "`)`")?;
            Ok(TerminalTransfer::ReturnLogicErr(tag))
        } else if self.at_ctx("env_err") {
            self.bump();
            self.expect(TokenKind::LParen, "`(`")?;
            let tag = self.expect_tag()?;
            self.expect(TokenKind::RParen, "`)`")?;
            Ok(TerminalTransfer::ReturnEnvErr(tag))
        } else {
            Err(self.error_here(
                "expected `ok(...)`, `logic_err('Tag')`, or `env_err('Tag')` after `return`",
            ))
        }
    }
}

#[cfg(feature = "m9-stage")]
fn has_step(items: &[FlowStepItem]) -> bool {
    items.iter().any(|item| match item {
        FlowStepItem::Step(_) => true,
        FlowStepItem::Lock(b) | FlowStepItem::Transaction(b) => has_step(&b.items),
    })
}
