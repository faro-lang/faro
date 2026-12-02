//! Top-level declaration parsing (datastores, schemas, types, invariants, components).

use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{
    AssumptionEntry, ColAttr, ColumnDecl, CompMember, CompMemberKind, ComponentDecl, DatastoreDecl,
    InvScope, InvariantBody, InvariantDecl, NamedAttrDecl, Path, PortDecl, SchemaDecl,
    SchemaMember, SpecFnDecl, TableKeyKind, TypeDecl, TypeRhs,
};
use crate::syntax::token::TokenKind;

use super::{PResult, Parser, is_comp_member_sync, is_schema_member_sync};

impl Parser {
    pub(super) fn parse_datastore_tail(&mut self) -> PResult<DatastoreDecl> {
        self.expect(TokenKind::KwDatastore, "`datastore`")?;
        let name = self.expect_ident()?;
        self.expect(TokenKind::Colon, "`:`")?;
        let kind = self.expect_ident()?;
        self.expect(TokenKind::LParen, "`(`")?;
        let attrs = if self.at(TokenKind::RParen) {
            Vec::new()
        } else {
            self.parse_attr_list()?
        };
        self.expect(TokenKind::RParen, "`)`")?;
        let description = self.parse_opt_desc_block()?;
        Ok(DatastoreDecl {
            name,
            kind,
            attrs,
            description,
        })
    }

    pub(super) fn parse_assumptions_block(&mut self) -> PResult<Vec<AssumptionEntry>> {
        self.expect(TokenKind::KwAssumptions, "`assumptions`")?;
        self.expect(TokenKind::LBrace, "`{`")?;
        let entries = self.parse_recovered_list(
            |p| {
                let start = p.peek(0).span.start;
                let vis = p.parse_opt_vis()?;
                let name = p.expect_ident()?;
                p.expect(TokenKind::Colon, "`:`")?;
                let text = p.expect_str()?;
                let end = p.tokens[p.pos.saturating_sub(1)].span.end;
                p.eat(TokenKind::Semi);
                Ok(AssumptionEntry {
                    vis,
                    name,
                    text,
                    span: Span::new(start, end),
                })
            },
            |toks, i| {
                matches!(
                    toks[i].kind,
                    TokenKind::Ident | TokenKind::KwPub | TokenKind::KwInternal
                )
            },
            |p| p.at(TokenKind::RBrace),
        );
        self.expect(TokenKind::RBrace, "`}`")?;
        Ok(entries)
    }

    pub(super) fn parse_assumption_tail(&mut self) -> PResult<AssumptionEntry> {
        let start = self.peek(0).span.start;
        self.expect(TokenKind::KwAssumption, "`assumption`")?;
        let name = self.expect_ident()?;
        self.expect(TokenKind::Colon, "`:`")?;
        let text = self.expect_str()?;
        let end = self.tokens[self.pos.saturating_sub(1)].span.end;
        Ok(AssumptionEntry {
            vis: None,
            name,
            text,
            span: Span::new(start, end),
        })
    }

    pub(super) fn parse_schema_tail(&mut self) -> PResult<SchemaDecl> {
        self.expect(TokenKind::KwSchema, "`schema`")?;
        let name = self.expect_ident()?;
        let datastore = if self.at(TokenKind::AtIdent) {
            let first = self.bump().text;
            let mut segments = vec![first.trim_start_matches('@').to_owned()];
            while self.at(TokenKind::ColonColon) && self.at_offset(1, TokenKind::Ident) {
                self.bump();
                segments.push(self.expect_ident()?);
            }
            Some(Path { segments })
        } else if self.eat(TokenKind::At) {
            Some(self.parse_path()?)
        } else {
            None
        };
        let attrs = if self.eat(TokenKind::LParen) {
            let list = if self.at(TokenKind::RParen) {
                Vec::new()
            } else {
                self.parse_attr_list()?
            };
            self.expect(TokenKind::RParen, "`)`")?;
            list
        } else {
            Vec::new()
        };
        self.expect(TokenKind::LBrace, "`{`")?;
        let description = self.parse_opt_description()?;
        let members =
            self.parse_recovered_list(Self::parse_schema_member, is_schema_member_sync, |p| {
                p.at(TokenKind::RBrace)
            });
        self.expect(TokenKind::RBrace, "`}`")?;
        Ok(SchemaDecl {
            name,
            datastore,
            attrs,
            description,
            members,
        })
    }

