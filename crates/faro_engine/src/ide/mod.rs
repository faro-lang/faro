//! Pure, deterministic IDE intelligence over [`crate::catalog::Catalog`] and `E0`–`E2a`.
//!
//! Provides diagnostics, completion, semantic tokens, hover, definition, symbols, and formatting.

mod completion;
mod navigation;
mod semantic_tokens;
mod workspace;

use std::path::PathBuf;

use crate::diag::Utf16Range;

pub use workspace::IdeWorkspace;

/// Ordered LSP 3.17 semantic token type legend (`0..=17`).
pub const SEMANTIC_TOKEN_TYPES: &[&str] = &[
    "namespace",  // 0
    "type",       // 1
    "struct",     // 2
    "enum",       // 3
    "interface",  // 4
    "method",     // 5
    "property",   // 6
    "variable",   // 7
    "parameter",  // 8
    "keyword",    // 9
    "modifier",   // 10
    "comment",    // 11
    "string",     // 12
    "number",     // 13
    "operator",   // 14
    "decorator",  // 15
    "macro",      // 16
    "enumMember", // 17
];

/// Ordered LSP 3.17 semantic token modifier bit legend (`1 << 0..=2`).
pub const SEMANTIC_TOKEN_MODIFIERS: &[&str] = &[
    "declaration",    // bit 0
    "readonly",       // bit 1
    "defaultLibrary", // bit 2
];

/// Diagnostic source label emitted on LSP diagnostics (honestly scoping live checks to `E0`–`E2a`).
pub const DIAGNOSTIC_SOURCE: &str = "faro (E0-E2a)";

/// Maximum completion items returned for a single request.
pub const MAX_COMPLETIONS: usize = 200;

/// Diagnostic severity level for IDE publication.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdeSeverity {
    /// Static verification or parse error (LSP severity `1`).
    Error,
    /// Static verification warning (LSP severity `2`).
    Warning,
}

impl IdeSeverity {
    /// Returns the LSP 3.17 numeric diagnostic severity (`1` = Error, `2` = Warning).
    #[must_use]
    pub const fn lsp_code(self) -> u32 {
        match self {
            Self::Error => 1,
            Self::Warning => 2,
        }
    }
}

/// A single IDE diagnostic anchored to a 0-based UTF-16 range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdeDiagnostic {
    /// Stable Faro diagnostic code (e.g. `"E_PARSE"`, `"E_UNKNOWN_TYPE"`).
    pub code: &'static str,
    /// Severity level.
    pub severity: IdeSeverity,
    /// 0-based UTF-16 range within the document.
    pub range: Utf16Range,
    /// Human-readable message.
    pub message: String,
}

/// Completion item classification mapped to LSP 3.17 `CompletionItemKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CompletionKind {
    /// Language keyword (`14`).
    Keyword,
    /// Namespace or module (`9`).
    Module,
    /// Schema or datastore (`22`).
    Struct,
    /// Component (`8`).
    Interface,
    /// Port, flow, or `spec fn` (`2`).
    Method,
    /// Schema column or record field (`5`).
    Field,
    /// State machine (`13`).
    Enum,
    /// Tag literal (`'Tag'`) or state (`20`).
    EnumMember,
    /// Type alias, distinct/opaque type, or built-in type (`25`).
    TypeParameter,
    /// Lock, obligation, source, assumption, invariant, or ghost counter (`6`).
    Variable,
    /// Attribute or macro parameter (`10`).
    Property,
    /// Snippet template (`15`).
    Snippet,
}

impl CompletionKind {
    /// Returns the LSP 3.17 `CompletionItemKind` numeric value.
    #[must_use]
    pub const fn lsp_code(self) -> u32 {
        match self {
            Self::Method => 2,
            Self::Field => 5,
            Self::Variable => 6,
            Self::Interface => 8,
            Self::Module => 9,
            Self::Property => 10,
            Self::Enum => 13,
            Self::Keyword => 14,
            Self::Snippet => 15,
            Self::EnumMember => 20,
            Self::Struct => 22,
            Self::TypeParameter => 25,
        }
    }
}

