//! Deterministic UTF-8 lexer for `.faro` v0.2 (`docs/lang/03-faro-v0.2-syntax-spec.md` §3.1).

use crate::diag::{Diagnostic, Span};
use crate::syntax::token::{Comment, Token, TokenKind};

/// Output of lexing a `.faro` v0.2 source string.
#[derive(Debug, Clone)]
pub struct LexOutput {
    pub tokens: Vec<Token>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Lexes a `.faro` v0.2 source file or op-line into tokens and lexical diagnostics.
#[must_use]
pub fn lex(source: &str) -> LexOutput {
    let mut scanner = Scanner::new(source);
    scanner.run();
    LexOutput {
        tokens: scanner.tokens,
        diagnostics: scanner.diagnostics,
    }
}

/// Unescapes a raw `.faro` string literal token (`"..."` or `"""..."""`) into plain text.
#[must_use]
pub fn unescape_str_lit(raw: &str) -> String {
    if let Some(inner) = raw
        .strip_prefix("\"\"\"")
        .and_then(|s| s.strip_suffix("\"\"\""))
    {
        return inner.to_owned();
    }
    let inner = raw
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(raw);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') | None => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Formats plain text as a double-quoted `.faro` string literal with standard escapes.
#[must_use]
pub fn escape_str_lit(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

struct Scanner<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    bol: bool,
    pending_comments: Vec<Comment>,
    tokens: Vec<Token>,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Scanner<'a> {
    const fn new(src: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            bol: true,
            pending_comments: Vec::new(),
            tokens: Vec::new(),
            diagnostics: Vec::new(),
        }
    }

    fn run(&mut self) {
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            match b {
                b'\n' => {
                    self.pos += 1;
                    self.bol = true;
                }
                b' ' | b'\t' | b'\r' => {
                    self.pos += 1;
                }
                b'/' if self.peek_byte(1) == Some(b'/') => {
                    // Rule R2: exact 3 slashes `///` (not `////+`) lex as DocComment.
                    if self.peek_byte(2) == Some(b'/') && self.peek_byte(3) != Some(b'/') {
                        self.scan_doc_comment();
                    } else {
                        self.scan_line_comment();
                    }
                }
                b'/' if self.peek_byte(1) == Some(b'*') => self.scan_block_comment(),
                b'"' => self.scan_string(),
                b'\'' => self.scan_tag(),
                b'@' => self.scan_at(),
                b'0'..=b'9' => self.scan_number(),
                b'A'..=b'Z' | b'a'..=b'z' | b'_' => self.scan_ident_or_kw(),
                _ => self.scan_punct(),
            }
        }

        let eof_span = Span::new(self.pos, self.pos);
        let leading_comments = std::mem::take(&mut self.pending_comments);
        self.tokens.push(Token {
            kind: TokenKind::Eof,
            span: eof_span,
            text: String::new(),
            at_bol: true,
            leading_comments,
        });
    }

