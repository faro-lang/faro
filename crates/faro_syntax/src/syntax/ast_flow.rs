//! Abstract Syntax Tree for `.faro` v0.2 flows, steps, scoped `transaction`/`lock` blocks,
//! `catch` arms, and transfers (`docs/lang/03-faro-v0.2-syntax-spec.md` §3.7, §5).

use crate::diag::Span;
use crate::syntax::ast::{AttrItem, Expr, FieldPath, PatternCall};
use crate::syntax::token::Comment;

/// `flow <name> for <FieldPath> { <FlowItem>* }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowDecl {
    pub name: String,
    pub target: FieldPath,
    pub concurrency: Option<ConcurrencyBlock>,
    pub steps: Option<StepBlock>,
    pub compensate: Option<CompensateSection>,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// `concurrency { <AttrList>? }` inside a `flow`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConcurrencyBlock {
    pub comments: Vec<Comment>,
    pub inner_comments: Vec<Comment>,
    pub attrs: Vec<AttrItem>,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// `steps { <FlowStepItem>* }` or `compensate { <FlowStepItem>* }` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepBlock {
    pub comments: Vec<Comment>,
    pub items: Vec<FlowStepItem>,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// `compensate = <PatternCall>` or `compensate { <FlowStepItem>* }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompensateSection {
    Pattern {
        comments: Vec<Comment>,
        call: PatternCall,
        span: Span,
    },
    Steps(StepBlock),
}

/// An executable item inside `steps { ... }`, `compensate { ... }`, or a nested scoped block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowStepItem {
    Step(StepDecl),
    Transaction(ScopedBlock),
    Lock(ScopedBlock),
}

impl FlowStepItem {
    /// Returns the exact start-to-end byte [`Span`] of this step or scoped block.
    #[must_use]
    pub const fn span(&self) -> Span {
        match self {
            Self::Step(step) => step.span,
            Self::Transaction(block) | Self::Lock(block) => block.span,
        }
    }
}

/// Scoped `transaction(<db>) { ... }` or `lock(<lock>) { ... }` block inside a flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopedBlock {
    pub comments: Vec<Comment>,
    pub description: Option<String>,
    pub label: Option<String>,
    pub target: FieldPath,
    pub items: Vec<FlowStepItem>,
    pub trailing_comments: Vec<Comment>,
    pub retry: Option<Vec<AttrItem>>,
    pub catch: Option<CatchBlock>,
    pub transfer: Option<StepTransfer>,
    pub span: Span,
}

/// Atomic flow step: `<name>: (let <bind> =)? <callee>(<args>?) retry? catch? transfer?`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepDecl {
    pub comments: Vec<Comment>,
    pub description: Option<String>,
    pub name: String,
    pub bind: Option<String>,
    pub callee: FieldPath,
    pub args: Vec<CallArg>,
    pub retry: Option<Vec<AttrItem>>,
    pub catch: Option<CatchBlock>,
    pub transfer: Option<StepTransfer>,
    pub span: Span,
}

/// `catch { <CatchArm>* }` block with lossless trailing comments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatchBlock {
    pub arms: Vec<CatchArm>,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// Single argument in a flow step port call (`name: expr` or positional `expr`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallArg {
    pub name: Option<String>,
    pub value: Expr,
}

/// One arm inside a `catch { 'Tag1' | 'Tag2' => rethrow | goto ... | return ... }` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatchArm {
    pub comments: Vec<Comment>,
    pub tags: Vec<String>,
    pub action: CatchAction,
    pub span: Span,
}

/// Right-hand action of a `catch` arm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatchAction {
    Rethrow,
    Transfer(TerminalTransfer),
}

/// Happy-path control transfer following a step or scoped block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepTransfer {
    Terminal(TerminalTransfer),
    IfElse {
        branches: Vec<(Expr, TerminalTransfer)>,
        else_branch: TerminalTransfer,
    },
}

/// Unconditional control transfer (`goto` or `return`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalTransfer {
    Goto(String),
    ReturnOk(Option<Expr>),
    ReturnLogicErr(String),
    ReturnEnvErr(String),
}
