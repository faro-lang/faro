//! Port, effect, obligation, and state machine declaration parsing.

use crate::syntax::ast::{
    AssumesSpec, AtomicSpec, DeltaItem, Effect, EnvBranch, MachineDecl, MachineKind, MachineMember,
    OutcomeSpec, Param, Path, PortBodyItem, PortClause, PortTail, TransitionKind, TransitionRule,
    TransitionTarget, VariantOblArm, ViaKind,
};
use crate::syntax::token::TokenKind;

use super::{PResult, Parser, is_machine_member_sync, is_port_body_sync};

impl Parser {
    pub(crate) fn parse_port_tail(&mut self) -> PResult<PortTail> {
        self.expect(TokenKind::LParen, "`(`")?;
        let params = if self.at(TokenKind::RParen) {
            Vec::new()
        } else {
            self.parse_param_list()?
        };
        self.expect(TokenKind::RParen, "`)`")?;
        let ret = if self.eat(TokenKind::Arrow) {
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        let mut clauses = Vec::new();
        while self.at(TokenKind::Ident)
            && matches!(
                self.peek(0).text.as_str(),
                "fails" | "env" | "effects" | "atomic" | "idempotent"
            )
        {
            clauses.push(self.parse_port_clause()?);
        }
        let body = if self.at(TokenKind::LBrace) {
            Some(self.parse_port_body()?)
        } else {
            None
        };
        Ok(PortTail {
            params,
            ret,
            clauses,
            body,
        })
    }

    pub(crate) fn parse_param_list(&mut self) -> PResult<Vec<Param>> {
        let mut params = vec![self.parse_param()?];
        while self.eat(TokenKind::Comma) {
            if self.at(TokenKind::RParen) {
                break;
            }
            params.push(self.parse_param()?);
        }
        Ok(params)
    }

    pub(crate) fn parse_param(&mut self) -> PResult<Param> {
        if self.eat(TokenKind::Ellipsis) {
            let schema = self.parse_path()?;
            self.expect(TokenKind::LBracket, "`[`")?;
            let fields = self.parse_ident_list()?;
            self.expect(TokenKind::RBracket, "`]`")?;
            return Ok(Param::Spread { schema, fields });
        }
        let name = self.expect_word()?;
        let ty = if self.eat(TokenKind::Colon) {
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        Ok(Param::Named { name, ty })
    }

    pub(super) fn parse_port_clause(&mut self) -> PResult<PortClause> {
        let kw = self.bump().text;
        match kw.as_str() {
            "fails" => {
                self.expect(TokenKind::LBracket, "`[`")?;
                let specs = if self.at(TokenKind::RBracket) {
                    Vec::new()
                } else {
                    self.parse_outcome_spec_list()?
                };
                self.expect(TokenKind::RBracket, "`]`")?;
                Ok(PortClause::Fails(specs))
            }
            "env" => {
                self.expect(TokenKind::LBracket, "`[`")?;
                let tags = if self.at(TokenKind::RBracket) {
                    Vec::new()
                } else {
                    self.parse_tag_list()?
                };
                self.expect(TokenKind::RBracket, "`]`")?;
                Ok(PortClause::Env(tags))
            }
            "effects" => Ok(PortClause::Effects(self.parse_effect_list()?)),
            "atomic" => Ok(PortClause::Atomic(self.parse_atomic_spec()?)),
            _ => {
                self.expect(TokenKind::LParen, "`(`")?;
                let attrs = self.parse_attr_list()?;
                self.expect(TokenKind::RParen, "`)`")?;
                Ok(PortClause::Idempotent(attrs))
            }
        }
    }

    pub(crate) fn parse_outcome_spec_list(&mut self) -> PResult<Vec<OutcomeSpec>> {
        let mut list = vec![self.parse_outcome_spec()?];
        while self.eat(TokenKind::Comma) {
            if self.at(TokenKind::RBracket) {
                break;
            }
            list.push(self.parse_outcome_spec()?);
        }
        Ok(list)
    }

    pub(crate) fn parse_outcome_spec(&mut self) -> PResult<OutcomeSpec> {
        let tag = self.expect_tag()?;
        let guard = if self.eat(TokenKind::KwWhen) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        Ok(OutcomeSpec { tag, guard })
    }

    pub(crate) fn parse_effect_list(&mut self) -> PResult<Vec<Effect>> {
        let bracketed = self.eat(TokenKind::LBracket);
        let mut effects = vec![self.parse_effect()?];
        while self.eat(TokenKind::Comma) {
            if bracketed && self.at(TokenKind::RBracket) {
                break;
            }
            effects.push(self.parse_effect()?);
        }
        if bracketed {
            self.expect(TokenKind::RBracket, "`]`")?;
        }
        Ok(effects)
    }

    pub(super) fn parse_effect(&mut self) -> PResult<Effect> {
        if self.at_ctx("pure") {
            self.bump();
            return Ok(Effect::Pure);
        }
        if self.at_ctx("nondet") {
            self.bump();
            return Ok(Effect::Nondet);
        }
        let kind = self.peek(0).text.clone();
        if self.at(TokenKind::Ident)
            && matches!(
                kind.as_str(),
                "reads" | "writes" | "external" | "acquires" | "releases"
            )
        {
            self.bump();
            self.expect(TokenKind::LParen, "`(`")?;
            let path = self.parse_path()?;
            self.expect(TokenKind::RParen, "`)`")?;
            return Ok(match kind.as_str() {
                "reads" => Effect::Reads(path),
                "writes" => Effect::Writes(path),
                "external" => Effect::External(path),
                "acquires" => Effect::Acquires(path),
                _ => Effect::Releases(path),
            });
        }
        Err(self.error_here("expected port effect"))
    }

    pub(crate) fn parse_atomic_spec(&mut self) -> PResult<AtomicSpec> {
        if self.at_ctx("none") {
            self.bump();
            return Ok(AtomicSpec::None);
        }
        let kind = self.peek(0).text.clone();
        if self.at_ctx("db_txn") || self.at(TokenKind::KwLock) || self.at_ctx("single_writer") {
            self.bump();
            self.expect(TokenKind::LParen, "`(`")?;
            let path = self.parse_path()?;
            self.expect(TokenKind::RParen, "`)`")?;
            return Ok(match kind.as_str() {
                "db_txn" => AtomicSpec::DbTxn(path),
                "lock" => AtomicSpec::Lock(path),
                _ => AtomicSpec::SingleWriter(path),
            });
        }
        Err(self.error_here("expected `none`, `db_txn(...)`, `lock(...)`, or `single_writer(...)`"))
    }

    pub(super) fn parse_port_body(&mut self) -> PResult<Vec<PortBodyItem>> {
        self.expect(TokenKind::LBrace, "`{`")?;
        let items = self.parse_recovered_list(Self::parse_port_body_item, is_port_body_sync, |p| {
            p.at(TokenKind::RBrace)
        });
        self.expect(TokenKind::RBrace, "`}`")?;
        Ok(items)
    }

    pub(super) fn parse_port_body_item(&mut self) -> PResult<PortBodyItem> {
        let item = if self.at_ctx("description") {
            self.bump();
            PortBodyItem::Description(self.expect_str()?)
        } else {
            let kw = self.expect_ident()?;
            self.expect(TokenKind::Colon, "`:`")?;
            match kw.as_str() {
                "requires" => PortBodyItem::Requires(self.parse_expr()?),
                "ok_when" => PortBodyItem::OkWhen(self.parse_expr()?),
                "ensures_ok" => PortBodyItem::EnsuresOk(self.parse_expr()?),
                "assumes" => {
                    if self.eat(TokenKind::LBracket) {
                        let list = self.parse_path_list()?;
                        self.expect(TokenKind::RBracket, "`]`")?;
                        PortBodyItem::Assumes(AssumesSpec::List(list))
                    } else {
                        PortBodyItem::Assumes(AssumesSpec::Wildcard(self.parse_wildcard_set()?))
                    }
                }
                "creates_on_ok" => PortBodyItem::CreatesOnOk(self.parse_bracketed_paths()?),
                "creates_on_fail" => PortBodyItem::CreatesOnFail(self.parse_variant_obl_block()?),
                "creates_on_env" => PortBodyItem::CreatesOnEnv(self.parse_variant_obl_block()?),
                "discharges_on_ok" => PortBodyItem::DischargesOnOk(self.parse_bracketed_paths()?),
                "discharges_on_fail" => {
                    PortBodyItem::DischargesOnFail(self.parse_variant_obl_block()?)
                }
                "discharges_if_active_on_ok" => {
                    PortBodyItem::DischargesIfActiveOnOk(self.parse_bracketed_paths()?)
                }
                "transforms_on_ok" => {
                    let from = self.parse_bracketed_paths()?;
                    self.expect(TokenKind::FatArrow, "`=>`")?;
                    let to = self.parse_path()?;
                    PortBodyItem::TransformsOnOk { from, to }
                }
                _ => {
                    return Err(self.error_here(format!("unknown port body clause `{kw}`")));
                }
            }
        };
        self.eat(TokenKind::Semi);
        Ok(item)
    }

    pub(super) fn parse_bracketed_paths(&mut self) -> PResult<Vec<Path>> {
        self.expect(TokenKind::LBracket, "`[`")?;
        let paths = self.parse_path_list()?;
        self.expect(TokenKind::RBracket, "`]`")?;
        Ok(paths)
    }

    pub(crate) fn parse_variant_obl_block(&mut self) -> PResult<Vec<VariantOblArm>> {
        self.expect(TokenKind::LBrace, "`{`")?;
        let mut arms = Vec::new();
        while !self.at(TokenKind::RBrace) && !self.at(TokenKind::Eof) {
            let tag = self.expect_tag()?;
            self.expect(TokenKind::FatArrow, "`=>`")?;
            let obligations = self.parse_bracketed_paths()?;
            arms.push(VariantOblArm { tag, obligations });
            if !self.eat(TokenKind::Comma) {
                break;
            }
        }
        self.expect(TokenKind::RBrace, "`}`")?;
        Ok(arms)
    }

    pub(super) fn parse_machine_tail(&mut self) -> PResult<MachineDecl> {
        self.expect(TokenKind::KwMachine, "`machine`")?;
        let name = self.expect_ident()?;
        if self.eat(TokenKind::Eq) {
            return Ok(MachineDecl {
                name,
                kind: MachineKind::Pattern(self.parse_pattern_call()?),
            });
        }
        self.expect(TokenKind::LParen, "`(`")?;
        let attrs = self.parse_attr_list()?;
        self.expect(TokenKind::RParen, "`)`")?;
        self.expect(TokenKind::LBrace, "`{`")?;
        let members =
            self.parse_recovered_list(Self::parse_machine_member, is_machine_member_sync, |p| {
                p.at(TokenKind::RBrace)
            });
        self.expect(TokenKind::RBrace, "`}`")?;
        Ok(MachineDecl {
            name,
            kind: MachineKind::Inline { attrs, members },
        })
    }

    pub(super) fn parse_machine_member(&mut self) -> PResult<MachineMember> {
        if self.at_ctx("description") && self.at_offset(1, TokenKind::StrLit) {
            self.bump();
            return Ok(MachineMember::Description(self.expect_str()?));
        }
        if self.at_ctx("ghost") && self.at_ctx_offset(1, "counter") {
            self.bump();
            self.bump();
            let name = self.expect_ident()?;
            self.expect(TokenKind::Colon, "`:`")?;
            let ty = self.parse_type_expr()?;
            self.expect(TokenKind::Eq, "`=`")?;
            let init = self.parse_signed_int()?;
            return Ok(MachineMember::GhostCounter { name, ty, init });
        }
        if self.at(TokenKind::AtIdent) {
            return Ok(MachineMember::Attr(self.parse_attr()?));
        }
        Ok(MachineMember::Transition(self.parse_transition_rule()?))
    }

    pub(crate) fn parse_transition_rule(&mut self) -> PResult<TransitionRule> {
        let name = if self.at(TokenKind::Ident) && self.at_offset(1, TokenKind::Colon) {
            let ident = self.expect_ident()?;
            self.bump();
            Some(ident)
        } else {
            None
        };
        let from = if self.at(TokenKind::TagLit) {
            vec![self.expect_tag()?]
        } else if self.eat(TokenKind::LBracket) {
            let tags = self.parse_tag_list()?;
            self.expect(TokenKind::RBracket, "`]`")?;
            tags
        } else {
            return Err(self.error_here("expected transition source state tag or `[...]`"));
        };

        if self.eat(TokenKind::TildeArrow) {
            self.expect(TokenKind::LBracket, "`[`")?;
            let mut branches = vec![self.parse_env_branch()?];
            while self.eat(TokenKind::Comma) {
                if self.at(TokenKind::RBracket) {
                    break;
                }
                branches.push(self.parse_env_branch()?);
            }
            self.expect(TokenKind::RBracket, "`]`")?;
            self.expect_ctx("via")?;
            self.expect_ctx("env")?;
            let via = self.parse_ref()?;
            return Ok(TransitionRule {
                name,
                from,
                kind: TransitionKind::Env { branches, via },
            });
        }

        self.expect(TokenKind::Arrow, "`->`")?;
        let to = if self.at(TokenKind::TagLit) {
            TransitionTarget::Tag(self.expect_tag()?)
        } else if self.at_ctx("self") {
            self.bump();
            TransitionTarget::SelfState
        } else {
            return Err(self.error_here("expected target state tag or `self`"));
        };
        self.expect_ctx("via")?;
        let via_kind = if self.at_ctx("err") && self.at_offset(1, TokenKind::Ident) {
            self.bump();
            ViaKind::Err
        } else if self.at_ctx("auto_env") && self.at_offset(1, TokenKind::Ident) {
            self.bump();
            ViaKind::AutoEnv
        } else {
            ViaKind::Normal
        };
        let via = self.parse_ref()?;
        let guard = if self.eat(TokenKind::KwWhen) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        let mut deltas = Vec::new();
        if self.at_ctx("delta") && self.at_offset(1, TokenKind::LParen) {
            self.bump();
            self.bump();
            deltas.push(self.parse_delta_item()?);
            while self.eat(TokenKind::Comma) {
                if self.at(TokenKind::RParen) {
                    break;
                }
                deltas.push(self.parse_delta_item()?);
            }
            self.expect(TokenKind::RParen, "`)`")?;
        }
        let inhibited_under =
            if self.at_ctx("inhibited_under") && self.at_offset(1, TokenKind::LBracket) {
                self.bump();
                self.parse_bracketed_paths()?
            } else {
                Vec::new()
            };
        Ok(TransitionRule {
            name,
            from,
            kind: TransitionKind::Normal {
                to,
                via_kind,
                via,
                guard,
                deltas,
                inhibited_under,
            },
        })
    }

    pub(super) fn parse_delta_item(&mut self) -> PResult<DeltaItem> {
        let counter = self.expect_ident()?;
        self.expect(TokenKind::Colon, "`:`")?;
        let sign = if self.eat(TokenKind::Plus) {
            '+'
        } else if self.eat(TokenKind::Minus) {
            '-'
        } else {
            return Err(self.error_here("expected `+` or `-` in delta"));
        };
        let amount = self.expect_int()?;
        Ok(DeltaItem {
            counter,
            sign,
            amount,
        })
    }

    pub(super) fn parse_env_branch(&mut self) -> PResult<EnvBranch> {
        let name = self.expect_ident()?;
        let observable = if self.eat(TokenKind::LParen) {
            self.expect_ctx("observable")?;
            self.expect(TokenKind::Colon, "`:`")?;
            let flag = if self.eat(TokenKind::KwTrue) {
                true
            } else if self.eat(TokenKind::KwFalse) {
                false
            } else {
                return Err(self.error_here("expected `true` or `false`"));
            };
            self.expect(TokenKind::RParen, "`)`")?;
            Some(flag)
        } else {
            None
        };
        Ok(EnvBranch { name, observable })
    }
}
