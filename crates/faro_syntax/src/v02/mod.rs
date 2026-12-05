//! `.faro` v0.2 syntax layer: lexer, AST, LL(2) + Pratt parser, MCP op-lines, and canonical
//! lossless formatter (`docs/lang/03-faro-v0.2-syntax-spec.md`).

pub mod ast;
pub mod ast_flow;
mod expr;
pub mod fmt;
pub mod lexer;
pub mod opline;
pub mod parser;
pub mod token;

use crate::diag::Diagnostic;
use crate::v02::ast::File;
use crate::v02::opline::OpLine;

/// Supported `.faro` v0.2 specification language version.
pub const LANGUAGE_VERSION: &str = "0.2";

/// Result of parsing a `.faro` v0.2 file or MCP op-line, preserving partial AST + diagnostics.
#[derive(Debug, Clone)]
pub struct ParseResult<T> {
    pub value: Option<T>,
    pub diagnostics: Vec<Diagnostic>,
}

impl<T> ParseResult<T> {
    /// Returns `true` when parsing produced zero diagnostics and a parsed AST value.
    #[must_use]
    pub const fn is_ok(&self) -> bool {
        self.diagnostics.is_empty() && self.value.is_some()
    }
}

/// Parses a complete `.faro` v0.2 source file into an AST and diagnostics.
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

/// Parses and formats a `.faro` v0.2 source string into its canonical lossless representation.
///
/// # Errors
///
/// Returns the lexical and parse diagnostics if `source` contains syntax errors.
pub fn format_source(source: &str) -> Result<String, Vec<Diagnostic>> {
    let parsed = parse_file(source);
    if !parsed.diagnostics.is_empty() {
        return Err(parsed.diagnostics);
    }
    parsed
        .value
        .map_or_else(|| Err(Vec::new()), |file| Ok(fmt::format_file(&file)))
}
