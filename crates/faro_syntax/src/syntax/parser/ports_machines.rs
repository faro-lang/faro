//! Parsers for component members (`port`, `machine`, `MacroDecl`), `PortBody`, `ReturnsBlock`,
//! `OblMod`, and left-factored machine `TransitionRule`s (`R4(b)`) in `.faro` v0.2.

use crate::diag::Span;
use crate::syntax::ast::{
    CompMember, CompMemberKind, CounterDecl, CounterOp, CounterUpdate, ErrChannel, MachineDecl,
    MachineMember, MachineTail, OblMod, OkChannel, OutcomeSpec, PortBody, PortDecl, ReturnsBlock,
    TransitionRhs, TransitionRule, TransitionTarget, TransitionTrigger,
};
use crate::syntax::parser::{PResult, Parser, is_machine_member_sync};
use crate::syntax::token::TokenKind;

impl Parser {
    pub(super) fn parse_comp_member(&mut self) -> PResult<CompMember> {
        record!(self, Member, Self::read_comp_member)
    }

    fn read_comp_member(&mut self) -> PResult<CompMember> {
        let (mut comments, description, start) = self.take_doc_and_comments();

        let mut macro_attrs = Vec::new();
        while self.at(TokenKind::AtIdent) && !self.is_macro_decl_ahead() {
            comments.extend(self.take_comments());
            macro_attrs.push(self.parse_macro_attr()?);
        }

        let bracket_attrs = self.parse_opt_bracket_attrs(&mut comments)?;
        let vis = self.parse_opt_vis(&mut comments)?;
        comments.extend(self.take_comments());

        let kind = match self.peek(0).kind {
            TokenKind::KwMachine => CompMemberKind::Machine(self.parse_machine_tail()?),
            TokenKind::KwPort => CompMemberKind::Port(Box::new(self.parse_port_tail()?)),
            TokenKind::AtIdent => CompMemberKind::Macro(self.parse_macro_decl()?),
            _ => {
                return Err(self.error_here(format!(
                    "expected `machine`, `port`, or `@macro` member, found `{}`",
                    self.current_label()
                )));
            }
        };
        let end = self.prev_end(start);
        Ok(CompMember {
            comments,
            description,
            macro_attrs,
            bracket_attrs,
            vis,
            kind,
            span: Span::new(start, end),
        })
    }

    pub(crate) fn parse_port_tail(&mut self) -> PResult<PortDecl> {
        let start = self.expect(TokenKind::KwPort, "`port`")?.span.start;
        let name = self.expect_ident()?;
        self.expect(TokenKind::LParen, "`(`")?;
        let params = if self.at(TokenKind::RParen) {
            Vec::new()
        } else {
            self.parse_param_list()?
        };
        self.expect(TokenKind::RParen, "`)`")?;
        let body = if self.at(TokenKind::LBrace) {
            Some(self.parse_port_body()?)
        } else {
            None
        };
        let end = self.prev_end(start);
        Ok(PortDecl {
            name,
            params,
            body,
            span: Span::new(start, end),
        })
    }

    pub(crate) fn parse_port_body(&mut self) -> PResult<PortBody> {
        record!(self, PortBody, Self::read_port_body)
    }

    fn read_port_body(&mut self) -> PResult<PortBody> {
        let start = self.expect(TokenKind::LBrace, "`{`")?.span.start;

        let mut requires_comments = self.reject_doc_comments_here();
        let requires = if self.at_ctx("requires") {
            requires_comments.extend(self.take_comments());
            self.bump();
            self.expect(TokenKind::Colon, "`:`")?;
            let expr = self.parse_expr()?;
            self.optional_separator(false)?;
            Some(expr)
        } else {
            None
        };

        let mut returns_comments = if requires.is_some() {
            Vec::new()
        } else {
            std::mem::take(&mut requires_comments)
        };
        returns_comments.extend(self.reject_doc_comments_here());
        let returns = if self.at(TokenKind::KwReturns) {
            returns_comments.extend(self.take_comments());
            Some(self.parse_returns_block()?)
        } else {
            None
        };

        let mut ensures_comments = if returns.is_some() {
            Vec::new()
        } else {
            std::mem::take(&mut returns_comments)
        };
        ensures_comments.extend(self.reject_doc_comments_here());
        let ensures = if self.at_ctx("ensures") {
            ensures_comments.extend(self.take_comments());
            self.bump();
            self.expect(TokenKind::Colon, "`:`")?;
            let expr = self.parse_expr()?;
            self.optional_separator(false)?;
            Some(expr)
        } else {
            None
        };

        let mut trailing_comments = if ensures.is_some() {
            Vec::new()
        } else {
            std::mem::take(&mut ensures_comments)
        };
        trailing_comments.extend(self.reject_doc_comments_here());
        trailing_comments.extend(self.take_comments());
        let end = self.expect(TokenKind::RBrace, "`}`")?.span.end;
        Ok(PortBody {
            requires_comments,
            requires,
            returns_comments,
            returns,
            ensures_comments,
            ensures,
            trailing_comments,
            span: Span::new(start, end),
        })
    }

