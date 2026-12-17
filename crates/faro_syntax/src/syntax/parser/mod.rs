//! Left-factored LL(2) recursive-descent parser with multi-error recovery for `.faro` v0.2
//! (`docs/lang/03-faro-v0.2-syntax-spec.md` §5).

mod decls;
mod flows;
#[cfg(feature = "m9-stage")]
mod policy;
mod ports_machines;
mod schemas_types;
#[cfg(feature = "m9-stage")]
mod settings;

use crate::diag::{Diagnostic, Span};
use crate::syntax::ParseResult;
use crate::syntax::ast::{AttrItem, FieldPath, File, Path, TopEntry, Visibility};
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

/// Transactional cursor for speculative productions.
#[derive(Clone, Copy)]
pub(super) struct Checkpoint {
    pos: usize,
    diagnostics: usize,
    #[cfg(feature = "m9-stage")]
    lengths: (usize, usize, usize),
    #[cfg(feature = "m9-stage")]
    binary_height: usize,
    #[cfg(feature = "m9-stage")]
    trivia_and_locations: (Option<usize>, usize),
    #[cfg(feature = "m9-stage")]
    failed_prefix: Option<usize>,
    #[cfg(feature = "m9-stage")]
    repairs: (usize, Option<(Span, Span)>),
}

pub(crate) struct Parser {
    /// Absent on every shipping entry point, even when features are unified.
    #[cfg(feature = "m9-stage")]
    pub(super) recorder: Option<super::authored::Recorder>,
    pub(crate) tokens: Vec<Token>,
    pub(crate) pos: usize,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

impl Parser {
    pub(crate) fn new(mut tokens: Vec<Token>, diagnostics: Vec<Diagnostic>) -> Self {
        if tokens.last().is_none_or(|t| t.kind != TokenKind::Eof) {
            let end = tokens.last().map_or(0, |t| t.span.end);
            tokens.push(Token {
                kind: TokenKind::Eof,
                span: Span::new(end, end),
                text: String::new(),
                at_bol: true,
                leading_comments: Vec::new(),
            });
        }
        Self {
            tokens,
            pos: 0,
            #[cfg(feature = "m9-stage")]
            recorder: None,
            diagnostics,
        }
    }

    /// Only a candidate entry point enables recording and candidate productions.
    pub(super) const fn authored(&self) -> bool {
        #[cfg(feature = "m9-stage")]
        {
            self.recorder.is_some()
        }
        #[cfg(not(feature = "m9-stage"))]
        {
            let _ = self;
            false
        }
    }

