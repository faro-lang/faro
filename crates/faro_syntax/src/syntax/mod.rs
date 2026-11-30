//! `.faro` v0.1 syntax layer: lexer, AST, recursive-descent + Pratt parser, and MCP op-lines.

pub mod ast;
mod expr;
pub mod lexer;
pub mod opline;
pub mod parser;
pub mod token;

use crate::diag::Diagnostic;
use crate::syntax::ast::{File, OpLine};

/// Result of parsing a `.faro` file or MCP op-line, preserving partial AST + diagnostics.
#[derive(Debug, Clone)]
pub struct ParseResult<T> {
    pub value: Option<T>,
    pub diagnostics: Vec<Diagnostic>,
}

impl<T> ParseResult<T> {
    /// Returns `true` when parsing produced zero diagnostics.
    #[must_use]
    pub const fn is_ok(&self) -> bool {
        self.diagnostics.is_empty() && self.value.is_some()
    }
}

/// Parses a complete `.faro` source file into an AST and diagnostics.
#[must_use]
pub fn parse_file(source: &str) -> ParseResult<File> {
    let lexed = lexer::lex(source);
    parser::parse_tokens(lexed.tokens, lexed.diagnostics)
}

/// Parses a single MCP `faro_what_if` op-line (`add`, `set`, `del`).
#[must_use]
pub fn parse_opline(line: &str) -> ParseResult<OpLine> {
    opline::parse_line(line)
}
