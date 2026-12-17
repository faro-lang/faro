//! Candidate-only productions reached through the shared parser.
use super::{PResult, Parser};
use crate::syntax::ast::{AttrItem, AttrVal, Expr, FieldPath, Path, Visibility};
use crate::syntax::authored::{
    Actual, ActualList, AttrsDecl, Formal, Operand, PolicyLiteral, PolicyRole, PolicyType, Role,
    Setting, SettingsSite, SiteRole,
};
use crate::syntax::token::TokenKind as K;

impl Parser {
    /// Read a named set in a file or add operation.
    ///
    /// # Errors
    /// Reports invalid signatures and list syntax, retaining policy evidence.
    pub(in crate::syntax) fn parse_attrs_decl(
        &mut self,
        description: Option<String>,
        vis: Option<Visibility>,
    ) -> PResult<AttrsDecl> {
        let start = self.pos;
        let recovery_start = self.recorder.as_ref().map_or(0, |r| r.recovery.len());
        let result = self.read_attrs_decl(description, vis);
        if result.is_err() {
            // The declaration scan includes its failed spreads with full ancestry.
            if let Some(record) = &mut self.recorder {
                record.recovery.truncate(recovery_start);
            }
            self.policy_evidence(PolicyRole::Declaration, start);
        }
        result
    }

    fn read_attrs_decl(
        &mut self,
        description: Option<String>,
        vis: Option<Visibility>,
    ) -> PResult<AttrsDecl> {
        let node = self.owner()?;
        self.expect_ctx("attrs")?;
        let name = self.expect_ident()?;
        let mut formals = Vec::new();
        if self.eat(K::LParen) {
            loop {
                formals.push(self.tracked(Role::Formal, Self::formal)?);
                if !self.eat(K::Comma) || self.at(K::RParen) {
                    break;
                }
            }
            self.expect(K::RParen, "`)`")?;
        }
        self.expect(K::Eq, "`=`")?;
        let site = self.settings(SiteRole::Definition)?;
        Ok(AttrsDecl {
            node,
            description,
            vis,
            name,
            formals,
            site,
        })
    }

    fn formal(&mut self) -> PResult<Formal> {
        let node = self.owner()?;
        let name = self.expect_ident()?;
        self.expect(K::Colon, "`:`")?;
        let ty = self.formal_type()?;
        let default = if self.eat(K::Eq) {
            Some(self.tracked(Role::Default, Self::policy_literal)?)
        } else {
            None
        };
        Ok(Formal {
            node,
            name,
            ty,
            default,
        })
    }

    /// The same production checks independently recovered formal ranges.
    ///
    /// # Errors
    /// Invalid type syntax, including open bounds.
    pub(in crate::syntax) fn formal_type(&mut self) -> PResult<PolicyType> {
        Ok(if self.at_ctx("Bool") {
            self.bump();
            PolicyType::Bool
        } else {
            self.expect_ctx("Int")?;
            let bounds = if self.eat(K::LParen) {
                let lo = self.parse_signed_int()?;
                self.expect(K::DotDot, "`..`")?;
                let hi = self.parse_signed_int()?;
                self.expect(K::RParen, "`)`")?;
                Some((lo, hi))
            } else {
                None
            };
            PolicyType::Int(bounds)
        })
    }

    /// Parse only literals, preserving integer spelling.
    ///
    /// # Errors
    /// Reports a missing scalar at its original token.
    pub(in crate::syntax) fn policy_literal(&mut self) -> PResult<PolicyLiteral> {
        if self.eat(K::KwTrue) {
            Ok(PolicyLiteral::Bool(true))
        } else if self.eat(K::KwFalse) {
            Ok(PolicyLiteral::Bool(false))
        } else {
            Ok(PolicyLiteral::Int(self.parse_signed_int()?))
        }
    }

