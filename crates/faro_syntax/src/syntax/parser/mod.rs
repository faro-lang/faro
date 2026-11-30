//! Recursive-descent LL(2) parser with multi-error recovery for `.faro` v0.1.

mod decls;
mod flows;
mod ports;

use crate::diag::{Diagnostic, Span};
use crate::syntax::ParseResult;
use crate::syntax::ast::{
    FieldPath, File, ImportGroupItem, ImportSpec, ImportTail, Path, Ref, TopEntry, TopEntryKind,
    Visibility,
};
use crate::syntax::token::{Comment, Token, TokenKind};

pub(crate) type PResult<T> = Result<T, Diagnostic>;

/// Parses a token stream produced by [`crate::syntax::lexer::lex`] into a [`File`].
#[must_use]
pub fn parse_tokens(tokens: Vec<Token>, lex_diagnostics: Vec<Diagnostic>) -> ParseResult<File> {
    let mut parser = Parser::new(tokens, lex_diagnostics);
    let file = match parser.parse_file() {
        Ok(file) => Some(file),
        Err(diag) => {
            parser.diagnostics.push(diag);
            None
        }
    };
    ParseResult {
        value: file,
        diagnostics: parser.diagnostics,
    }
}

pub(crate) struct Parser {
    pub(crate) tokens: Vec<Token>,
    pub(crate) pos: usize,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

impl Parser {
    pub(crate) const fn new(tokens: Vec<Token>, diagnostics: Vec<Diagnostic>) -> Self {
        Self {
            tokens,
            pos: 0,
            diagnostics,
        }
    }

    pub(crate) fn peek(&self, offset: usize) -> &Token {
        let idx = (self.pos + offset).min(self.tokens.len().saturating_sub(1));
        &self.tokens[idx]
    }

    pub(crate) fn at(&self, kind: TokenKind) -> bool {
        self.peek(0).kind == kind
    }

    pub(crate) fn at_offset(&self, offset: usize, kind: TokenKind) -> bool {
        self.peek(offset).kind == kind
    }

    pub(crate) fn at_ctx(&self, word: &str) -> bool {
        let tok = self.peek(0);
        tok.kind == TokenKind::Ident && tok.text == word
    }

    pub(crate) fn at_ctx_offset(&self, offset: usize, word: &str) -> bool {
        let tok = self.peek(offset);
        tok.kind == TokenKind::Ident && tok.text == word
    }

