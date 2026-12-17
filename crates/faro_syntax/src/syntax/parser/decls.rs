//! Top-level declaration parsers (`import`, `use`, `relaxations`, `lock`, `obligation`, `source`,
//! `invariant`, `component`, and generator `MacroDecl`) for `.faro` v0.2.

use crate::diag::Span;
use crate::syntax::ast::{
    ComponentDecl, ImportGroupItem, ImportSpec, ImportTail, InvariantBody, InvariantDecl,
    MacroBodyItem, MacroBodyKind, MacroDecl, NamedDecl, RelaxationEntry, RelaxationsDecl,
    TopEntryKind,
};
use crate::syntax::lexer::unescape_str_lit;
use crate::syntax::parser::{PResult, Parser, is_comp_member_sync, is_macro_body_sync};
use crate::syntax::token::TokenKind;

impl Parser {
    pub(super) fn parse_top_entry_tail(&mut self) -> PResult<TopEntryKind> {
        match self.peek(0).kind {
            TokenKind::KwImport => Ok(TopEntryKind::Import(self.parse_import_tail()?)),
            TokenKind::KwUse => Ok(TopEntryKind::Use(self.parse_use_tail()?)),
            TokenKind::KwRelaxations => {
                Ok(TopEntryKind::Relaxations(self.parse_relaxations_tail()?))
            }
            TokenKind::KwDatastore => Ok(TopEntryKind::Datastore(self.parse_datastore_tail()?)),
            TokenKind::KwStruct => Ok(TopEntryKind::Struct(self.parse_struct_tail()?)),
            TokenKind::KwType => Ok(TopEntryKind::Type(self.parse_type_tail()?)),
            TokenKind::KwExtern => Ok(TopEntryKind::ExternFn(self.parse_extern_fn_tail()?)),
            TokenKind::KwLock => Ok(TopEntryKind::Lock(self.parse_named_decl_tail()?)),
            TokenKind::KwObligation => Ok(TopEntryKind::Obligation(self.parse_named_decl_tail()?)),
            TokenKind::KwSource => Ok(TopEntryKind::Source(self.parse_named_decl_tail()?)),
            TokenKind::KwInvariant => Ok(TopEntryKind::Invariant(self.parse_invariant_tail()?)),
            TokenKind::KwMachine => Ok(TopEntryKind::Machine(self.parse_machine_tail()?)),
            TokenKind::KwComponent => Ok(TopEntryKind::Component(self.parse_component_tail()?)),
            TokenKind::KwFlow => Ok(TopEntryKind::Flow(Box::new(self.parse_flow_tail()?))),
            TokenKind::AtIdent => Ok(TopEntryKind::Macro(self.parse_macro_decl()?)),
            _ => Err(self.error_here(format!(
                "expected top-level declaration, found `{}`",
                self.current_label()
            ))),
        }
    }

    fn parse_import_tail(&mut self) -> PResult<ImportSpec> {
        self.expect(TokenKind::KwImport, "`import`")?;
        self.parse_import_spec_after_kw()
    }

    fn parse_use_tail(&mut self) -> PResult<ImportSpec> {
        self.expect(TokenKind::KwUse, "`use`")?;
        self.parse_import_spec_after_kw()
    }

    fn parse_import_spec_after_kw(&mut self) -> PResult<ImportSpec> {
        let path = self.parse_path()?;
        let tail = if self.at_ctx("as") {
            self.bump();
            ImportTail::Alias(self.expect_ident()?)
        } else if self.at(TokenKind::ColonColon) && self.at_offset(1, TokenKind::LBrace) {
            self.bump();
            self.bump();
            let mut items = Vec::new();
            while !self.at(TokenKind::RBrace) && !self.at(TokenKind::Eof) {
                items.push(self.parse_import_item()?);
                if !self.eat(TokenKind::Comma) {
                    break;
                }
            }
            if self.authored() && items.is_empty() {
                return Err(self.error_here("expected import item"));
            }
            self.expect(TokenKind::RBrace, "`}`")?;
            ImportTail::Group(items)
        } else {
            ImportTail::Plain
        };
        Ok(ImportSpec { path, tail })
    }