    /// Commit exactly one site, owned by the surrounding production.
    ///
    /// # Errors
    /// Reports malformed lists including empty prefixes and retries.
    pub(in crate::syntax) fn settings(&mut self, role: SiteRole) -> PResult<usize> {
        let owner = self.owner()?;
        self.tracked(Role::Settings, |p| {
            let node = p.owner()?;
            let (open, close) = match role {
                SiteRole::Bracket | SiteRole::Definition => (K::LBracket, K::RBracket),
                SiteRole::Concurrency => (K::LBrace, K::RBrace),
                SiteRole::Retry => (K::LParen, K::RParen),
            };
            p.expect(open, "settings opener")?;
            let mut items = Vec::new();
            let mut start = p.pos;
            if role != SiteRole::Concurrency || !p.at(close) {
                loop {
                    p.reject_doc_comments_here();
                    start = p.pos;
                    match p.tracked(Role::Setting, Self::setting) {
                        Ok(item) => items.push(item),
                        Err(error) => {
                            // A failed declaration already captures its entire RHS.
                            if role != SiteRole::Definition {
                                p.remaining_spreads(start);
                            }
                            return Err(error);
                        }
                    }
                    p.reject_doc_comments_here();
                    if !p.eat(K::Comma) || p.at(close) {
                        break;
                    }
                }
            }
            if let Err(error) = p.expect(close, "settings closer") {
                // A flag or bare spread may have consumed only a prefix.
                // Resume at the same item boundary as a failed setting.
                if role != SiteRole::Definition {
                    p.remaining_spreads(start);
                }
                return Err(error);
            }
            let index = p.site_count();
            if let Some(record) = &mut p.recorder {
                record.sites.push(SettingsSite {
                    owner,
                    role,
                    node,
                    items,
                });
            }
            Ok(index)
        })
    }

    fn setting(&mut self) -> PResult<Setting> {
        let node = self.owner()?;
        if self.at(K::Ellipsis) {
            let start = self.pos;
            self.bump();
            let path = self.parse_path()?;
            let actuals = if self.at(K::LParen) {
                let result = self.tracked(Role::Actuals, Self::actuals);
                if result.is_err() {
                    self.policy_evidence(PolicyRole::Spread, start);
                }
                Some(result?)
            } else {
                None
            };
            return Ok(Setting::Spread {
                node,
                path,
                actuals,
            });
        }
        if self.at_offset(1, K::Colon) {
            let key = self.expect_word()?;
            self.bump();
            let value = self.setting_value(&key)?;
            Ok(Setting::Named { node, key, value })
        } else {
            Ok(Setting::Flag {
                node,
                name: self.expect_ident()?,
            })
        }
    }

    /// Construct a reference for one of the three exact contextual operands.
    pub(in crate::syntax) fn simple_reference(name: &str) -> FieldPath {
        FieldPath {
            path: Path {
                segments: vec![name.to_owned()],
            },
            fields: Vec::new(),
        }
    }

    /// Narrow keyword operands apply to these settings alone.
    ///
    /// # Errors
    /// Rejects any other attempt to use reserved words as values.
    pub(in crate::syntax) fn setting_value(&mut self, key: &str) -> PResult<AttrVal> {
        match key {
            "scope" if self.at(K::KwFlow) => self.tracked(Role::Value, |p| {
                p.bump();
                Ok(AttrVal::Expr(Expr::FieldPath(Self::simple_reference(
                    "flow",
                ))))
            }),
            "atomic" if self.at(K::KwLock) => self.tracked(Role::Value, |p| {
                p.bump();
                p.expect(K::LParen, "`(`")?;
                let path = p.parse_path()?;
                p.eat(K::Comma);
                p.expect(K::RParen, "`)`")?;
                let target = Expr::FieldPath(FieldPath {
                    path,
                    fields: Vec::new(),
                });
                Ok(AttrVal::Expr(Expr::Call {
                    callee: Self::simple_reference("lock"),
                    args: vec![AttrItem::Positional(AttrVal::Expr(target))],
                }))
            }),
            _ => self.parse_attr_val(),
        }
    }

    fn actuals(&mut self) -> PResult<ActualList> {
        let node = self.owner()?;
        self.expect(K::LParen, "`(`")?;
        let mut args = Vec::new();
        while !self.at(K::RParen) {
            args.push(self.tracked(Role::Actual, |p| {
                let node = p.owner()?;
                let label = p.expect_ident()?;
                p.expect(K::Colon, "`:`")?;
                let value = p.tracked(Role::Operand, |p| {
                    if p.at(K::Ident) {
                        Ok(Operand::Forward(p.expect_ident()?))
                    } else {
                        Ok(Operand::Literal(p.policy_literal()?))
                    }
                })?;
                Ok(Actual { node, label, value })
            })?);
            if !self.eat(K::Comma) {
                break;
            }
        }
        self.expect(K::RParen, "`)`")?;
        Ok(ActualList { node, args })
    }
}
