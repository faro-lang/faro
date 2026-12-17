//! Candidate source syntax. Handles are local to one parse, never resolved identities.
//! All spans address the original UTF-8 bytes. Token ranges are half-open too.

use super::ast::{AttrVal, Path, TopEntry, Visibility};
pub use super::policy_op::{
    Operation, OperationKind, Selector, parse_operation, parse_operation_at,
};
use super::{
    ParseResult, lexer,
    parser::Parser,
    token::{Token, TokenKind},
};
use crate::diag::{Diagnostic, Span};
use std::ops::Range;

/// Parser handle, indexing `Source::nodes` in preorder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct NodeId(pub usize);

/// Production owning a token range. Children of each parent are in source order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Document,
    Entry,
    Visibility,
    ImportItem,
    Relaxation,
    OptionalSeparator,
    Schema,
    SchemaMember,
    Field,
    Parameter,
    Member,
    MachineMember,
    PortBody,
    Returns,
    Channel,
    Outcome,
    StateSet,
    Section,
    Flow,
    FlowItem,
    StepArgument,
    Generator,
    Arguments,
    MacroBodyItem,
    Decorator,
    Hook,
    Argument,
    Path,
    FieldPath,
    AtPath,
    Type,
    Value,
    Expression,
    Unary,
    Formal,
    Default,
    Settings,
    Setting,
    Actuals,
    Actual,
    Operand,
    Operation,
}

/// One production with its original token extent, including delimiters.
#[derive(Debug, Clone)]
pub struct Node {
    pub parent: Option<NodeId>,
    pub role: Role,
    pub tokens: Range<usize>,
    pub span: Span,
}

/// What the enclosing production was reading, including ill-formed operands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyRole {
    Declaration,
    Spread,
    Formal,
    Default,
    Actual,
    Call,
    Label,
    Group,
}

/// Diagnostic-only evidence. `parent` indexes the recovery list, never the AST.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoverySite {
    pub parent: Option<usize>,
    pub role: PolicyRole,
    pub span: Span,
    pub tokens: Range<usize>,
}

impl RecoverySite {
    /// Scope the ordinary type production to this formal alone, including
    /// when a preceding syntax error prevented the parser from reaching it.
    #[must_use]
    pub fn malformed_type(&self, tokens: &[Token]) -> Option<Span> {
        if self.role != PolicyRole::Formal {
            return None;
        }
        let [_, colon, rest @ ..] = tokens.get(self.tokens.clone())? else {
            return None;
        };
        if colon.kind != TokenKind::Colon {
            return None;
        }
        let ty = rest.split(|t| t.kind == TokenKind::Eq).next()?;
        let mut probe = Parser::new(ty.to_vec(), Vec::new());
        if probe.formal_type().is_ok() && probe.expect_eof().is_ok() {
            return None;
        }
        Some(match (ty.first(), ty.last()) {
            (Some(first), Some(last)) => first.span.merge(last.span),
            _ => Span::new(colon.span.end, colon.span.end),
        })
    }
}

/// Repair evidence indexed by the unchanged parser diagnostic ordinal.
#[derive(Debug, Clone)]
pub struct SyntaxRepair {
    /// Index in the original diagnostic list.
    pub diagnostic: usize,
    /// Missing token insertion or offending token.
    pub primary: Span,
    /// Enclosing declaration or clause, including a failed production.
    pub enclosing: Span,
    /// Start of a steps section which lost this item during recovery.
    pub steps: Option<usize>,
}

/// Unmodified source and token tape. Gap i precedes token i, including EOF.
/// Every token retains exact leading comments, even on speculative reads.
#[derive(Debug, Clone)]
pub struct Source {
    pub text: String,
    pub tokens: Vec<Token>,
    pub gaps: Vec<Span>,
    pub nodes: Vec<Node>,
    pub sites: Vec<SettingsSite>,
}

/// Related syntax locations, keyed by diagnostic code and original primary
/// token. Kept independently when a failed production is rolled back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticSites {
    pub code: &'static str,
    pub primary: Span,
    pub related: Vec<Span>,
}

/// Candidate parse and diagnostic evidence independent of tree construction.
#[derive(Debug, Clone)]
pub struct AuthoredParse {
    pub result: ParseResult<Document>,
    pub locations: Vec<DiagnosticSites>,
    pub repairs: Vec<SyntaxRepair>,
    pub recovery: Vec<RecoverySite>,
}

/// Candidate file with its own entries and source table. A partial tree retains
/// the original errors even if a caller consumes the outer diagnostics.
#[derive(Debug, Clone)]
pub struct Document {
    pub version: Option<String>,
    pub description: Option<String>,
    pub namespace: Path,
    pub entries: Vec<Entry>,
    pub source: Source,
    pub(crate) errors: Vec<Diagnostic>,
}