    fn parse_returns_block(&mut self) -> PResult<ReturnsBlock> {
        record!(self, Returns, Self::read_returns_block)
    }

    fn read_returns_block(&mut self) -> PResult<ReturnsBlock> {
        let start = self.expect(TokenKind::KwReturns, "`returns`")?.span.start;
        self.expect(TokenKind::LBrace, "`{`")?;
        let mut ok_comments = Vec::new();
        let mut ok = None;
        let mut logic_err_comments = Vec::new();
        let mut logic_err = None;
        let mut env_err_comments = Vec::new();
        let mut env_err = None;

        while !self.at(TokenKind::RBrace) && !self.at(TokenKind::Eof) {
            if self.check_trailing_doc_before(&[TokenKind::RBrace, TokenKind::Eof]) {
                break;
            }
            let mut ch_comments = self.reject_doc_comments_here();
            ch_comments.extend(self.take_comments());
            if self.at_ctx("ok") {
                if ok.is_some() {
                    return Err(self.error_here("duplicate `ok` channel in `returns` block"));
                }
                ok_comments = ch_comments;
                ok = Some(self.parse_ok_channel()?);
            } else if self.at_ctx("logic_err") {
                if logic_err.is_some() {
                    return Err(self.error_here("duplicate `logic_err` channel in `returns` block"));
                }
                logic_err_comments = ch_comments;
                logic_err = Some(self.parse_err_channel("logic_err")?);
            } else if self.at_ctx("env_err") {
                if env_err.is_some() {
                    return Err(self.error_here("duplicate `env_err` channel in `returns` block"));
                }
                env_err_comments = ch_comments;
                env_err = Some(self.parse_err_channel("env_err")?);
            } else {
                return Err(self.error_here(format!(
                    "expected `ok`, `logic_err`, or `env_err` in `returns` block, found `{}`",
                    self.current_label()
                )));
            }
            self.optional_separator(true)?;
        }

        let trailing_comments = self.take_comments();
        let end = self.expect(TokenKind::RBrace, "`}`")?.span.end;
        Ok(ReturnsBlock {
            ok_comments,
            ok,
            logic_err_comments,
            logic_err,
            env_err_comments,
            env_err,
            trailing_comments,
            span: Span::new(start, end),
        })
    }

    fn parse_ok_channel(&mut self) -> PResult<OkChannel> {
        record!(self, Channel, Self::read_ok_channel)
    }

    fn read_ok_channel(&mut self) -> PResult<OkChannel> {
        let start = self.expect_ctx("ok")?.span.start;
        self.expect(TokenKind::Colon, "`:`")?;
        let ty = self.parse_type_expr()?;
        let guard = if self.eat(TokenKind::KwWhen) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        let obl_mods = self.parse_obl_mods()?;
        let end = self.prev_end(start);
        Ok(OkChannel {
            ty,
            guard,
            obl_mods,
            span: Span::new(start, end),
        })
    }

    fn parse_err_channel(&mut self, channel: &str) -> PResult<Vec<OutcomeSpec>> {
        record!(self, Channel, |p: &mut Self| p.read_err_channel(channel))
    }

    fn read_err_channel(&mut self, channel: &str) -> PResult<Vec<OutcomeSpec>> {
        self.expect_ctx(channel)?;
        self.expect(TokenKind::Colon, "`:`")?;
        self.expect(TokenKind::LBracket, "`[`")?;
        let specs = if self.at(TokenKind::RBracket) {
            Vec::new()
        } else {
            self.parse_outcome_spec_list()?
        };
        self.expect(TokenKind::RBracket, "`]`")?;
        Ok(specs)
    }

    pub(crate) fn parse_outcome_spec_list(&mut self) -> PResult<Vec<OutcomeSpec>> {
        let mut items = vec![self.parse_outcome_spec()?];
        while self.eat(TokenKind::Comma) {
            if self.at(TokenKind::RBracket) || self.at(TokenKind::Eof) {
                break;
            }
            items.push(self.parse_outcome_spec()?);
        }
        Ok(items)
    }

    pub(crate) fn parse_outcome_spec(&mut self) -> PResult<OutcomeSpec> {
        record!(self, Outcome, Self::read_outcome_spec)
    }

    fn read_outcome_spec(&mut self) -> PResult<OutcomeSpec> {
        let start = self.peek(0).span.start;
        let tag = self.expect_tag()?;
        let guard = if self.eat(TokenKind::KwWhen) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        let obl_mods = self.parse_obl_mods()?;
        let end = self.prev_end(start);
        Ok(OutcomeSpec {
            tag,
            guard,
            obl_mods,
            span: Span::new(start, end),
        })
    }

