//! Lexical tokens and the 41 reserved keywords for `.faro` v0.2
//! (`docs/lang/03-faro-v0.2-syntax-spec.md` §3.1).

use crate::diag::Span;

/// Non-semantic comment trivia (`//`, `////+`, or `/* ... */`) preserved for lossless formatting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub span: Span,
    pub text: String,
    pub is_block: bool,
}

/// Every lexical token kind in `.faro` v0.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    // 41 Reserved Keywords (§3.1)
    KwNamespace,
    KwImport,
    KwUse,
    KwPub,
    KwInternal,
    KwRelaxations,
    KwDatastore,
    KwSchema,
    KwStruct,
    KwType,
    KwExtern,
    KwLock,
    KwObligation,
    KwInvariant,
    KwComponent,
    KwMachine,
    KwPort,
    KwReturns,
    KwFlow,
    KwSource,
    KwSteps,
    KwCompensate,
    KwConcurrency,
    KwTransaction,
    KwLet,
    KwCatch,
    KwRethrow,
    KwReturn,
    KwGoto,
    KwIf,
    KwElse,
    KwWhen,
    KwOn,
    KwFor,
    KwTrue,
    KwFalse,
    KwImplies,
    KwSome,
    KwNone,
    KwVoid,
    KwMacro,

    // First-class Documentation Comment (`///` exact 3 slashes)
    DocComment,

    // Identifiers & Literals
    Ident,
    IntLit,
    DecLit,
    StrLit,
    TagLit,
    AtIdent,

    // Multi-character Punctuation & Operators
    Ellipsis,   // ...
    DotDot,     // ..
    ColonColon, // ::
    Arrow,      // ->
    FatArrow,   // =>
    EqEq,       // ==
    BangEq,     // !=
    LtEq,       // <=
    GtEq,       // >=
    AmpAmp,     // &&
    PipePipe,   // ||
    PlusEq,     // +=
    MinusEq,    // -=

    // Single-character Punctuation & Operators
    Dot,      // .
    At,       // @
    Bang,     // !
    Question, // ?
    Colon,    // :
    Comma,    // ,
    Semi,     // ;
    LParen,   // (
    RParen,   // )
    LBracket, // [
    RBracket, // ]
    LBrace,   // {
    RBrace,   // }
    Lt,       // <
    Gt,       // >
    Plus,     // +
    Minus,    // -
    Star,     // *
    Eq,       // =
    Pipe,     // |

    Eof,
}

impl TokenKind {
    /// All 41 reserved keywords of `.faro` v0.2 in specification order (`03` §3.1).
    pub const RESERVED_KEYWORDS: [&'static str; 41] = [
        "namespace",
        "import",
        "use",
        "pub",
        "internal",
        "relaxations",
        "datastore",
        "schema",
        "struct",
        "type",
        "extern",
        "lock",
        "obligation",
        "invariant",
        "component",
        "machine",
        "port",
        "returns",
        "flow",
        "source",
        "steps",
        "compensate",
        "concurrency",
        "transaction",
        "let",
        "catch",
        "rethrow",
        "return",
        "goto",
        "if",
        "else",
        "when",
        "on",
        "for",
        "true",
        "false",
        "implies",
        "Some",
        "None",
        "void",
        "macro",
    ];

    /// Maps an identifier slice to one of the 41 reserved keywords, if matched.
    #[must_use]
    pub fn from_keyword(word: &str) -> Option<Self> {
        match word {
            "namespace" => Some(Self::KwNamespace),
            "import" => Some(Self::KwImport),
            "use" => Some(Self::KwUse),
            "pub" => Some(Self::KwPub),
            "internal" => Some(Self::KwInternal),
            "relaxations" => Some(Self::KwRelaxations),
            "datastore" => Some(Self::KwDatastore),
            "schema" => Some(Self::KwSchema),
            "struct" => Some(Self::KwStruct),
            "type" => Some(Self::KwType),
            "extern" => Some(Self::KwExtern),
            "lock" => Some(Self::KwLock),
            "obligation" => Some(Self::KwObligation),
            "invariant" => Some(Self::KwInvariant),
            "component" => Some(Self::KwComponent),
            "machine" => Some(Self::KwMachine),
            "port" => Some(Self::KwPort),
            "returns" => Some(Self::KwReturns),
            "flow" => Some(Self::KwFlow),
            "source" => Some(Self::KwSource),
            "steps" => Some(Self::KwSteps),
            "compensate" => Some(Self::KwCompensate),
            "concurrency" => Some(Self::KwConcurrency),
            "transaction" => Some(Self::KwTransaction),
            "let" => Some(Self::KwLet),
            "catch" => Some(Self::KwCatch),
            "rethrow" => Some(Self::KwRethrow),
            "return" => Some(Self::KwReturn),
            "goto" => Some(Self::KwGoto),
            "if" => Some(Self::KwIf),
            "else" => Some(Self::KwElse),
            "when" => Some(Self::KwWhen),
            "on" => Some(Self::KwOn),
            "for" => Some(Self::KwFor),
            "true" => Some(Self::KwTrue),
            "false" => Some(Self::KwFalse),
            "implies" => Some(Self::KwImplies),
            "Some" => Some(Self::KwSome),
            "None" => Some(Self::KwNone),
            "void" => Some(Self::KwVoid),
            "macro" => Some(Self::KwMacro),
            _ => None,
        }
    }

    /// Returns `true` if this token is one of the 41 reserved keywords.
    #[must_use]
    pub const fn is_keyword(self) -> bool {
        matches!(
            self,
            Self::KwNamespace
                | Self::KwImport
                | Self::KwUse
                | Self::KwPub
                | Self::KwInternal
                | Self::KwRelaxations
                | Self::KwDatastore
                | Self::KwSchema
                | Self::KwStruct
                | Self::KwType
                | Self::KwExtern
                | Self::KwLock
                | Self::KwObligation
                | Self::KwInvariant
                | Self::KwComponent
                | Self::KwMachine
                | Self::KwPort
                | Self::KwReturns
                | Self::KwFlow
                | Self::KwSource
                | Self::KwSteps
                | Self::KwCompensate
                | Self::KwConcurrency
                | Self::KwTransaction
                | Self::KwLet
                | Self::KwCatch
                | Self::KwRethrow
                | Self::KwReturn
                | Self::KwGoto
                | Self::KwIf
                | Self::KwElse
                | Self::KwWhen
                | Self::KwOn
                | Self::KwFor
                | Self::KwTrue
                | Self::KwFalse
                | Self::KwImplies
                | Self::KwSome
                | Self::KwNone
                | Self::KwVoid
                | Self::KwMacro
        )
    }

    /// Returns `true` if this token is valid in a keyword-free `Word` position
    /// (immediately after `.` or before `:`).
    #[must_use]
    pub const fn is_word(self) -> bool {
        matches!(self, Self::Ident) || self.is_keyword()
    }
}

/// A single lexed token with byte span, line-start flag, and leading non-semantic comments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
    pub text: String,
    pub at_bol: bool,
    pub leading_comments: Vec<Comment>,
}
