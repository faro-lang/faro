//! Full-document LSP 3.17 semantic token classification and delta encoding over `.faro` v0.2
//! lexical tokens (including `///` doc comments, `[...]` bracket attributes, `@Path` macro calls,
//! and all 41 reserved keywords).

use faro_syntax::diag::{SourceMap, Span};
use faro_syntax::v02::lexer::lex;
use faro_syntax::v02::token::{Token, TokenKind};

use crate::v02::catalog::Catalog;
use crate::v02::check::CheckReport;
use crate::v02::check::e0_resolve::SymbolKind;

use super::workspace::OpenDocument;

const TT_NAMESPACE: u32 = 0;
const TT_TYPE: u32 = 1;
const TT_STRUCT: u32 = 2;
const TT_ENUM: u32 = 3;
const TT_INTERFACE: u32 = 4;
const TT_METHOD: u32 = 5;
const TT_PROPERTY: u32 = 6;
const TT_VARIABLE: u32 = 7;
const TT_KEYWORD: u32 = 9;
const TT_MODIFIER: u32 = 10;
const TT_COMMENT: u32 = 11;
const TT_STRING: u32 = 12;
const TT_NUMBER: u32 = 13;
const TT_OPERATOR: u32 = 14;
const TT_DECORATOR: u32 = 15;
const TT_MACRO: u32 = 16;
const TT_ENUM_MEMBER: u32 = 17;

const MOD_DECLARATION: u32 = 1 << 0;
const MOD_READONLY: u32 = 1 << 1;
const MOD_DEFAULT_LIB: u32 = 1 << 2;

const BUILTIN_TYPES: &[&str] = &[
    "Int", "Text", "Bool", "Uuid", "Enum", "Id", "Fk", "Option", "List", "Map", "Instant", "Bytes",
    "Decimal", "Row", "Pick",
];