    pub(crate) fn parse_obl_mods(&mut self) -> PResult<Vec<OblMod>> {
        let mut mods = Vec::new();
        loop {
            if self.at_ctx("creates") {
                self.bump();
                mods.push(OblMod::Creates(self.parse_bracket_path_list()?));
            } else if self.at_ctx("discharges") {
                self.bump();
                mods.push(OblMod::Discharges(self.parse_bracket_path_list()?));
            } else if self.at_ctx("discharges_if_active") {
                self.bump();
                mods.push(OblMod::DischargesIfActive(self.parse_bracket_path_list()?));
            } else if self.at_ctx("transforms") {
                self.bump();
                let from = self.parse_bracket_path_list()?;
                self.expect(TokenKind::FatArrow, "`=>`")?;
                let to = self.parse_path()?;
                mods.push(OblMod::Transforms { from, to });
            } else {
                break;
            }
        }
        Ok(mods)
    }

    fn parse_bracket_path_list(&mut self) -> PResult<Vec<crate::syntax::ast::Path>> {
        self.expect(TokenKind::LBracket, "`[`")?;
        let paths = if self.at(TokenKind::RBracket) {
            Vec::new()
        } else {
            self.parse_path_list()?
        };
        self.expect(TokenKind::RBracket, "`]`")?;
        Ok(paths)
    }

    pub(super) fn parse_machine_tail(&mut self) -> PResult<MachineDecl> {
        let start = self.expect(TokenKind::KwMachine, "`machine`")?.span.start;
        let name = self.expect_ident()?;
        let tail = if self.eat(TokenKind::Eq) {
            MachineTail::Pattern(self.parse_pattern_call()?)
        } else {
            self.expect(TokenKind::LBrace, "`{`")?;
            let members = self.parse_recovered_list(
                &[TokenKind::RBrace, TokenKind::Eof],
                Self::parse_machine_member,
                is_machine_member_sync,
                |p| p.at(TokenKind::RBrace),
            );
            let trailing_comments = self.take_comments();
            self.expect(TokenKind::RBrace, "`}`")?;
            MachineTail::Inline {
                members,
                trailing_comments,
            }
        };
        let end = self.prev_end(start);
        Ok(MachineDecl {
            name,
            tail,
            span: Span::new(start, end),
        })
    }

    fn parse_machine_member(&mut self) -> PResult<MachineMember> {
        record!(self, MachineMember, Self::read_machine_member)
    }

    fn read_machine_member(&mut self) -> PResult<MachineMember> {
        let (mut comments, description, start) = self.take_doc_and_comments();
        if self.at_ctx("counter") && !self.at_offset(1, TokenKind::Colon) {
            self.bump();
            let name = self.expect_ident()?;
            self.expect(TokenKind::Colon, "`:`")?;
            let ty = self.parse_type_expr()?;
            self.expect(TokenKind::Eq, "`=`")?;
            let init = self.parse_signed_int()?;
            let end = self.prev_end(start);
            return Ok(MachineMember::Counter(CounterDecl {
                comments,
                description,
                name,
                ty,
                init,
                span: Span::new(start, end),
            }));
        }

        let bracket_attrs = if self.starts_bracket_state_set() {
            Vec::new()
        } else {
            self.parse_opt_bracket_attrs(&mut comments)?
        };
        comments.extend(self.take_comments());
        let rule =
            self.parse_transition_rule_with_prefix(comments, description, bracket_attrs, start)?;
        Ok(MachineMember::Transition(rule))
    }

    /// Returns `true` when the current `[` opens an unlabeled `StateSet` (`['A', 'B'] -> ...`)
    /// rather than prefix `[...]` attributes.
    fn starts_bracket_state_set(&self) -> bool {
        if !self.at(TokenKind::LBracket) {
            return false;
        }
        let mut depth = 1usize;
        let mut look = 1usize;
        while depth > 0 {
            match self.peek(look).kind {
                TokenKind::Eof => return false,
                TokenKind::LBracket => depth += 1,
                TokenKind::RBracket => depth -= 1,
                _ => {}
            }
            look += 1;
        }
        self.at_offset(look, TokenKind::Arrow)
    }