    pub(crate) fn bump(&mut self) -> Token {
        let tok = self.peek(0).clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    pub(crate) fn take_comments(&mut self) -> Vec<Comment> {
        if self.pos < self.tokens.len() {
            std::mem::take(&mut self.tokens[self.pos].leading_comments)
        } else {
            Vec::new()
        }
    }

    pub(crate) fn eat(&mut self, kind: TokenKind) -> bool {
        if self.at(kind) {
            self.bump();
            true
        } else {
            false
        }
    }

    pub(crate) fn expect(&mut self, kind: TokenKind, label: &str) -> PResult<Token> {
        if self.at(kind) {
            Ok(self.bump())
        } else {
            Err(self.error_here(format!(
                "expected {label}, found `{}`",
                self.current_label()
            )))
        }
    }

    pub(crate) fn expect_ctx(&mut self, word: &str) -> PResult<Token> {
        if self.at_ctx(word) {
            Ok(self.bump())
        } else {
            Err(self.error_here(format!(
                "expected `{word}`, found `{}`",
                self.current_label()
            )))
        }
    }

    pub(crate) fn expect_ident(&mut self) -> PResult<String> {
        let tok = self.peek(0);
        if tok.kind == TokenKind::Ident {
            Ok(self.bump().text)
        } else if tok.kind.is_keyword() {
            Err(self.error_here(format!(
                "expected identifier, found reserved keyword `{}`",
                tok.text
            )))
        } else {
            Err(self.error_here(format!(
                "expected identifier, found `{}`",
                self.current_label()
            )))
        }
    }

    pub(crate) fn expect_word(&mut self) -> PResult<String> {
        if self.peek(0).kind.is_word() {
            Ok(self.bump().text)
        } else {
            Err(self.error_here(format!("expected name, found `{}`", self.current_label())))
        }
    }

    pub(crate) fn expect_tag(&mut self) -> PResult<String> {
        Ok(self.expect(TokenKind::TagLit, "tag literal")?.text)
    }

    pub(crate) fn expect_str(&mut self) -> PResult<String> {
        Ok(self.expect(TokenKind::StrLit, "string literal")?.text)
    }

    pub(crate) fn expect_int(&mut self) -> PResult<String> {
        Ok(self.expect(TokenKind::IntLit, "integer literal")?.text)
    }

    pub(crate) fn expect_eof(&self) -> PResult<()> {
        if self.at(TokenKind::Eof) {
            Ok(())
        } else {
            Err(self.error_here(format!(
                "unexpected trailing token `{}`",
                self.current_label()
            )))
        }
    }

    pub(crate) fn error_here(&self, message: impl Into<String>) -> Diagnostic {
        Diagnostic::error("E_PARSE", self.peek(0).span, message)
    }

    fn current_label(&self) -> &str {
        let tok = self.peek(0);
        if tok.kind == TokenKind::Eof {
            "<EOF>"
        } else {
            &tok.text
        }
    }

    fn skip_to_recovery<F>(&mut self, start_pos: usize, is_sync: F)
    where
        F: Fn(&[Token], usize) -> bool,
    {
        let mut idx = (start_pos + 1).min(self.tokens.len().saturating_sub(1));
        let mut depth = 0usize;
        while idx < self.tokens.len() {
            let tok = &self.tokens[idx];
            match tok.kind {
                TokenKind::Eof => break,
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                _ if depth == 0 && tok.at_bol && is_sync(&self.tokens, idx) => break,
                _ => {}
            }
            idx += 1;
        }
        self.pos = idx;
    }

    fn parse_recovered_list<T, P, S, U>(
        &mut self,
        mut parse_item: P,
        is_sync: S,
        is_end: U,
    ) -> Vec<T>
    where
        P: FnMut(&mut Self) -> PResult<T>,
        S: Fn(&[Token], usize) -> bool,
        U: Fn(&Self) -> bool,
    {
        let mut items = Vec::new();
        while !self.at(TokenKind::Eof) && !is_end(self) {
            let start = self.pos;
            match parse_item(self) {
                Ok(item) => items.push(item),
                Err(diag) => {
                    self.diagnostics.push(diag);
                    self.skip_to_recovery(start, &is_sync);
                }
            }
            if self.pos == start && !self.at(TokenKind::Eof) {
                self.pos += 1;
            }
        }
        items
    }

    fn parse_file(&mut self) -> PResult<File> {
        let start = self.peek(0).span.start;
        let version = if self.at_ctx("faro") {
            self.bump();
            let mut ver = self.expect(TokenKind::DecLit, "version number")?.text;
            if self.eat(TokenKind::Dot) {
                let patch = self.expect_int()?;
                ver.push('.');
                ver.push_str(&patch);
            }
            Some(ver)
        } else {
            None
        };

        self.expect(TokenKind::KwNamespace, "`namespace`")?;
        let namespace = self.parse_path()?;
        let description = self.parse_opt_description()?;
        let entries = self.parse_recovered_list(Self::parse_top_entry, is_top_entry_sync, |p| {
            p.at(TokenKind::Eof)
        });
        let trailing_comments = self.take_comments();
        let end = self.peek(0).span.end;
        Ok(File {
            version,
            namespace,
            description,
            entries,
            trailing_comments,
            span: Span::new(start, end),
        })
    }

    fn parse_top_entry(&mut self) -> PResult<TopEntry> {
        let comments = self.take_comments();
        let start = self.peek(0).span.start;

        if self.at(TokenKind::KwUse) {
            let spec = self.parse_use_decl()?;
            let end = self.prev_end(start);
            return Ok(TopEntry {
                comments,
                attrs: Vec::new(),
                vis: None,
                kind: TopEntryKind::Use(spec),
                span: Span::new(start, end),
            });
        }
        if self.at(TokenKind::KwAssumptions) {
            let entries = self.parse_assumptions_block()?;
            let end = self.prev_end(start);
            return Ok(TopEntry {
                comments,
                attrs: Vec::new(),
                vis: None,
                kind: TopEntryKind::Assumptions(entries),
                span: Span::new(start, end),
            });
        }

        let mut attrs = Vec::new();
        while self.at(TokenKind::AtIdent) {
            attrs.push(self.parse_attr()?);
        }
        let vis = self.parse_opt_vis()?;

        let kind = if self.at(TokenKind::KwImport) {
            TopEntryKind::Import(self.parse_import_tail()?)
        } else {
            self.parse_item_tail()?
        };
        let end = self.prev_end(start);
        Ok(TopEntry {
            comments,
            attrs,
            vis,
            kind,
            span: Span::new(start, end),
        })
    }

    fn prev_end(&self, fallback: usize) -> usize {
        if self.pos > 0 {
            self.tokens[self.pos - 1].span.end
        } else {
            fallback
        }
    }

    pub(crate) fn parse_opt_description(&mut self) -> PResult<Option<String>> {
        if self.at_ctx("description") && self.at_offset(1, TokenKind::StrLit) {
            self.bump();
            Ok(Some(self.expect_str()?))
        } else {
            Ok(None)
        }
    }

    fn parse_opt_desc_block(&mut self) -> PResult<Option<String>> {
        if self.eat(TokenKind::LBrace) {
            self.expect_ctx("description")?;
            let text = self.expect_str()?;
            self.expect(TokenKind::RBrace, "`}`")?;
            Ok(Some(text))
        } else {
            Ok(None)
        }
    }

    fn parse_use_decl(&mut self) -> PResult<ImportSpec> {
        self.expect(TokenKind::KwUse, "`use`")?;
        self.parse_import_spec_after_kw()
    }

    fn parse_import_tail(&mut self) -> PResult<ImportSpec> {
        self.expect(TokenKind::KwImport, "`import`")?;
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
                let name = self.expect_ident()?;
                let alias = if self.at_ctx("as") {
                    self.bump();
                    Some(self.expect_ident()?)
                } else {
                    None
                };
                items.push(ImportGroupItem { name, alias });
                if !self.eat(TokenKind::Comma) {
                    break;
                }
            }
            self.expect(TokenKind::RBrace, "`}`")?;
            ImportTail::Group(items)
        } else {
            ImportTail::Plain
        };
        Ok(ImportSpec { path, tail })
    }

