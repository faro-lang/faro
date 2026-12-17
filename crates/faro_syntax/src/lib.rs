//! Pure, synchronous, deterministic lexer, parser, AST, diagnostic spans, and lossless canonical
//! formatter for the `.faro` v0.2 architecture, schema, contract, and flow specification language.

pub mod diag;
pub mod fmt;
pub mod syntax;

use crate::diag::Diagnostic;
use crate::syntax::ParseResult;
use crate::syntax::ast::File;
use crate::syntax::opline::OpLine;

/// Supported `.faro` specification language version.
pub const LANGUAGE_VERSION: &str = "0.2";

/// Returns a formatted version banner for the `.faro` toolchain.
#[must_use]
pub fn version_banner() -> String {
    format!(
        "faro {} (faro language {LANGUAGE_VERSION})",
        env!("CARGO_PKG_VERSION")
    )
}

/// Parses a complete `.faro` source string into an AST and diagnostics.
#[must_use]
pub fn parse_file(source: &str) -> ParseResult<File> {
    syntax::parse_file(source)
}

/// Parses a single MCP `faro_what_if` op-line into an [`OpLine`] and diagnostics.
#[must_use]
pub fn parse_opline(line: &str) -> ParseResult<OpLine> {
    syntax::parse_opline(line)
}

/// Parses and formats a `.faro` source string into its canonical lossless representation.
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

/// Language selector reserved for explicit M9 tests. Ordinary parsers stay on v0.2.
#[cfg(feature = "m9-stage")]
pub const M9_LANGUAGE_VERSION: &str = "0.3";