/// A single text replacement edit in 0-based UTF-16 coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    /// Half-open UTF-16 range to replace.
    pub range: Utf16Range,
    /// Replacement text.
    pub new_text: String,
}

/// A deterministic completion suggestion returned by [`IdeWorkspace::completions`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    /// Visible label displayed in the IDE completion list.
    pub label: String,
    /// Item classification for IDE icons.
    pub kind: CompletionKind,
    /// Optional concise type or signature detail.
    pub detail: Option<String>,
    /// Optional Markdown documentation string.
    pub documentation: Option<String>,
    /// Optional explicit text to insert when `text_edit` is `None`.
    pub insert_text: Option<String>,
    /// Optional explicit replacement edit preventing trigger prefix duplication (`@@`, `''`).
    pub text_edit: Option<TextEdit>,
    /// Deterministic ranking tier (`0` = highest priority, `6` = lowest).
    pub sort_priority: u8,
}

/// Markdown hover tooltip with optional highlighted source range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoverInfo {
    /// Markdown content rendered by the IDE.
    pub markdown: String,
    /// Optional 0-based UTF-16 range of the hovered token/path.
    pub range: Option<Utf16Range>,
}

/// Target file and 0-based UTF-16 range for Go-to-Definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdeLocation {
    /// Target document path.
    pub path: PathBuf,
    /// Target identifier or declaration range.
    pub range: Utf16Range,
}

/// Hierarchical outline symbol classification mapped to LSP 3.17 `SymbolKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolTagKind {
    /// File namespace (`3`).
    Namespace,
    /// Datastore declaration (`2`).
    Datastore,
    /// `assumptions { ... }` block (`2`).
    Assumptions,
    /// Individual assumption (`14`).
    Assumption,
    /// Schema declaration (`23`).
    Schema,
    /// Schema column (`8`).
    Column,
    /// Type declaration (`26`).
    Type,
    /// `spec fn` declaration (`12`).
    SpecFn,
    /// Lock declaration (`14`).
    Lock,
    /// Obligation declaration (`14`).
    Obligation,
    /// Source declaration (`24`).
    Source,
    /// Invariant declaration (`13`).
    Invariant,
    /// Component declaration (`11`).
    Component,
    /// State machine declaration (`10`).
    Machine,
    /// Component port declaration (`6`).
    Port,
    /// Flow declaration (`12`).
    Flow,
    /// Top-level or member library macro call (`12`).
    Macro,
}

impl SymbolTagKind {
    /// Returns the LSP 3.17 `SymbolKind` numeric value.
    #[must_use]
    pub const fn lsp_code(self) -> u32 {
        match self {
            Self::Datastore | Self::Assumptions => 2,
            Self::Namespace => 3,
            Self::Port => 6,
            Self::Column => 8,
            Self::Machine => 10,
            Self::Component => 11,
            Self::SpecFn | Self::Flow | Self::Macro => 12,
            Self::Invariant => 13,
            Self::Assumption | Self::Lock | Self::Obligation => 14,
            Self::Schema => 23,
            Self::Source => 24,
            Self::Type => 26,
        }
    }
}

/// Hierarchical outline node for `textDocument/documentSymbol`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSymbol {
    /// Symbol name.
    pub name: String,
    /// Optional concise detail string.
    pub detail: Option<String>,
    /// Symbol kind.
    pub kind: SymbolTagKind,
    /// Full enclosing declaration range (always encloses `selection_range`).
    pub range: Utf16Range,
    /// Tight identifier range highlighted on jump.
    pub selection_range: Utf16Range,
    /// Nested child symbols (columns, ports, machines, assumptions).
    pub children: Vec<Self>,
}