    fn parse_import_item(&mut self) -> PResult<ImportGroupItem> {
        record!(self, ImportItem, Self::read_import_item)
    }

    fn read_import_item(&mut self) -> PResult<ImportGroupItem> {
        let name = self.expect_ident()?;
        let alias = if self.at_ctx("as") {
            self.bump();
            Some(self.expect_ident()?)
        } else {
            None
        };
        Ok(ImportGroupItem { name, alias })
    }

    fn parse_relaxations_tail(&mut self) -> PResult<RelaxationsDecl> {
        let start = self
            .expect(TokenKind::KwRelaxations, "`relaxations`")?
            .span
            .start;
        self.expect(TokenKind::LBrace, "`{`")?;
        let mut entries = Vec::new();
        while !self.at(TokenKind::RBrace) && !self.at(TokenKind::Eof) {
            if self.check_trailing_doc_before(&[TokenKind::RBrace, TokenKind::Eof]) {
                break;
            }
            entries.push(self.parse_relaxation_entry()?);
        }
        let trailing_comments = self.take_comments();
        let end = self.expect(TokenKind::RBrace, "`}`")?.span.end;
        Ok(RelaxationsDecl {
            entries,
            trailing_comments,
            span: Span::new(start, end),
        })
    }

    fn parse_relaxation_entry(&mut self) -> PResult<RelaxationEntry> {
        record!(self, Relaxation, Self::read_relaxation_entry)
    }

    fn read_relaxation_entry(&mut self) -> PResult<RelaxationEntry> {
        let (mut comments, description, start) = self.take_doc_and_comments();
        let vis = self.parse_opt_vis(&mut comments)?;
        comments.extend(self.take_comments());
        let name = self.expect_ident()?;
        self.expect(TokenKind::Colon, "`:`")?;
        let raw_str = self.expect_str()?;
        let text = unescape_str_lit(&raw_str);
        self.optional_separator(true)?;
        let end = self.prev_end(start);
        Ok(RelaxationEntry {
            comments,
            description,
            vis,
            name,
            text,
            span: Span::new(start, end),
        })
    }

    fn parse_named_decl_tail(&mut self) -> PResult<NamedDecl> {
        let start = self.bump().span.start;
        let name = self.expect_ident()?;
        let end = self.prev_end(start);
        Ok(NamedDecl {
            name,
            span: Span::new(start, end),
        })
    }

    /// Parses `invariant <name> { <PatternCall | FaroExpr> }`.
    /// Per `R4(c)`, commits to `PatternCall` only when its closing `)` is immediately followed by `}`.
    fn parse_invariant_tail(&mut self) -> PResult<InvariantDecl> {
        let start = self
            .expect(TokenKind::KwInvariant, "`invariant`")?
            .span
            .start;
        let name = self.expect_ident()?;
        let (body_comments, body, trailing_comments, end) = self.parse_invariant_body_block()?;
        Ok(InvariantDecl {
            name,
            body_comments,
            body,
            trailing_comments,
            span: Span::new(start, end),
        })
    }

    pub(crate) fn parse_invariant_body_block(
        &mut self,
    ) -> PResult<(
        Vec<crate::syntax::token::Comment>,
        InvariantBody,
        Vec<crate::syntax::token::Comment>,
        usize,
    )> {
        self.expect(TokenKind::LBrace, "`{`")?;
        let mut body_comments = self.reject_doc_comments_here();
        body_comments.extend(self.take_comments());
        let body = if self.at(TokenKind::Ident) {
            let saved = self.checkpoint();
            if let Ok(pat) = self.parse_pattern_call()
                && self.at(TokenKind::RBrace)
            {
                InvariantBody::Pattern(pat)
            } else {
                self.rollback(saved);
                InvariantBody::Expr(self.parse_expr()?)
            }
        } else {
            InvariantBody::Expr(self.parse_expr()?)
        };
        let mut trailing_comments = self.reject_doc_comments_here();
        trailing_comments.extend(self.take_comments());
        let end = self.expect(TokenKind::RBrace, "`}`")?.span.end;
        Ok((body_comments, body, trailing_comments, end))
    }