const CONTEXTUAL_KEYWORDS: &[&str] = &[
    "faro",
    "as",
    "fn",
    "distinct",
    "opaque",
    "requires",
    "ensures",
    "ok",
    "logic_err",
    "env_err",
    "creates",
    "discharges",
    "discharges_if_active",
    "transforms",
    "to",
    "counter",
    "uncertain",
    "timer",
    "self",
    "retry",
    "pk",
    "unique",
    "fk",
    "parent",
    "in",
    "always",
    "quiescence",
    "terminal_exit",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct RawToken {
    line: u32,
    start: u32,
    len: u32,
    token_type: u32,
    modifiers: u32,
}

/// Computes delta-encoded LSP semantic token integers (`[dLine, dStart, len, type, mods, ...]`).
#[must_use]
pub(super) fn compute_semantic_tokens(
    doc: &OpenDocument,
    ctx: Option<(&Catalog, &CheckReport)>,
) -> Vec<u32> {
    let lexed = lex(&doc.text);
    let current_ns = doc
        .last_good
        .as_ref()
        .map(|(_, _, f)| f.namespace.segments.join("::"));
    let mut raw = Vec::new();
    let mut bracket_depth = 0usize;

    for (idx, tok) in lexed.tokens.iter().enumerate() {
        for comment in &tok.leading_comments {
            push_multiline_span(
                &doc.text,
                &doc.source_map,
                comment.span,
                TT_COMMENT,
                0,
                &mut raw,
            );
        }
        if tok.kind == TokenKind::Eof {
            continue;
        }
        if tok.kind == TokenKind::LBracket {
            bracket_depth += 1;
            continue;
        }
        if tok.kind == TokenKind::RBracket {
            bracket_depth = bracket_depth.saturating_sub(1);
            continue;
        }
        let prev = idx.checked_sub(1).and_then(|i| lexed.tokens.get(i));
        let next = lexed.tokens.get(idx + 1);
        if let Some((tt, mods)) = classify_token(
            tok,
            prev,
            next,
            bracket_depth > 0,
            current_ns.as_deref(),
            ctx,
        ) {
            push_multiline_span(&doc.text, &doc.source_map, tok.span, tt, mods, &mut raw);
        }
    }

    raw.sort();
    let mut out = Vec::with_capacity(raw.len() * 5);
    let mut prev_line = 0u32;
    let mut prev_start = 0u32;
    let mut last_end: Option<(u32, u32)> = None;

    for item in raw {
        if item.len == 0 {
            continue;
        }
        if let Some((le_line, le_col)) = last_end
            && (item.line < le_line || (item.line == le_line && item.start < le_col))
        {
            continue;
        }
        let d_line = item.line.saturating_sub(prev_line);
        let d_start = if d_line == 0 {
            item.start.saturating_sub(prev_start)
        } else {
            item.start
        };
        out.push(d_line);
        out.push(d_start);
        out.push(item.len);
        out.push(item.token_type);
        out.push(item.modifiers);
        prev_line = item.line;
        prev_start = item.start;
        last_end = Some((item.line, item.start.saturating_add(item.len)));
    }
    out
}

fn classify_token(
    tok: &Token,
    prev: Option<&Token>,
    next: Option<&Token>,
    in_brackets: bool,
    current_ns: Option<&str>,
    ctx: Option<(&Catalog, &CheckReport)>,
) -> Option<(u32, u32)> {
    match tok.kind {
        TokenKind::DocComment => Some((TT_COMMENT, MOD_DEFAULT_LIB)),
        TokenKind::KwPub | TokenKind::KwInternal => Some((TT_MODIFIER, 0)),
        TokenKind::KwVoid => Some((TT_TYPE, MOD_DEFAULT_LIB)),
        k if k.is_keyword() => Some((TT_KEYWORD, 0)),
        TokenKind::StrLit => Some((TT_STRING, 0)),
        TokenKind::IntLit | TokenKind::DecLit => Some((TT_NUMBER, 0)),
        TokenKind::TagLit => Some((TT_ENUM_MEMBER, 0)),
        TokenKind::AtIdent => {
            let is_macro = next.is_some_and(|n| {
                matches!(
                    n.kind,
                    TokenKind::Ident | TokenKind::LParen | TokenKind::ColonColon
                )
            });
            if is_macro {
                Some((TT_MACRO, 0))
            } else {
                Some((TT_DECORATOR, 0))
            }
        }
        TokenKind::Arrow
        | TokenKind::FatArrow
        | TokenKind::EqEq
        | TokenKind::BangEq
        | TokenKind::LtEq
        | TokenKind::GtEq
        | TokenKind::AmpAmp
        | TokenKind::PipePipe
        | TokenKind::PlusEq
        | TokenKind::MinusEq
        | TokenKind::DotDot
        | TokenKind::Ellipsis
        | TokenKind::Bang
        | TokenKind::Question
        | TokenKind::Plus
        | TokenKind::Minus
        | TokenKind::Star
        | TokenKind::Eq
        | TokenKind::Lt
        | TokenKind::Gt
        | TokenKind::Pipe => Some((TT_OPERATOR, 0)),
        TokenKind::Ident => classify_ident(tok, prev, next, in_brackets, current_ns, ctx),
        _ => None,
    }
}

fn classify_ident(
    tok: &Token,
    prev: Option<&Token>,
    next: Option<&Token>,
    in_brackets: bool,
    current_ns: Option<&str>,
    ctx: Option<(&Catalog, &CheckReport)>,
) -> Option<(u32, u32)> {
    let text = tok.text.as_str();
    if in_brackets
        && prev.is_some_and(|p| matches!(p.kind, TokenKind::LBracket | TokenKind::Comma))
        && next.is_some_and(|n| {
            matches!(
                n.kind,
                TokenKind::Colon | TokenKind::Comma | TokenKind::RBracket
            )
        })
    {
        return Some((TT_PROPERTY, 0));
    }
    if BUILTIN_TYPES.contains(&text) {
        return Some((TT_TYPE, MOD_DEFAULT_LIB));
    }
    if let Some(p) = prev {
        match p.kind {
            TokenKind::KwNamespace | TokenKind::KwImport | TokenKind::KwUse => {
                return Some((TT_NAMESPACE, 0));
            }
            TokenKind::KwSchema | TokenKind::KwStruct => return Some((TT_STRUCT, MOD_DECLARATION)),
            TokenKind::KwType => return Some((TT_TYPE, MOD_DECLARATION)),
            TokenKind::KwComponent => return Some((TT_INTERFACE, MOD_DECLARATION)),
            TokenKind::KwMachine => return Some((TT_ENUM, MOD_DECLARATION)),
            TokenKind::KwPort | TokenKind::KwFlow => return Some((TT_METHOD, MOD_DECLARATION)),
            TokenKind::KwDatastore
            | TokenKind::KwLock
            | TokenKind::KwObligation
            | TokenKind::KwSource
            | TokenKind::KwInvariant => {
                return Some((TT_VARIABLE, MOD_DECLARATION | MOD_READONLY));
            }
            TokenKind::Dot => {
                return if next.is_some_and(|n| n.kind == TokenKind::LParen) {
                    Some((TT_METHOD, 0))
                } else {
                    Some((TT_PROPERTY, 0))
                };
            }
            _ => {}
        }
    }
    if CONTEXTUAL_KEYWORDS.contains(&text) && !next.is_some_and(|n| n.kind == TokenKind::ColonColon)
    {
        return Some((TT_KEYWORD, 0));
    }
    if let (Some(ns), Some((_, check))) = (current_ns, ctx) {
        if check
            .resolved
            .ns_aliases
            .get(ns)
            .is_some_and(|m| m.contains_key(text))
        {
            return Some((TT_NAMESPACE, 0));
        }
        if let Some(sym) = check.resolved.symbols.get(ns).and_then(|t| t.get(text)) {
            return Some(symbol_kind_to_token(sym.kind));
        }
        if check
            .resolved
            .machines
            .get(ns)
            .is_some_and(|m| m.contains_key(text))
        {
            return Some((TT_ENUM, 0));
        }
    }
    if next.is_some_and(|n| n.kind == TokenKind::ColonColon) {
        return Some((TT_NAMESPACE, 0));
    }
    None
}

const fn symbol_kind_to_token(kind: SymbolKind) -> (u32, u32) {
    match kind {
        SymbolKind::NamespaceAlias => (TT_NAMESPACE, 0),
        SymbolKind::Datastore | SymbolKind::Struct => (TT_STRUCT, 0),
        SymbolKind::Type => (TT_TYPE, 0),
        SymbolKind::Component => (TT_INTERFACE, 0),
        SymbolKind::Machine => (TT_ENUM, 0),
        SymbolKind::Flow | SymbolKind::ExternFn => (TT_METHOD, 0),
        SymbolKind::Relaxation
        | SymbolKind::Lock
        | SymbolKind::Obligation
        | SymbolKind::Source
        | SymbolKind::Invariant => (TT_VARIABLE, MOD_READONLY),
    }
}

/// Splits a byte span across newline boundaries so zero multiline semantic tokens are emitted.
fn push_multiline_span(
    source: &str,
    source_map: &SourceMap,
    span: Span,
    token_type: u32,
    modifiers: u32,
    out: &mut Vec<RawToken>,
) {
    let start = span.start.min(source.len());
    let end = span.end.max(start).min(source.len());
    if start == end || !source.is_char_boundary(start) || !source.is_char_boundary(end) {
        return;
    }
    let mut seg_start = start;
    for (rel, b) in source[start..end].bytes().enumerate() {
        if b == b'\n' {
            push_single_line_segment(
                source,
                source_map,
                seg_start,
                start + rel,
                token_type,
                modifiers,
                out,
            );
            seg_start = start + rel + 1;
        }
    }
    push_single_line_segment(
        source, source_map, seg_start, end, token_type, modifiers, out,
    );
}

fn push_single_line_segment(
    source: &str,
    source_map: &SourceMap,
    start: usize,
    mut end: usize,
    token_type: u32,
    modifiers: u32,
    out: &mut Vec<RawToken>,
) {
    if end > start && source.as_bytes()[end - 1] == b'\r' {
        end -= 1;
    }
    if end <= start {
        return;
    }
    let pos = source_map.byte_to_utf16(source, start);
    let end_pos = source_map.byte_to_utf16(source, end);
    let len = end_pos.character.saturating_sub(pos.character);
    if len > 0 {
        out.push(RawToken {
            line: pos.line,
            start: pos.character,
            len,
            token_type,
            modifiers,
        });
    }
}
