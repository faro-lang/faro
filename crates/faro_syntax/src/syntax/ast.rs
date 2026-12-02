//! Concrete/Abstract Syntax Tree for `.faro` v0.1 files and MCP op-lines.

use crate::diag::Span;
use crate::syntax::token::Comment;

/// A parsed `.faro` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub version: Option<String>,
    pub namespace: Path,
    pub description: Option<String>,
    pub entries: Vec<TopEntry>,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// Top-level declaration inside a `.faro` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopEntry {
    pub comments: Vec<Comment>,
    pub attrs: Vec<Attr>,
    pub vis: Option<Visibility>,
    pub kind: TopEntryKind,
    pub span: Span,
}

/// Concrete top-level entry variants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopEntryKind {
    Use(ImportSpec),
    Import(ImportSpec),
    Assumptions(Vec<AssumptionEntry>),
    Datastore(DatastoreDecl),
    Assumption(AssumptionEntry),
    Schema(SchemaDecl),
    Type(TypeDecl),
    SpecFn(SpecFnDecl),
    Lock(NamedAttrDecl),
    Obligation(NamedAttrDecl),
    Source(NamedAttrDecl),
    Invariant(InvariantDecl),
    Component(ComponentDecl),
    Flow(FlowDecl),
    Macro(MacroCall),
}

/// Visibility modifier (`internal`, `pub`, `pub(parent)`, `pub(in Path)`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Visibility {
    Internal,
    Pub,
    PubParent,
    PubIn(Path),
}

/// `::`-separated namespace or item path (`App::Security::Tokens`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Path {
    pub segments: Vec<String>,
}

/// `Path` followed by `.word` member projections (`orders.status`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldPath {
    pub path: Path,
    pub fields: Vec<String>,
}

/// Unified reference (`FieldPath` with optional `#TAG_LIT`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ref {
    pub field_path: FieldPath,
    pub tag: Option<String>,
}