    fn parse_component_tail(&mut self) -> PResult<ComponentDecl> {
        let start = self
            .expect(TokenKind::KwComponent, "`component`")?
            .span
            .start;
        let name = self.expect_ident()?;
        self.expect(TokenKind::LBrace, "`{`")?;
        let members = self.parse_recovered_list(
            &[TokenKind::RBrace, TokenKind::Eof],
            Self::parse_comp_member,
            is_comp_member_sync,
            |p| p.at(TokenKind::RBrace),
        );
        let trailing_comments = self.take_comments();
        let end = self.expect(TokenKind::RBrace, "`}`")?.span.end;
        Ok(ComponentDecl {
            name,
            members,
            trailing_comments,
            span: Span::new(start, end),
        })
    }

    /// Read generator arguments, distinguishing omission via the source table.
    ///
    /// # Errors
    /// Reports invalid argument lists and missing mandatory shipping pairs.
    pub(in crate::syntax) fn generator_args(
        &mut self,
    ) -> PResult<Vec<crate::syntax::ast::AttrItem>> {
        if self.authored() && !self.at(TokenKind::LParen) {
            return Ok(Vec::new());
        }
        self.parse_generator_pair()
    }

    fn parse_generator_pair(&mut self) -> PResult<Vec<crate::syntax::ast::AttrItem>> {
        record!(self, Arguments, Self::read_generator_pair)
    }

    fn read_generator_pair(&mut self) -> PResult<Vec<crate::syntax::ast::AttrItem>> {
        self.expect(TokenKind::LParen, "`(`")?;
        let args = if self.at(TokenKind::RParen) {
            Vec::new()
        } else {
            self.parse_attr_list()?
        };
        self.expect(TokenKind::RParen, "`)`")?;
        Ok(args)
    }

    pub(crate) fn parse_macro_decl(&mut self) -> PResult<MacroDecl> {
        record!(self, Generator, Self::read_macro_decl)
    }

    fn read_macro_decl(&mut self) -> PResult<MacroDecl> {
        let (path, start) = self.parse_at_path()?;
        let name = self.expect_ident()?;
        let args = self.generator_args()?;

        let (body, trailing_comments) = if self.eat(TokenKind::LBrace) {
            let items = self.parse_recovered_list(
                &[TokenKind::RBrace, TokenKind::Eof],
                Self::parse_macro_body_item,
                is_macro_body_sync,
                |p| p.at(TokenKind::RBrace),
            );
            let trailing = self.take_comments();
            self.expect(TokenKind::RBrace, "`}`")?;
            (Some(items), trailing)
        } else {
            (None, Vec::new())
        };
        let end = self.prev_end(start);
        Ok(MacroDecl {
            path,
            name,
            args,
            body,
            trailing_comments,
            span: Span::new(start, end),
        })
    }

    pub(crate) fn parse_macro_body_item(&mut self) -> PResult<MacroBodyItem> {
        record!(self, MacroBodyItem, Self::read_macro_body_item)
    }

    fn read_macro_body_item(&mut self) -> PResult<MacroBodyItem> {
        let (comments, description, start) = self.take_doc_and_comments();
        let name = self.expect_word()?;
        let kind = if self.eat(TokenKind::Colon) {
            MacroBodyKind::Field(self.parse_type_expr()?)
        } else if self.eat(TokenKind::Eq) {
            MacroBodyKind::Assign(self.parse_attr_val()?)
        } else {
            return Err(self.error_here("expected `:` or `=` in macro body item"));
        };
        self.optional_separator(true)?;
        let end = self.prev_end(start);
        Ok(MacroBodyItem {
            comments,
            description,
            name,
            kind,
            span: Span::new(start, end),
        })
    }
}