    pub(crate) fn parse_transition_rule_with_prefix(
        &mut self,
        comments: Vec<crate::syntax::token::Comment>,
        description: Option<String>,
        bracket_attrs: Vec<crate::syntax::ast::AttrItem>,
        start: usize,
    ) -> PResult<TransitionRule> {
        let name = if self.at(TokenKind::Ident) && self.at_offset(1, TokenKind::Colon) {
            let label = self.expect_ident()?;
            self.bump(); // `:`
            Some(label)
        } else {
            None
        };
        let from = self.parse_state_set()?;
        self.expect(TokenKind::Arrow, "`->`")?;
        let rhs = self.parse_transition_rhs()?;
        let end = self.prev_end(start);
        Ok(TransitionRule {
            comments,
            description,
            bracket_attrs,
            name,
            from,
            rhs,
            span: Span::new(start, end),
        })
    }

    fn parse_state_set(&mut self) -> PResult<Vec<String>> {
        record!(self, StateSet, Self::read_state_set)
    }

    fn read_state_set(&mut self) -> PResult<Vec<String>> {
        if self.eat(TokenKind::LBracket) {
            let tags = self.parse_tag_list()?;
            self.expect(TokenKind::RBracket, "`]`")?;
            Ok(tags)
        } else {
            Ok(vec![self.expect_tag()?])
        }
    }

    fn parse_transition_rhs(&mut self) -> PResult<TransitionRhs> {
        if self.at_ctx("uncertain") && self.at_offset(1, TokenKind::LBracket) {
            self.bump();
            self.bump();
            let outcomes = self.parse_ident_list()?;
            self.expect(TokenKind::RBracket, "`]`")?;
            self.expect(TokenKind::KwOn, "`on`")?;
            // Rule R4(b): parse FieldPath first, pop trailing `.env_err`, then parse `('Tag')`.
            let mut fp = self.parse_field_path()?;
            if fp.fields.last().map(String::as_str) != Some("env_err") {
                return Err(self.error_here(
                    "expected `.env_err('Tag')` after port in `uncertain` transition",
                ));
            }
            fp.fields.pop();
            self.expect(TokenKind::LParen, "`(`")?;
            let env_tag = self.expect_tag()?;
            self.expect(TokenKind::RParen, "`)`")?;
            return Ok(TransitionRhs::Uncertain {
                outcomes,
                port: fp,
                env_tag,
            });
        }

        let to = if self.at(TokenKind::TagLit) {
            TransitionTarget::Tag(self.expect_tag()?)
        } else if self.at_ctx("self") {
            self.bump();
            TransitionTarget::SelfState
        } else {
            return Err(self.error_here("expected target state tag, `self`, or `uncertain[...]`"));
        };
        self.expect(TokenKind::KwOn, "`on`")?;
        let trigger = self.parse_transition_trigger()?;
        let guard = if self.eat(TokenKind::KwWhen) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        let updates = if self.eat(TokenKind::LBrace) {
            let mut items = vec![self.parse_counter_update()?];
            while self.eat(TokenKind::Comma) {
                if self.at(TokenKind::RBrace) {
                    break;
                }
                items.push(self.parse_counter_update()?);
            }
            self.expect(TokenKind::RBrace, "`}`")?;
            items
        } else {
            Vec::new()
        };
        Ok(TransitionRhs::Normal {
            to,
            trigger,
            guard,
            updates,
        })
    }

    /// Left-factored `TransitionTrigger` (`R4(b)`): splits trailing `.logic_err` / `.env_err`
    /// from `FieldPath` when immediately followed by `(`.
    fn parse_transition_trigger(&mut self) -> PResult<TransitionTrigger> {
        if self.at_ctx("timer") && self.at_offset(1, TokenKind::LParen) {
            self.bump();
            self.bump();
            let event = self.expect_ident()?;
            self.expect(TokenKind::RParen, "`)`")?;
            return Ok(TransitionTrigger::Timer(event));
        }

        let mut fp = self.parse_field_path()?;
        if self.at(TokenKind::LParen) {
            let channel = match fp.fields.last().map(String::as_str) {
                Some("logic_err") => Some(ErrChannel::LogicErr),
                Some("env_err") => Some(ErrChannel::EnvErr),
                _ => None,
            };
            if let Some(ch) = channel {
                fp.fields.pop();
                self.bump(); // `(`
                let tag = self.expect_tag()?;
                self.expect(TokenKind::RParen, "`)`")?;
                return Ok(TransitionTrigger::Port {
                    port: fp,
                    err: Some((ch, tag)),
                });
            }
        }
        Ok(TransitionTrigger::Port {
            port: fp,
            err: None,
        })
    }

    fn parse_counter_update(&mut self) -> PResult<CounterUpdate> {
        let counter = self.expect_ident()?;
        let op = if self.eat(TokenKind::PlusEq) {
            CounterOp::AddAssign
        } else if self.eat(TokenKind::MinusEq) {
            CounterOp::SubAssign
        } else {
            return Err(self.error_here("expected `+=` or `-=` in counter update"));
        };
        let amount = self.expect_int()?;
        Ok(CounterUpdate {
            counter,
            op,
            amount,
        })
    }
}