    fn peek_byte(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.pos + offset).copied()
    }

    fn emit(&mut self, kind: TokenKind, start: usize, end: usize) {
        self.emit_with_text(kind, start, end, self.src[start..end].to_owned());
    }

    fn emit_with_text(&mut self, kind: TokenKind, start: usize, end: usize, text: String) {
        let leading_comments = std::mem::take(&mut self.pending_comments);
        self.tokens.push(Token {
            kind,
            span: Span::new(start, end),
            text,
            at_bol: self.bol,
            leading_comments,
        });
        self.bol = false;
    }

    fn scan_doc_comment(&mut self) {
        let start = self.pos;
        self.pos += 3;
        while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
            self.pos += 1;
        }
        let body = &self.src[start + 3..self.pos];
        let body = body.strip_suffix('\r').unwrap_or(body);
        // Strip at most one leading ASCII space so indented Markdown lists/code blocks survive.
        let body = body.strip_prefix(' ').unwrap_or(body);
        self.emit_with_text(TokenKind::DocComment, start, self.pos, body.to_owned());
    }

    fn scan_line_comment(&mut self) {
        let start = self.pos;
        self.pos += 2;
        while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
            self.pos += 1;
        }
        let text = &self.src[start..self.pos];
        let text = text.strip_suffix('\r').unwrap_or(text);
        self.pending_comments.push(Comment {
            span: Span::new(start, self.pos),
            text: text.to_owned(),
            is_block: false,
        });
    }

    fn scan_block_comment(&mut self) {
        let start = self.pos;
        let mut depth = 0usize;
        while self.pos < self.bytes.len() {
            if self.bytes[self.pos] == b'/' && self.peek_byte(1) == Some(b'*') {
                depth += 1;
                self.pos += 2;
            } else if self.bytes[self.pos] == b'*' && self.peek_byte(1) == Some(b'/') {
                depth -= 1;
                self.pos += 2;
                if depth == 0 {
                    self.pending_comments.push(Comment {
                        span: Span::new(start, self.pos),
                        text: self.src[start..self.pos].to_owned(),
                        is_block: true,
                    });
                    return;
                }
            } else {
                if self.bytes[self.pos] == b'\n' {
                    self.bol = true;
                }
                self.pos += 1;
            }
        }
        self.diagnostics.push(Diagnostic::error(
            "E_LEX_UNTERMINATED_COMMENT",
            Span::new(start, self.pos),
            "unterminated block comment",
        ));
    }

    fn scan_string(&mut self) {
        let start = self.pos;
        if self.bytes[self.pos..].starts_with(b"\"\"\"") {
            self.pos += 3;
            while self.pos < self.bytes.len() {
                if self.bytes[self.pos..].starts_with(b"\"\"\"") {
                    self.pos += 3;
                    self.emit(TokenKind::StrLit, start, self.pos);
                    return;
                }
                self.pos += 1;
            }
            self.diagnostics.push(Diagnostic::error(
                "E_LEX_UNTERMINATED_STR",
                Span::new(start, self.pos),
                "unterminated triple-quoted string literal",
            ));
            return;
        }

        self.pos += 1;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'\\' {
                self.pos = (self.pos + 2).min(self.bytes.len());
            } else if b == b'"' {
                self.pos += 1;
                self.emit(TokenKind::StrLit, start, self.pos);
                return;
            } else {
                self.pos += 1;
            }
        }
        self.diagnostics.push(Diagnostic::error(
            "E_LEX_UNTERMINATED_STR",
            Span::new(start, self.pos),
            "unterminated string literal",
        ));
    }

    fn scan_tag(&mut self) {
        let start = self.pos;
        let next = self.peek_byte(1);
        if matches!(next, Some(b'A'..=b'Z' | b'a'..=b'z' | b'_')) {
            let mut end = self.pos + 2;
            while let Some(b) = self.bytes.get(end).copied() {
                if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
                    end += 1;
                } else {
                    break;
                }
            }
            if self.bytes.get(end).copied() == Some(b'\'') {
                self.pos = end + 1;
                self.emit(TokenKind::TagLit, start, self.pos);
                return;
            }
        }
        self.pos += 1;
        self.diagnostics.push(Diagnostic::error(
            "E_LEX_INVALID_TAG",
            Span::new(start, self.pos),
            "invalid tag literal; expected `'Ident'`",
        ));
    }

    fn scan_at(&mut self) {
        let start = self.pos;
        if matches!(self.peek_byte(1), Some(b'A'..=b'Z' | b'a'..=b'z' | b'_')) {
            self.pos += 2;
            while let Some(b) = self.bytes.get(self.pos).copied() {
                if b.is_ascii_alphanumeric() || b == b'_' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            self.emit(TokenKind::AtIdent, start, self.pos);
        } else {
            self.pos += 1;
            self.emit(TokenKind::At, start, self.pos);
        }
    }

    fn scan_number(&mut self) {
        let start = self.pos;
        while let Some(b) = self.bytes.get(self.pos).copied() {
            if b.is_ascii_digit()
                || (b == b'_' && self.peek_byte(1).is_some_and(|n| n.is_ascii_digit()))
            {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.bytes.get(self.pos).copied() == Some(b'.')
            && self.peek_byte(1).is_some_and(|b| b.is_ascii_digit())
        {
            self.pos += 1;
            while self.bytes.get(self.pos).is_some_and(u8::is_ascii_digit) {
                self.pos += 1;
            }
            self.emit(TokenKind::DecLit, start, self.pos);
        } else {
            self.emit(TokenKind::IntLit, start, self.pos);
        }
    }

    fn scan_ident_or_kw(&mut self) {
        let start = self.pos;
        self.pos += 1;
        while let Some(b) = self.bytes.get(self.pos).copied() {
            if b.is_ascii_alphanumeric() || b == b'_' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let word = &self.src[start..self.pos];
        let kind = TokenKind::from_keyword(word).unwrap_or(TokenKind::Ident);
        self.emit(kind, start, self.pos);
    }

    fn scan_punct(&mut self) {
        let start = self.pos;
        let rest = &self.src[self.pos..];

        if rest.starts_with("~>") {
            self.pos += 2;
            self.diagnostics.push(Diagnostic::error(
                "E_LEX_RETIRED_SYNTAX",
                Span::new(start, self.pos),
                "`~>` counter delta syntax is retired in .faro 0.2; use `{ counter += 1 }`",
            ));
            return;
        }
        if rest.starts_with('#') {
            self.pos += 1;
            self.diagnostics.push(Diagnostic::error(
                "E_LEX_RETIRED_SYNTAX",
                Span::new(start, self.pos),
                "`#` outcome sigil is retired in .faro 0.2; use `.logic_err('Tag')` or `.env_err('Tag')`",
            ));
            return;
        }

        let matched: Option<(TokenKind, usize)> = if rest.starts_with("...") {
            Some((TokenKind::Ellipsis, 3))
        } else if rest.starts_with("..") {
            Some((TokenKind::DotDot, 2))
        } else if rest.starts_with("::") {
            Some((TokenKind::ColonColon, 2))
        } else if rest.starts_with("->") {
            Some((TokenKind::Arrow, 2))
        } else if rest.starts_with("=>") {
            Some((TokenKind::FatArrow, 2))
        } else if rest.starts_with("==") {
            Some((TokenKind::EqEq, 2))
        } else if rest.starts_with("!=") {
            Some((TokenKind::BangEq, 2))
        } else if rest.starts_with("<=") {
            Some((TokenKind::LtEq, 2))
        } else if rest.starts_with(">=") {
            Some((TokenKind::GtEq, 2))
        } else if rest.starts_with("&&") {
            Some((TokenKind::AmpAmp, 2))
        } else if rest.starts_with("||") {
            Some((TokenKind::PipePipe, 2))
        } else if rest.starts_with("+=") {
            Some((TokenKind::PlusEq, 2))
        } else if rest.starts_with("-=") {
            Some((TokenKind::MinusEq, 2))
        } else {
            Self::single_punct(self.bytes[self.pos]).map(|k| (k, 1))
        };

        if let Some((kind, len)) = matched {
            self.pos += len;
            self.emit(kind, start, self.pos);
        } else {
            let ch = rest.chars().next().map_or(1, char::len_utf8);
            self.pos += ch;
            let bad = &self.src[start..self.pos];
            self.diagnostics.push(Diagnostic::error(
                "E_LEX_UNEXPECTED_CHAR",
                Span::new(start, self.pos),
                format!("unexpected character `{bad}`"),
            ));
        }
    }

    const fn single_punct(b: u8) -> Option<TokenKind> {
        match b {
            b'.' => Some(TokenKind::Dot),
            b'!' => Some(TokenKind::Bang),
            b'?' => Some(TokenKind::Question),
            b':' => Some(TokenKind::Colon),
            b',' => Some(TokenKind::Comma),
            b';' => Some(TokenKind::Semi),
            b'(' => Some(TokenKind::LParen),
            b')' => Some(TokenKind::RParen),
            b'[' => Some(TokenKind::LBracket),
            b']' => Some(TokenKind::RBracket),
            b'{' => Some(TokenKind::LBrace),
            b'}' => Some(TokenKind::RBrace),
            b'<' => Some(TokenKind::Lt),
            b'>' => Some(TokenKind::Gt),
            b'+' => Some(TokenKind::Plus),
            b'-' => Some(TokenKind::Minus),
            b'*' => Some(TokenKind::Star),
            b'=' => Some(TokenKind::Eq),
            b'|' => Some(TokenKind::Pipe),
            _ => None,
        }
    }
}

/// Original gap preceding each token, including EOF and its trailing trivia.
#[cfg(feature = "m9-stage")]
pub(super) fn gaps(tokens: &[Token]) -> Vec<Span> {
    let mut end = 0;
    tokens
        .iter()
        .map(|token| {
            let start = end;
            end = token.span.end;
            Span::new(start, token.span.start)
        })
        .collect()
}

/// Keep carriage returns in the source gap, outside the body of line comments.
#[cfg(feature = "m9-stage")]
pub(super) fn lex_authored(text: &str) -> LexOutput {
    let mut output = lex(text);
    for token in &mut output.tokens {
        for comment in &mut token.leading_comments {
            if !comment.is_block {
                comment.span.end = comment.span.start + comment.text.len();
            }
        }
    }
    output
}