    pub(super) fn parse_schema_member(&mut self) -> PResult<SchemaMember> {
        let member = if self.at(TokenKind::AtIdent) {
            let tok = self.bump();
            let kind = match tok.text.as_str() {
                "@pk" => TableKeyKind::Pk,
                "@uk" => TableKeyKind::Uk,
                other => {
                    return Err(Diagnostic::error(
                        "E_PARSE",
                        tok.span,
                        format!("expected `@pk` or `@uk` table constraint, found `{other}`"),
                    ));
                }
            };
            self.expect(TokenKind::LParen, "`(`")?;
            let columns = self.parse_ident_list()?;
            self.expect(TokenKind::RParen, "`)`")?;
            SchemaMember::TableKey { kind, columns }
        } else {
            let start = self.peek(0).span.start;
            let name = self.expect_word()?;
            self.expect(TokenKind::Colon, "`:`")?;
            let ty = self.parse_type_expr()?;
            let default = if self.eat(TokenKind::Eq) {
                Some(self.parse_literal()?)
            } else {
                None
            };
            let attrs = self.parse_col_attrs()?;
            let end = self.tokens[self.pos.saturating_sub(1)].span.end;
            SchemaMember::Column(ColumnDecl {
                name,
                ty,
                default,
                attrs,
                span: Span::new(start, end),
            })
        };
        let _ = self.eat(TokenKind::Comma) || self.eat(TokenKind::Semi);
        Ok(member)
    }

    pub(crate) fn parse_col_attrs(&mut self) -> PResult<Vec<ColAttr>> {
        let mut attrs = Vec::new();
        while self.at(TokenKind::AtIdent) {
            match self.peek(0).text.as_str() {
                "@pk" => {
                    if self.at_offset(1, TokenKind::LParen) {
                        break;
                    }
                    self.bump();
                    attrs.push(ColAttr::Pk);
                }
                "@uk" => {
                    if self.at_offset(1, TokenKind::LParen) {
                        break;
                    }
                    self.bump();
                    attrs.push(ColAttr::Uk);
                }
                "@fk" => {
                    self.bump();
                    self.expect(TokenKind::LParen, "`(`")?;
                    let target = self.parse_field_path()?;
                    let deferrable = if self.eat(TokenKind::Comma) {
                        self.expect_ctx("deferrable")?;
                        true
                    } else {
                        false
                    };
                    self.expect(TokenKind::RParen, "`)`")?;
                    attrs.push(ColAttr::Fk { target, deferrable });
                }
                _ => break,
            }
        }
        Ok(attrs)
    }

    pub(super) fn parse_type_tail(&mut self) -> PResult<TypeDecl> {
        self.expect(TokenKind::KwType, "`type`")?;
        let name = self.expect_ident()?;
        self.expect(TokenKind::Eq, "`=`")?;
        let rhs = self.parse_type_rhs()?;
        let description = self.parse_opt_desc_block()?;
        Ok(TypeDecl {
            name,
            rhs,
            description,
        })
    }

    pub(crate) fn parse_type_rhs(&mut self) -> PResult<TypeRhs> {
        if self.at_ctx("opaque") && !self.at_offset(1, TokenKind::ColonColon) {
            self.bump();
            Ok(TypeRhs::Opaque)
        } else if self.at_ctx("distinct")
            && !matches!(
                self.peek(1).kind,
                TokenKind::ColonColon
                    | TokenKind::LBracket
                    | TokenKind::Dot
                    | TokenKind::LBrace
                    | TokenKind::Eof
            )
            && !self.peek(1).at_bol
        {
            self.bump();
            Ok(TypeRhs::Distinct(self.parse_type_expr()?))
        } else {
            Ok(TypeRhs::Alias(self.parse_type_expr()?))
        }
    }

    pub(super) fn parse_spec_fn_tail(&mut self) -> PResult<SpecFnDecl> {
        self.expect(TokenKind::KwSpec, "`spec`")?;
        self.expect_ctx("fn")?;
        let name = self.expect_ident()?;
        self.expect(TokenKind::LParen, "`(`")?;
        let params = if self.at(TokenKind::RParen) {
            Vec::new()
        } else {
            self.parse_param_list()?
        };
        self.expect(TokenKind::RParen, "`)`")?;
        self.expect(TokenKind::Arrow, "`->`")?;
        let ret = self.parse_type_expr()?;
        let description = self.parse_opt_desc_block()?;
        Ok(SpecFnDecl {
            name,
            params,
            ret,
            description,
        })
    }

    pub(super) fn parse_named_attr_tail(&mut self) -> PResult<NamedAttrDecl> {
        self.bump(); // lock | obligation | source
        let name = self.expect_ident()?;
        self.expect(TokenKind::LParen, "`(`")?;
        let attrs = self.parse_attr_list()?;
        self.expect(TokenKind::RParen, "`)`")?;
        let description = self.parse_opt_desc_block()?;
        Ok(NamedAttrDecl {
            name,
            attrs,
            description,
        })
    }

    pub(super) fn parse_invariant_tail(&mut self) -> PResult<InvariantDecl> {
        self.expect(TokenKind::KwInvariant, "`invariant`")?;
        let name = self.expect_ident()?;
        let (by, scope, description, body) = self.parse_invariant_rest(true)?;
        Ok(InvariantDecl {
            name,
            by,
            scope,
            description,
            body,
        })
    }