    /// Save a production boundary, including the append-only source tables.
    pub(super) const fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            pos: self.pos,
            diagnostics: self.diagnostics.len(),
            #[cfg(feature = "m9-stage")]
            failed_prefix: match &self.recorder {
                Some(r) => r.failed_prefix,
                None => None,
            },
            #[cfg(feature = "m9-stage")]
            repairs: match &self.recorder {
                Some(r) => (r.repairs.len(), r.missing),
                None => (0, None),
            },
            #[cfg(feature = "m9-stage")]
            trivia_and_locations: match &self.recorder {
                Some(r) => (r.taken, r.locations.len()),
                None => (None, 0),
            },
            #[cfg(feature = "m9-stage")]
            binary_height: match &self.recorder {
                Some(r) => r.binary_height,
                None => 0,
            },
            #[cfg(feature = "m9-stage")]
            lengths: match &self.recorder {
                Some(r) => (r.nodes.len(), r.sites.len(), r.recovery.len()),
                None => (0, 0, 0),
            },
        }
    }

    /// Undo every effect of a speculative read. Authored trivia stays immutable.
    pub(super) fn rollback(&mut self, saved: Checkpoint) {
        self.pos = saved.pos;
        self.diagnostics.truncate(saved.diagnostics);
        #[cfg(feature = "m9-stage")]
        if let Some(r) = &mut self.recorder {
            r.binary_height = saved.binary_height;
            r.taken = saved.trivia_and_locations.0;
            r.failed_prefix = saved.failed_prefix;
            r.repairs.truncate(saved.repairs.0);
            r.missing = saved.repairs.1;
            r.locations.truncate(saved.trivia_and_locations.1);
            r.nodes.truncate(saved.lengths.0);
            r.sites.truncate(saved.lengths.1);
            r.recovery.truncate(saved.lengths.2);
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

    pub(crate) fn bump(&mut self) -> Token {
        let tok = self.peek(0).clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    pub(crate) fn take_comments(&mut self) -> Vec<Comment> {
        #[cfg(feature = "m9-stage")]
        if let Some(record) = &mut self.recorder {
            if record.taken.replace(self.pos) == Some(self.pos) {
                return Vec::new();
            }
            return self.peek(0).leading_comments.clone();
        }
        if self.pos < self.tokens.len() {
            std::mem::take(&mut self.tokens[self.pos].leading_comments)
        } else {
            Vec::new()
        }
    }

    /// Consumes consecutive `DocComment` tokens and merges `leading_comments` across all consumed
    /// doc tokens plus the following token (`R2`), returning `(comments, description, start_byte)`.
    pub(crate) fn take_doc_and_comments(&mut self) -> (Vec<Comment>, Option<String>, usize) {
        let mut comments = Vec::new();
        let mut doc_lines = Vec::new();
        let start = self.peek(0).span.start;

        while self.at(TokenKind::DocComment) {
            comments.extend(self.take_comments());
            let tok = self.bump();
            doc_lines.push(tok.text);
        }
        comments.extend(self.take_comments());

        let description = if doc_lines.is_empty() {
            None
        } else {
            Some(doc_lines.join("\n"))
        };
        (comments, description, start)
    }

    /// Checks whether consecutive `DocComment` tokens sit immediately before one of `stop_kinds`
    /// (e.g. `}` or `EOF`). If so, consumes them, emits `E_UNATTACHED_DOC_COMMENT`, preserves any
    /// interleaved non-doc comments on the stop token, and returns `true`.
    pub(crate) fn check_trailing_doc_before(&mut self, stop_kinds: &[TokenKind]) -> bool {
        if !self.at(TokenKind::DocComment) {
            return false;
        }
        let mut look = 0usize;
        while self.at_offset(look, TokenKind::DocComment) {
            look += 1;
        }
        if !stop_kinds.contains(&self.peek(look).kind) {
            return false;
        }

        let start = self.peek(0).span.start;
        let mut end = self.peek(0).span.end;
        let mut preserved = Vec::new();
        while self.at(TokenKind::DocComment) {
            preserved.extend(self.take_comments());
            let tok = self.bump();
            end = tok.span.end;
        }
        if !self.authored() && !preserved.is_empty() && self.pos < self.tokens.len() {
            let mut next = std::mem::take(&mut self.tokens[self.pos].leading_comments);
            preserved.append(&mut next);
            self.tokens[self.pos].leading_comments = preserved;
        }
        self.diagnostics.push(Diagnostic::error(
            "E_UNATTACHED_DOC_COMMENT",
            Span::new(start, end),
            "doc comment `///` is not attached to any declaration",
        ));
        true
    }

    /// Emits `E_UNATTACHED_DOC_COMMENT` if any `///` comments precede a non-doc-attachable token.
    pub(crate) fn reject_doc_comments_here(&mut self) -> Vec<Comment> {
        let mut preserved = Vec::new();
        if !self.at(TokenKind::DocComment) {
            return preserved;
        }
        let start = self.peek(0).span.start;
        let mut end = self.peek(0).span.end;
        while self.at(TokenKind::DocComment) {
            preserved.extend(self.take_comments());
            let tok = self.bump();
            end = tok.span.end;
        }
        self.diagnostics.push(Diagnostic::error(
            "E_UNATTACHED_DOC_COMMENT",
            Span::new(start, end),
            "doc comment `///` is not attached to any declaration",
        ));
        preserved
    }

    pub(crate) fn eat(&mut self, kind: TokenKind) -> bool {
        if self.at(kind) {
            self.bump();
            true
        } else {
            false
        }
    }

    // A member terminator is optional even between two adjacent declarations.
    // Mark that exact token so a required argument separator is never erased.
    fn optional_separator(&mut self, comma: bool) -> PResult<()> {
        if self.at(TokenKind::Semi) || (comma && self.at(TokenKind::Comma)) {
            return record!(self, OptionalSeparator, |p: &mut Self| {
                p.bump();
                Ok(())
            });
        }
        Ok(())
    }

    pub(crate) fn expect(&mut self, kind: TokenKind, label: &str) -> PResult<Token> {
        if self.at(kind) {
            Ok(self.bump())
        } else {
            #[cfg(feature = "m9-stage")]
            if self.authored() {
                self.record_missing(kind);
            }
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

    pub(crate) fn current_label(&self) -> &str {
        let tok = self.peek(0);
        if tok.kind == TokenKind::Eof {
            "<EOF>"
        } else {
            &tok.text
        }
    }

    pub(crate) fn prev_end(&self, fallback: usize) -> usize {
        if self.pos > 0 {
            self.tokens[self.pos - 1].span.end
        } else {
            fallback
        }
    }

    /// Scans ahead past `@Path` (`AT_IDENT ("::" Word)*`) and returns `true` iff the immediately
    /// following token is `TokenKind::Ident` (generator `MacroDecl`), distinguishing it from
    /// decorator `MacroAttr` (`R4(a)`).
    pub(crate) fn is_macro_decl_ahead(&self) -> bool {
        if !self.at(TokenKind::AtIdent) {
            return false;
        }
        let mut look = 1usize;
        while self.at_offset(look, TokenKind::ColonColon) && self.peek(look + 1).kind.is_word() {
            look += 2;
        }
        self.at_offset(look, TokenKind::Ident)
    }

    pub(crate) fn parse_opt_bracket_attrs(
        &mut self,
        comments: &mut Vec<Comment>,
    ) -> PResult<Vec<AttrItem>> {
        if !self.at(TokenKind::LBracket) {
            return Ok(Vec::new());
        }
        #[cfg(feature = "m9-stage")]
        if self.authored() {
            let opener = self.pos;
            let result = self.settings(super::authored::SiteRole::Bracket);
            if let Some(record) = &mut self.recorder {
                record.failed_prefix = result.is_err().then_some(opener);
            }
            result?;
            return Ok(Vec::new());
        }
        comments.extend(self.take_comments());
        self.bump(); // `[`
        let attrs = if self.at(TokenKind::RBracket) {
            Vec::new()
        } else {
            self.parse_attr_list()?
        };
        self.expect(TokenKind::RBracket, "`]`")?;
        Ok(attrs)
    }

    pub(crate) fn parse_opt_vis(
        &mut self,
        comments: &mut Vec<Comment>,
    ) -> PResult<Option<Visibility>> {
        if !matches!(self.peek(0).kind, TokenKind::KwInternal | TokenKind::KwPub) {
            return Ok(None);
        }
        record!(self, Visibility, |p: &mut Self| p.read_visibility(comments))
    }

    fn read_visibility(&mut self, comments: &mut Vec<Comment>) -> PResult<Option<Visibility>> {
        if self.at(TokenKind::KwInternal) {
            comments.extend(self.take_comments());
            self.bump();
            return Ok(Some(Visibility::Internal));
        }
        if self.at(TokenKind::KwPub) {
            comments.extend(self.take_comments());
            self.bump();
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
        record!(self, Path, Self::read_path)
    }

    fn read_path(&mut self) -> PResult<Path> {
        let mut segments = vec![self.expect_ident()?];
        while self.at(TokenKind::ColonColon) && self.at_offset(1, TokenKind::Ident) {
            self.bump();
            segments.push(self.expect_ident()?);
        }
        Ok(Path { segments })
    }

    pub(crate) fn parse_field_path(&mut self) -> PResult<FieldPath> {
        record!(self, FieldPath, Self::read_field_path)
    }

    fn read_field_path(&mut self) -> PResult<FieldPath> {
        let path = self.parse_path()?;
        let mut fields = Vec::new();
        while self.eat(TokenKind::Dot) {
            fields.push(self.expect_word()?);
        }
        Ok(FieldPath { path, fields })
    }

    fn skip_to_recovery<F>(&mut self, start_pos: usize, is_sync: F)
    where
        F: Fn(&[Token], usize) -> bool,
    {
        #[cfg(feature = "m9-stage")]
        if self.authored() {
            self.recover_entry(start_pos, is_sync);
            return;
        }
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

    pub(crate) fn parse_recovered_list<T, P, S, U>(
        &mut self,
        stop_kinds: &[TokenKind],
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
            if self.check_trailing_doc_before(stop_kinds) {
                break;
            }
            let start = self.pos;
            match parse_item(self) {
                Ok(item) => items.push(item),
                Err(diag) => {
                    self.diagnostics.push(diag);
                    self.skip_to_recovery(start, &is_sync);
                    #[cfg(feature = "m9-stage")]
                    if self.authored() {
                        self.record_repair(start);
                    }
                }
            }
            if self.pos == start && !self.at(TokenKind::Eof) {
                self.pos += 1;
            }
        }
        items
    }

    fn parse_file(&mut self) -> PResult<File> {
        let (mut file, entries) = self.read_file(Self::parse_top_entry)?;
        file.entries = entries;
        Ok(file)
    }

    fn read_file<T>(&mut self, read: fn(&mut Self) -> PResult<T>) -> PResult<(File, Vec<T>)> {
        let start = self.peek(0).span.start;
        let mut header_comments = Vec::new();
        let version = if self.authored() && self.at_ctx("faro") {
            self.bump();
            let version = self.expect(TokenKind::DecLit, "version `0.3`")?;
            if version.text != "0.3" || self.at(TokenKind::Dot) {
                return Err(Diagnostic::error(
                    "E_PARSE",
                    version.span,
                    "expected exactly `0.3`",
                ));
            }
            Some(version.text)
        } else if self.at_ctx("faro") {
            header_comments.extend(self.take_comments());
            self.bump();
            let mut ver = self.expect(TokenKind::DecLit, "version number")?.text;
            if self.eat(TokenKind::Dot) {
                let patch = self.expect_int()?;
                ver.push('.');
                ver.push_str(&patch);
            }
            Some(ver)
        } else if self.at(TokenKind::DocComment) && self.doc_followed_by_faro() {
            header_comments.extend(self.reject_doc_comments_here());
            header_comments.extend(self.take_comments());
            self.bump(); // `faro`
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

        let (namespace_comments, description, _) = self.take_doc_and_comments();
        self.expect(TokenKind::KwNamespace, "`namespace`")?;
        let namespace = self.parse_path()?;

        let entries = self.parse_recovered_list(&[TokenKind::Eof], read, is_top_entry_sync, |p| {
            p.at(TokenKind::Eof)
        });
        let trailing_comments = self.take_comments();
        let end = self.peek(0).span.end;
        Ok((
            File {
                header_comments,
                version,
                namespace_comments,
                description,
                namespace,
                entries: Vec::new(),
                trailing_comments,
                span: Span::new(start, end),
            },
            entries,
        ))
    }

    fn doc_followed_by_faro(&self) -> bool {
        let mut look = 0usize;
        while self.at_offset(look, TokenKind::DocComment) {
            look += 1;
        }
        let tok = self.peek(look);
        tok.kind == TokenKind::Ident && tok.text == "faro"
    }

    fn parse_top_entry(&mut self) -> PResult<TopEntry> {
        let (mut comments, description, start) = self.take_doc_and_comments();

        let mut macro_attrs = Vec::new();
        while self.at(TokenKind::AtIdent) && !self.is_macro_decl_ahead() {
            comments.extend(self.take_comments());
            macro_attrs.push(self.parse_macro_attr()?);
        }

        let prefixed = !macro_attrs.is_empty() || self.at(TokenKind::LBracket);
        let bracket_attrs = self.parse_opt_bracket_attrs(&mut comments)?;
        let vis_start = self.peek(0).span.start;
        let vis = self.parse_opt_vis(&mut comments)?;
        let vis_end = self.prev_end(vis_start);
        comments.extend(self.take_comments());

        if self.authored()
            && prefixed
            && matches!(self.peek(0).kind, TokenKind::KwUse | TokenKind::KwImport)
        {
            return Err(self.error_here("unexpected prefix before import or use"));
        }
        let kind = self.parse_top_entry_tail()?;
        if vis.is_some()
            && matches!(
                kind,
                crate::syntax::ast::TopEntryKind::Use(_)
                    | crate::syntax::ast::TopEntryKind::Relaxations(_)
            )
        {
            self.diagnostics.push(Diagnostic::error(
                "E_PARSE",
                Span::new(vis_start, vis_end),
                "visibility modifier is not valid on `use` or `relaxations`",
            ));
        }
        let end = self.prev_end(start);
        Ok(TopEntry {
            comments,
            description,
            macro_attrs,
            bracket_attrs,
            vis,
            kind,
            span: Span::new(start, end),
        })
    }
}

pub(super) fn is_top_entry_sync(toks: &[Token], i: usize) -> bool {
    matches!(
        toks[i].kind,
        TokenKind::DocComment
            | TokenKind::AtIdent
            | TokenKind::LBracket
            | TokenKind::KwPub
            | TokenKind::KwInternal
            | TokenKind::KwImport
            | TokenKind::KwUse
            | TokenKind::KwRelaxations
            | TokenKind::KwDatastore
            | TokenKind::KwStruct
            | TokenKind::KwType
            | TokenKind::KwExtern
            | TokenKind::KwLock
            | TokenKind::KwObligation
            | TokenKind::KwSource
            | TokenKind::KwInvariant
            | TokenKind::KwMachine
            | TokenKind::KwComponent
            | TokenKind::KwFlow
    )
}

pub(super) fn is_comp_member_sync(toks: &[Token], i: usize) -> bool {
    matches!(
        toks[i].kind,
        TokenKind::DocComment
            | TokenKind::AtIdent
            | TokenKind::LBracket
            | TokenKind::KwPub
            | TokenKind::KwInternal
            | TokenKind::KwMachine
            | TokenKind::KwPort
    )
}

pub(super) fn is_schema_decl_sync(toks: &[Token], i: usize) -> bool {
    matches!(
        toks[i].kind,
        TokenKind::DocComment
            | TokenKind::LBracket
            | TokenKind::KwPub
            | TokenKind::KwInternal
            | TokenKind::KwSchema
    )
}

pub(super) fn is_schema_member_sync(toks: &[Token], i: usize) -> bool {
    matches!(toks[i].kind, TokenKind::DocComment | TokenKind::LBracket)
        || (toks[i].kind == TokenKind::Ident
            && matches!(toks[i].text.as_str(), "pk" | "unique" | "fk")
            && toks.get(i + 1).is_some_and(|n| n.kind == TokenKind::LParen))
        || (toks[i].kind.is_word() && toks.get(i + 1).is_some_and(|n| n.kind == TokenKind::Colon))
}

pub(super) fn is_machine_member_sync(toks: &[Token], i: usize) -> bool {
    matches!(
        toks[i].kind,
        TokenKind::DocComment | TokenKind::LBracket | TokenKind::TagLit
    ) || (toks[i].kind == TokenKind::Ident
        && (toks[i].text == "counter"
            || toks.get(i + 1).is_some_and(|n| n.kind == TokenKind::Colon)))
}

pub(super) fn is_flow_step_sync(toks: &[Token], i: usize) -> bool {
    matches!(
        toks[i].kind,
        TokenKind::DocComment | TokenKind::KwTransaction | TokenKind::KwLock
    ) || (toks[i].kind == TokenKind::Ident
        && toks.get(i + 1).is_some_and(|n| n.kind == TokenKind::Colon))
}

pub(super) fn is_macro_body_sync(toks: &[Token], i: usize) -> bool {
    toks[i].kind == TokenKind::DocComment
        || (toks[i].kind.is_word()
            && toks
                .get(i + 1)
                .is_some_and(|n| matches!(n.kind, TokenKind::Colon | TokenKind::Eq)))
}