/// `import` / `use` target specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSpec {
    pub path: Path,
    pub tail: ImportTail,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportTail {
    Plain,
    Alias(String),
    Group(Vec<ImportGroupItem>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportGroupItem {
    pub name: String,
    pub alias: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssumptionEntry {
    pub vis: Option<Visibility>,
    pub name: String,
    pub text: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatastoreDecl {
    pub name: String,
    pub kind: String,
    pub attrs: Vec<AttrItem>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaDecl {
    pub name: String,
    pub datastore: Option<Path>,
    pub attrs: Vec<AttrItem>,
    pub description: Option<String>,
    pub members: Vec<SchemaMember>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaMember {
    TableKey {
        kind: TableKeyKind,
        columns: Vec<String>,
    },
    Column(ColumnDecl),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableKeyKind {
    Pk,
    Uk,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnDecl {
    pub name: String,
    pub ty: TypeExpr,
    pub default: Option<Literal>,
    pub attrs: Vec<ColAttr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColAttr {
    Pk,
    Uk,
    Fk { target: FieldPath, deferrable: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDecl {
    pub name: String,
    pub rhs: TypeRhs,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeRhs {
    Opaque,
    Distinct(TypeExpr),
    Alias(TypeExpr),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeExpr {
    pub base: BaseType,
    pub optional: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaseType {
    Unit,
    Bool,
    Int(Option<RangeSpec>),
    Decimal {
        precision: String,
        scale: String,
        rounding: String,
    },
    Text {
        range: RangeSpec,
        unit: TextUnit,
    },
    Bytes(RangeSpec),
    Instant(InstantUnit),
    Enum(Vec<String>),
    Id(Path),
    Row(Path),
    Pick {
        schema: Path,
        fields: Vec<String>,
    },
    List {
        elem: Box<TypeExpr>,
        range: Option<RangeSpec>,
    },
    Map {
        key: Box<TypeExpr>,
        value: Box<TypeExpr>,
        range: Option<RangeSpec>,
    },
    Option(Box<TypeExpr>),
    Record(Vec<RecordField>),
    Named {
        path: Path,
        projection: Option<NamedTypeProj>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamedTypeProj {
    Fields(Vec<String>),
    Member(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextUnit {
    Bytes,
    Codepoints,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstantUnit {
    Ms,
    Us,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordField {
    pub name: String,
    pub ty: TypeExpr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangeSpec {
    pub lo: Option<String>,
    pub hi: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecFnDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub ret: TypeExpr,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedAttrDecl {
    pub name: String,
    pub attrs: Vec<AttrItem>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvariantDecl {
    pub name: String,
    pub by: Vec<Path>,
    pub scope: InvScope,
    pub description: Option<String>,
    pub body: InvariantBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvScope {
    Always,
    OnInvoke(Ref),
    OnTerminalExit,
    OnQuiescence,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvariantBody {
    Expr(Expr),
    Pattern(PatternCall),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentDecl {
    pub name: String,
    pub deps: Vec<Path>,
    pub async_deps: Vec<Path>,
    pub modifies: Vec<Path>,
    pub description: Option<String>,
    pub members: Vec<CompMember>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompMember {
    pub comments: Vec<Comment>,
    pub attrs: Vec<Attr>,
    pub vis: Option<Visibility>,
    pub kind: CompMemberKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompMemberKind {
    Machine(MachineDecl),
    Port(PortDecl),
    Macro(MacroCall),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortDecl {
    pub compensation: bool,
    pub name: String,
    pub tail: PortTail,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortTail {
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub clauses: Vec<PortClause>,
    pub body: Option<Vec<PortBodyItem>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Param {
    Spread { schema: Path, fields: Vec<String> },
    Named { name: String, ty: Option<TypeExpr> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortClause {
    Fails(Vec<OutcomeSpec>),
    Env(Vec<String>),
    Effects(Vec<Effect>),
    Atomic(AtomicSpec),
    Idempotent(Vec<AttrItem>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutcomeSpec {
    pub tag: String,
    pub guard: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Pure,
    Nondet,
    Reads(Path),
    Writes(Path),
    External(Path),
    Acquires(Path),
    Releases(Path),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AtomicSpec {
    None,
    DbTxn(Path),
    Lock(Path),
    SingleWriter(Path),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortBodyItem {
    Description(String),
    Requires(Expr),
    OkWhen(Expr),
    EnsuresOk(Expr),
    Assumes(AssumesSpec),
    CreatesOnOk(Vec<Path>),
    CreatesOnFail(Vec<VariantOblArm>),
    CreatesOnEnv(Vec<VariantOblArm>),
    DischargesOnOk(Vec<Path>),
    DischargesOnFail(Vec<VariantOblArm>),
    DischargesIfActiveOnOk(Vec<Path>),
    TransformsOnOk { from: Vec<Path>, to: Path },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssumesSpec {
    List(Vec<Path>),
    Wildcard(WildcardSet),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantOblArm {
    pub tag: String,
    pub obligations: Vec<Path>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineDecl {
    pub name: String,
    pub kind: MachineKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MachineKind {
    Pattern(PatternCall),
    Inline {
        attrs: Vec<AttrItem>,
        members: Vec<MachineMember>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MachineMember {
    Description(String),
    GhostCounter {
        name: String,
        ty: TypeExpr,
        init: String,
    },
    Attr(Attr),
    Transition(TransitionRule),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionRule {
    pub name: Option<String>,
    pub from: Vec<String>,
    pub kind: TransitionKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionKind {
    Normal {
        to: TransitionTarget,
        via_kind: ViaKind,
        via: Ref,
        guard: Option<Expr>,
        deltas: Vec<DeltaItem>,
        inhibited_under: Vec<Path>,
    },
    Env {
        branches: Vec<EnvBranch>,
        via: Ref,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionTarget {
    Tag(String),
    SelfState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViaKind {
    Normal,
    Err,
    AutoEnv,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeltaItem {
    pub counter: String,
    pub sign: char,
    pub amount: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvBranch {
    pub name: String,
    pub observable: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowDecl {
    pub name: String,
    pub mode: FlowMode,
    pub target: Ref,
    pub attrs: Vec<AttrItem>,
    pub description: Option<String>,
    pub concurrency: Option<Vec<AttrItem>>,
    pub hold_locks: Vec<LockSpan>,
    pub enforces: Option<Vec<Path>>,
    pub body: FlowBody,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowMode {
    Exemplary,
    Normative,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockSpan {
    pub lock: Path,
    pub from_step: String,
    pub to_step: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowBody {
    Explicit(Vec<ExplicitFlowItem>),
    Sectioned {
        steps: Vec<StepDecl>,
        compensate: Option<CompensateSection>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplicitFlowItem {
    pub is_compensate: bool,
    pub step: StepDecl,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompensateSection {
    Steps(Vec<StepDecl>),
    Pattern(PatternCall),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepDecl {
    pub comments: Vec<Comment>,
    pub name: String,
    pub tail: StepTail,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepTail {
    pub bind: Option<String>,
    pub callee: Ref,
    pub args: Vec<CallArg>,
    pub retry: Option<Vec<AttrItem>>,
    pub next: Option<StepTarget>,
    pub outcomes: Vec<StepOutcomeClause>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallArg {
    pub name: Option<String>,
    pub value: Expr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepTarget {
    Simple(SimpleTarget),
    Conditional {
        arms: Vec<(Expr, SimpleTarget)>,
        else_target: SimpleTarget,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SimpleTarget {
    Step(String),
    Ok(Option<Expr>),
    Err(String),
    Env(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepOutcomeClause {
    PropagateFail(Vec<String>),
    PropagateEnv(Vec<String>),
    OnFail(Vec<OutcomeArm>),
    OnEnv(Vec<OutcomeArm>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutcomeArm {
    pub tag: String,
    pub target: SimpleTarget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroCall {
    pub path: Path,
    pub name: String,
    pub attrs: Vec<AttrItem>,
    pub body: Option<Vec<MacroBodyItem>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacroBodyItem {
    Description(String),
    Field { name: String, ty: TypeExpr },
    Assign { name: String, val: AttrVal },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attr {
    pub path: Vec<String>,
    pub args: Option<Vec<AttrItem>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternCall {
    pub path: Path,
    pub args: Vec<AttrItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttrItem {
    Named { key: AttrKey, value: AttrVal },
    Positional(AttrVal),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttrKey {
    Word(String),
    Outcome(FieldPath, String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttrVal {
    List {
        items: Vec<Self>,
        suffix: Option<ListValSuffix>,
    },
    TagTransition {
        from: String,
        to: TransitionTarget,
    },
    Wildcard(WildcardSet),
    Record(Vec<(String, Self)>),
    Range(RangeSpec),
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListValSuffix {
    Arrow(TransitionTarget),
    FatArrow(Path),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WildcardSet {
    pub ops: Vec<(WildcardOp, Vec<Path>)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WildcardOp {
    Sub,
    Add,
}

/// Pure, total, quantifier-free `FaroExpr`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    Literal(Literal),
    Some(Box<Self>),
    Obligation {
        any_active: bool,
        target: Path,
    },
    Record(Vec<(String, Self)>),
    Ref(Ref),
    Call {
        callee: Ref,
        args: Vec<AttrItem>,
    },
    Paren(Box<Self>),
    Unary {
        op: UnaryOp,
        expr: Box<Self>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Self>,
        right: Box<Self>,
    },
    InList {
        expr: Box<Self>,
        items: Vec<Literal>,
    },
    InRange {
        expr: Box<Self>,
        range: RangeSpec,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Literal {
    Int(String),
    Dec(String),
    Str(String),
    Tag(String),
    Bool(bool),
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Implies,
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
}

/// Parsed MCP `faro_what_if` op-line (`docs/lang/01-faro-language-spec.md` §2.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpLine {
    Add {
        kind: OpKind,
        target: Ref,
        like: Option<Ref>,
        body: Option<Box<OpInlineBody>>,
    },
    AddMacro {
        path: Path,
        target: Ref,
        attrs: Vec<AttrItem>,
        body: Option<Vec<MacroBodyItem>>,
    },
    Set {
        target: Ref,
        field: String,
        op: SetOp,
        value: OpValue,
    },
    Del {
        target: Ref,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    Datastore,
    Assumption,
    Schema,
    Column,
    Type,
    SpecFn,
    Lock,
    Obligation,
    Invariant,
    Source,
    Component,
    Machine,
    Counter,
    Transition,
    Port,
    Flow,
    Step,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetOp {
    Assign,
    AddAssign,
    SubAssign,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpInlineBody {
    Column {
        ty: TypeExpr,
        default: Option<Literal>,
        attrs: Vec<ColAttr>,
    },
    Assumption(String),
    Type(TypeRhs),
    SpecFn {
        params: Vec<Param>,
        ret: TypeExpr,
    },
    Attrs(Vec<AttrItem>),
    Invariant {
        by: Vec<Path>,
        scope: InvScope,
        body: InvariantBody,
    },
    Counter {
        ty: TypeExpr,
        init: String,
    },
    Transition(TransitionRule),
    Port(PortTail),
    Step(StepTail),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpValue {
    RawText(String),
    Param(Param),
    Word(String),
    Type(TypeExpr),
    OutcomeSpecs(Vec<OutcomeSpec>),
    OutcomeSpec(OutcomeSpec),
    Tags(Vec<String>),
    Tag(String),
    OutcomeArms(Vec<OutcomeArm>),
    VariantObls(Vec<VariantOblArm>),
    LockSpans(Vec<LockSpan>),
    StepTarget(StepTarget),
    Effects(Vec<Effect>),
    Atomic(AtomicSpec),
    Attrs(Vec<AttrItem>),
    Paths(Vec<Path>),
    Wildcard(WildcardSet),
    Ref(Ref),
    Int(String),
    Expr(Expr),
    AttrVal(AttrVal),
}