    pub(crate) fn parse_invariant_rest(
        &mut self,
        allow_block: bool,
    ) -> PResult<(Vec<Path>, InvScope, Option<String>, InvariantBody)> {
        self.expect_ctx("by")?;
        self.expect(TokenKind::LBracket, "`[`")?;
        let by = self.parse_path_list()?;
        self.expect(TokenKind::RBracket, "`]`")?;
        let scope = self.parse_inv_scope()?;
        if self.eat(TokenKind::Colon) {
            let expr = self.parse_expr()?;
            Ok((by, scope, None, InvariantBody::Expr(expr)))
        } else if self.eat(TokenKind::Eq) {
            let pat = self.parse_pattern_call()?;
            Ok((by, scope, None, InvariantBody::Pattern(pat)))
        } else if allow_block && self.eat(TokenKind::LBrace) {
            let description = self.parse_opt_description()?;
            let body = if self.at_ctx("assert") {
                self.bump();
                self.expect(TokenKind::Colon, "`:`")?;
                InvariantBody::Expr(self.parse_expr()?)
            } else if self.eat(TokenKind::Eq) {
                InvariantBody::Pattern(self.parse_pattern_call()?)
            } else {
                return Err(self.error_here("expected `assert:` or `= <PatternCall>`"));
            };
            self.expect(TokenKind::RBrace, "`}`")?;
            Ok((by, scope, description, body))
        } else {
            Err(self.error_here("expected `:`, `=`, or `{` after invariant scope"))
        }
    }

    pub(super) fn parse_inv_scope(&mut self) -> PResult<InvScope> {
        if self.at_ctx("always") {
            self.bump();
            return Ok(InvScope::Always);
        }
        self.expect_ctx("on")?;
        if self.at_ctx("invoke") {
            self.bump();
            Ok(InvScope::OnInvoke(self.parse_ref()?))
        } else if self.at_ctx("terminal_exit") {
            self.bump();
            Ok(InvScope::OnTerminalExit)
        } else if self.at_ctx("quiescence") {
            self.bump();
            Ok(InvScope::OnQuiescence)
        } else {
            Err(self.error_here("expected `invoke`, `terminal_exit`, or `quiescence`"))
        }
    }

    pub(super) fn parse_component_tail(&mut self) -> PResult<ComponentDecl> {
        self.expect(TokenKind::KwComponent, "`component`")?;
        let name = self.expect_ident()?;
        let mut deps = Vec::new();
        let mut async_deps = Vec::new();
        let mut modifies = Vec::new();
        while self.at_offset(1, TokenKind::LBracket) {
            if self.at_ctx("deps") {
                self.bump();
                self.expect(TokenKind::LBracket, "`[`")?;
                deps.extend(self.parse_path_list()?);
                self.expect(TokenKind::RBracket, "`]`")?;
            } else if self.at_ctx("async_deps") {
                self.bump();
                self.expect(TokenKind::LBracket, "`[`")?;
                async_deps.extend(self.parse_path_list()?);
                self.expect(TokenKind::RBracket, "`]`")?;
            } else if self.at_ctx("modifies") {
                self.bump();
                self.expect(TokenKind::LBracket, "`[`")?;
                modifies.extend(self.parse_path_list()?);
                self.expect(TokenKind::RBracket, "`]`")?;
            } else {
                break;
            }
        }
        self.expect(TokenKind::LBrace, "`{`")?;
        let description = self.parse_opt_description()?;
        let members =
            self.parse_recovered_list(Self::parse_comp_member, is_comp_member_sync, |p| {
                p.at(TokenKind::RBrace)
            });
        self.expect(TokenKind::RBrace, "`}`")?;
        Ok(ComponentDecl {
            name,
            deps,
            async_deps,
            modifies,
            description,
            members,
        })
    }

    pub(super) fn parse_comp_member(&mut self) -> PResult<CompMember> {
        let start = self.peek(0).span.start;
        let comments = self.take_comments();
        let mut attrs = Vec::new();
        while self.at(TokenKind::AtIdent) {
            attrs.push(self.parse_attr()?);
        }
        let vis = self.parse_opt_vis()?;
        let kind = if self.at(TokenKind::KwMachine) {
            CompMemberKind::Machine(self.parse_machine_tail()?)
        } else if self.at_ctx("compensation") && self.at_offset(1, TokenKind::KwPort) {
            self.bump();
            self.bump();
            let name = self.expect_ident()?;
            let tail = self.parse_port_tail()?;
            CompMemberKind::Port(PortDecl {
                compensation: true,
                name,
                tail,
            })
        } else if self.eat(TokenKind::KwPort) {
            let name = self.expect_ident()?;
            let tail = self.parse_port_tail()?;
            CompMemberKind::Port(PortDecl {
                compensation: false,
                name,
                tail,
            })
        } else if self.at(TokenKind::Ident) {
            CompMemberKind::Macro(self.parse_macro_tail()?)
        } else {
            return Err(self.error_here("expected `machine`, `port`, or macro call in component"));
        };
        let end = self.tokens[self.pos.saturating_sub(1)].span.end;
        Ok(CompMember {
            comments,
            attrs,
            vis,
            kind,
            span: Span::new(start, end),
        })
    }
}