    fn parse_opt_vis(&mut self) -> PResult<Option<Visibility>> {
        if self.eat(TokenKind::KwInternal) {
            return Ok(Some(Visibility::Internal));
        }
        if self.eat(TokenKind::KwPub) {
            if self.eat(TokenKind::LParen) {
                let vis = if self.at_ctx("parent") {
                    self.bump();
                    Visibility::PubParent
                } else if self.at_ctx("in") {
                    self.bump();
                    Visibility::PubIn(self.parse_path()?)
                } else {
                    return Err(self.error_here("expected `parent` or `in <Path>` after `pub(`"));
                };
                self.expect(TokenKind::RParen, "`)`")?;
                return Ok(Some(vis));
            }
            return Ok(Some(Visibility::Pub));
        }
        Ok(None)
    }

    pub(crate) fn parse_path(&mut self) -> PResult<Path> {
        let mut segments = vec![self.expect_ident()?];
        while self.at(TokenKind::ColonColon) && self.at_offset(1, TokenKind::Ident) {
            self.bump();
            segments.push(self.expect_ident()?);
        }
        Ok(Path { segments })
    }

    pub(crate) fn parse_field_path(&mut self) -> PResult<FieldPath> {
        let path = self.parse_path()?;
        let mut fields = Vec::new();
        while self.eat(TokenKind::Dot) {
            fields.push(self.expect_word()?);
        }
        Ok(FieldPath { path, fields })
    }

    pub(crate) fn parse_ref(&mut self) -> PResult<Ref> {
        let field_path = self.parse_field_path()?;
        let tag = if self.eat(TokenKind::Hash) {
            Some(self.expect_tag()?)
        } else {
            None
        };
        Ok(Ref { field_path, tag })
    }

    fn parse_item_tail(&mut self) -> PResult<TopEntryKind> {
        match self.peek(0).kind {
            TokenKind::KwDatastore => Ok(TopEntryKind::Datastore(self.parse_datastore_tail()?)),
            TokenKind::KwAssumption => Ok(TopEntryKind::Assumption(self.parse_assumption_tail()?)),
            TokenKind::KwSchema => Ok(TopEntryKind::Schema(self.parse_schema_tail()?)),
            TokenKind::KwType => Ok(TopEntryKind::Type(self.parse_type_tail()?)),
            TokenKind::KwSpec => Ok(TopEntryKind::SpecFn(self.parse_spec_fn_tail()?)),
            TokenKind::KwLock => Ok(TopEntryKind::Lock(self.parse_named_attr_tail()?)),
            TokenKind::KwObligation => Ok(TopEntryKind::Obligation(self.parse_named_attr_tail()?)),
            TokenKind::KwSource => Ok(TopEntryKind::Source(self.parse_named_attr_tail()?)),
            TokenKind::KwInvariant => Ok(TopEntryKind::Invariant(self.parse_invariant_tail()?)),
            TokenKind::KwComponent => Ok(TopEntryKind::Component(self.parse_component_tail()?)),
            TokenKind::KwFlow => Ok(TopEntryKind::Flow(self.parse_flow_tail()?)),
            TokenKind::Ident => Ok(TopEntryKind::Macro(self.parse_macro_tail()?)),
            _ => Err(self.error_here(format!(
                "expected top-level item, found `{}`",
                self.current_label()
            ))),
        }
    }
}