/// The ordinary tree keeps the inherited bodies. Its settings live exclusively
/// in `Source::sites`, referenced by this range and each site's owner handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Ordinary {
        node: NodeId,
        declaration: Box<TopEntry>,
        sites: Range<usize>,
    },
    Attrs(AttrsDecl),
}

/// An unexpanded, named set. `site` indexes the definition in `Source::sites`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttrsDecl {
    pub node: NodeId,
    pub description: Option<String>,
    pub vis: Option<Visibility>,
    pub name: String,
    pub formals: Vec<Formal>,
    pub site: usize,
}

/// A named scalar input. Integer bounds are kept as signed source digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyType {
    Bool,
    Int(Option<(String, String)>),
}

/// No integer conversion or range validation happens during parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyLiteral {
    Bool(bool),
    Int(String),
}

/// Ordered formal and its explicit default, if present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formal {
    pub node: NodeId,
    pub name: String,
    pub ty: PolicyType,
    pub default: Option<PolicyLiteral>,
}

/// Syntactic use of a settings list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SiteRole {
    Definition,
    Bracket,
    Concurrency,
    Retry,
}

/// A single list including its delimiters. Only concurrency can be empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsSite {
    pub owner: NodeId,
    pub role: SiteRole,
    pub node: NodeId,
    pub items: Vec<Setting>,
}

/// Settings and invocation arguments are separate grammar categories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Setting {
    Flag {
        node: NodeId,
        name: String,
    },
    Named {
        node: NodeId,
        key: String,
        value: AttrVal,
    },
    Spread {
        node: NodeId,
        path: Path,
        actuals: Option<ActualList>,
    },
}

/// A present pair of parentheses, possibly empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActualList {
    pub node: NodeId,
    pub args: Vec<Actual>,
}

/// Written label and operand. The first token of `node` is the label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actual {
    pub node: NodeId,
    pub label: String,
    pub value: Operand,
}

/// A raw scalar or syntactic forwarding reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operand {
    Literal(PolicyLiteral),
    Forward(String),
}

/// Parse candidate syntax without consulting a manifest or resolving names.
#[must_use]
pub fn parse_document(text: &str) -> AuthoredParse {
    let lexed = lexer::lex_authored(text);
    let mut parser = Parser::new(lexed.tokens, lexed.diagnostics);
    parser.recorder = Some(Recorder::default());
    let parsed = parser.read_document();
    let locations = parser
        .recorder
        .as_mut()
        .map_or_else(Vec::new, |r| std::mem::take(&mut r.locations));
    let repairs = parser
        .recorder
        .as_mut()
        .map_or_else(Vec::new, |r| std::mem::take(&mut r.repairs));
    let (source, recovery, diagnostics) = parser.finish_recording(text);
    let value = parsed.map(|(header, entries)| Document {
        version: header.version,
        namespace: header.namespace,
        description: header.description,
        entries,
        source,
        errors: diagnostics.clone(),
    });
    AuthoredParse {
        result: ParseResult { value, diagnostics },
        locations,
        repairs,
        recovery,
    }
}

/// Lazily initialized, immutable matching positions for recovery lookahead.
#[derive(Default)]
pub(super) struct Brackets {
    /// Index after the matching close, or zero for an unmatched opener.
    pub ends: Vec<usize>,
    /// Token visits during construction and lookup, checked by unit tests.
    #[cfg(test)]
    pub work: std::cell::Cell<usize>,
}

/// Append-only during a production. Checkpoints truncate failed probes.
#[derive(Default)]
pub(super) struct Recorder {
    pub nodes: Vec<Node>,
    pub sites: Vec<SettingsSite>,
    pub recovery: Vec<RecoverySite>,
    pub parent: Option<NodeId>,
    pub depth: usize,
    /// Last tape index whose leading trivia has already been attached.
    pub taken: Option<usize>,
    /// Independent locations for structured diagnostics.
    pub locations: Vec<DiagnosticSites>,
    /// Original parser token and insertion point of the last failed expectation.
    pub missing: Option<(Span, Span)>,
    /// Failed production locations in diagnostic order.
    pub repairs: Vec<SyntaxRepair>,
    /// Maximum folded operator depth contributed by any child of this production.
    pub binary_height: usize,
    /// Failed prefix opener, distinct from a definition's right-hand side.
    pub failed_prefix: Option<usize>,
    /// Shared by evidence scanning and resynchronization.
    pub brackets: Brackets,
}
