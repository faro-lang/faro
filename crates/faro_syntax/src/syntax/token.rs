//! Lexical tokens and reserved keywords for `.faro` v0.1 (`docs/lang/01-faro-language-spec.md` §2.1).

use crate::diag::Span;

/// Non-semantic trivia attached before a token (comments preserved for formatting).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub span: Span,
    pub text: String,
    pub is_block: bool,
}

/// Every lexical token kind in `.faro` v0.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    // 26 Reserved Keywords
    KwNamespace,
    KwImport,
    KwUse,
    KwPub,
    KwInternal,
    KwDatastore,
    KwAssumptions,
    KwAssumption,
    KwSchema,
    KwType,
    KwSpec,
    KwLock,
    KwObligation,
    KwInvariant,
    KwComponent,
    KwMachine,
    KwPort,
    KwFlow,
    KwSource,
    KwWhen,
    KwElse,
    KwTrue,
    KwFalse,
    KwImplies,
    KwSome,
    KwNone,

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
    TildeArrow, // ~>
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
    Hash,     // #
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
    /// Maps an identifier slice to one of the 26 reserved keywords, if matched.
    #[must_use]
    pub fn from_keyword(word: &str) -> Option<Self> {
        match word {
            "namespace" => Some(Self::KwNamespace),
            "import" => Some(Self::KwImport),
            "use" => Some(Self::KwUse),
            "pub" => Some(Self::KwPub),
            "internal" => Some(Self::KwInternal),
            "datastore" => Some(Self::KwDatastore),
            "assumptions" => Some(Self::KwAssumptions),
            "assumption" => Some(Self::KwAssumption),
            "schema" => Some(Self::KwSchema),
            "type" => Some(Self::KwType),
            "spec" => Some(Self::KwSpec),
            "lock" => Some(Self::KwLock),
            "obligation" => Some(Self::KwObligation),
            "invariant" => Some(Self::KwInvariant),
            "component" => Some(Self::KwComponent),
            "machine" => Some(Self::KwMachine),
            "port" => Some(Self::KwPort),
            "flow" => Some(Self::KwFlow),
            "source" => Some(Self::KwSource),
            "when" => Some(Self::KwWhen),
            "else" => Some(Self::KwElse),
            "true" => Some(Self::KwTrue),
            "false" => Some(Self::KwFalse),
            "implies" => Some(Self::KwImplies),
            "Some" => Some(Self::KwSome),
            "None" => Some(Self::KwNone),
            _ => None,
        }
    }

    /// Returns `true` if this token is one of the 26 reserved keywords.
    #[must_use]
    pub const fn is_keyword(self) -> bool {
        matches!(
            self,
            Self::KwNamespace
                | Self::KwImport
                | Self::KwUse
                | Self::KwPub
                | Self::KwInternal
                | Self::KwDatastore
                | Self::KwAssumptions
                | Self::KwAssumption
                | Self::KwSchema
                | Self::KwType
                | Self::KwSpec
                | Self::KwLock
                | Self::KwObligation
                | Self::KwInvariant
                | Self::KwComponent
                | Self::KwMachine
                | Self::KwPort
                | Self::KwFlow
                | Self::KwSource
                | Self::KwWhen
                | Self::KwElse
                | Self::KwTrue
                | Self::KwFalse
                | Self::KwImplies
                | Self::KwSome
                | Self::KwNone
        )
    }

    /// Returns `true` if this token can appear in a keyword-free `Word` position.
    #[must_use]
    pub const fn is_word(self) -> bool {
        matches!(self, Self::Ident) || self.is_keyword()
    }
}

/// A single lexed token with byte span, line-start flag, and leading comments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
    pub text: String,
    pub at_bol: bool,
    pub leading_comments: Vec<Comment>,
}