pub(super) fn is_top_entry_sync(toks: &[Token], i: usize) -> bool {
    let tok = &toks[i];
    matches!(
        tok.kind,
        TokenKind::KwDatastore
            | TokenKind::KwAssumptions
            | TokenKind::KwAssumption
            | TokenKind::KwSchema
            | TokenKind::KwType
            | TokenKind::KwSpec
            | TokenKind::KwLock
            | TokenKind::KwObligation
            | TokenKind::KwInvariant
            | TokenKind::KwComponent
            | TokenKind::KwFlow
            | TokenKind::KwSource
            | TokenKind::KwPub
            | TokenKind::KwInternal
            | TokenKind::KwUse
            | TokenKind::KwImport
            | TokenKind::AtIdent
    ) || (tok.kind == TokenKind::Ident
        && toks
            .get(i + 1)
            .is_some_and(|n| matches!(n.kind, TokenKind::ColonColon | TokenKind::Bang)))
}

pub(super) fn is_comp_member_sync(toks: &[Token], i: usize) -> bool {
    let tok = &toks[i];
    matches!(
        tok.kind,
        TokenKind::AtIdent
            | TokenKind::KwPub
            | TokenKind::KwInternal
            | TokenKind::KwMachine
            | TokenKind::KwPort
    ) || (tok.kind == TokenKind::Ident && tok.text == "compensation")
        || (tok.kind == TokenKind::Ident
            && toks
                .get(i + 1)
                .is_some_and(|n| matches!(n.kind, TokenKind::ColonColon | TokenKind::Bang)))
}

pub(super) fn is_port_body_sync(toks: &[Token], i: usize) -> bool {
    let tok = &toks[i];
    tok.kind == TokenKind::Ident
        && matches!(
            tok.text.as_str(),
            "description"
                | "requires"
                | "ok_when"
                | "ensures_ok"
                | "assumes"
                | "creates_on_ok"
                | "creates_on_fail"
                | "creates_on_env"
                | "discharges_on_ok"
                | "discharges_on_fail"
                | "discharges_if_active_on_ok"
                | "transforms_on_ok"
        )
}

pub(super) fn is_machine_member_sync(toks: &[Token], i: usize) -> bool {
    let tok = &toks[i];
    matches!(
        tok.kind,
        TokenKind::TagLit | TokenKind::AtIdent | TokenKind::LBracket
    ) || (tok.kind == TokenKind::Ident && matches!(tok.text.as_str(), "description" | "ghost"))
        || (tok.kind == TokenKind::Ident
            && toks.get(i + 1).is_some_and(|n| n.kind == TokenKind::Colon))
}

pub(super) fn is_schema_member_sync(toks: &[Token], i: usize) -> bool {
    toks[i].kind == TokenKind::AtIdent
        || (toks[i].kind.is_word()
            && toks
                .get(i + 1)
                .is_some_and(|n| matches!(n.kind, TokenKind::Colon | TokenKind::Eq)))
}

pub(super) fn is_step_sync(toks: &[Token], i: usize) -> bool {
    let tok = &toks[i];
    tok.kind == TokenKind::Ident
        && (matches!(tok.text.as_str(), "step" | "compensate")
            || toks.get(i + 1).is_some_and(|n| n.kind == TokenKind::Colon))
}

pub(super) fn is_macro_body_sync(toks: &[Token], i: usize) -> bool {
    (toks[i].kind == TokenKind::Ident && toks[i].text == "description")
        || (toks[i].kind.is_word()
            && toks
                .get(i + 1)
                .is_some_and(|n| matches!(n.kind, TokenKind::Colon | TokenKind::Eq)))
}
