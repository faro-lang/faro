//! `.faro` v0.2 syntax layer: lexer, AST, LL(2) + Pratt parser, and MCP op-lines
//! (`docs/lang/03-faro-v0.2-syntax-spec.md`).

// Shipping builds call the production directly, without allocating source metadata.
macro_rules! record {
    ($parser:expr, $role:ident, $read:expr) => {{
        #[cfg(feature = "m9-stage")]
        {
            $parser.tracked($crate::syntax::authored::Role::$role, $read)
        }
        #[cfg(not(feature = "m9-stage"))]
        {
            ($read)($parser)
        }
    }};
}

pub mod ast;
pub mod ast_flow;
#[cfg(feature = "m9-stage")]
pub mod authored;
mod expr;
pub mod lexer;
pub mod opline;
pub mod parser;
#[cfg(feature = "m9-stage")]
mod policy_op;
pub mod token;

use crate::diag::Diagnostic;
use crate::syntax::ast::File;
use crate::syntax::opline::OpLine;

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
