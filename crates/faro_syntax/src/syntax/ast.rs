//! Abstract Syntax Tree for `.faro` v0.2 declarations, schemas, types, components, ports,
//! machines, attributes, and pure `FaroExpr` expressions (`docs/lang/03-faro-v0.2-syntax-spec.md` §5).

use crate::diag::Span;
use crate::syntax::ast_flow::FlowDecl;
use crate::syntax::token::Comment;

/// A parsed `.faro` v0.2 file with lossless comments, unescaped `///` docs, and exact spans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub header_comments: Vec<Comment>,
    pub version: Option<String>,
    pub namespace_comments: Vec<Comment>,
    pub description: Option<String>,
    pub namespace: Path,
    pub entries: Vec<TopEntry>,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// Top-level declaration inside a `.faro` v0.2 file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopEntry {
    pub comments: Vec<Comment>,
    pub description: Option<String>,
    pub macro_attrs: Vec<MacroAttr>,
    pub bracket_attrs: Vec<AttrItem>,
    pub vis: Option<Visibility>,
    pub kind: TopEntryKind,
    pub span: Span,
}

/// Concrete top-level entry variants in `.faro` v0.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopEntryKind {
    Import(ImportSpec),
    Use(ImportSpec),
    Relaxations(RelaxationsDecl),
    Datastore(DatastoreDecl),
    Struct(StructDecl),
    Type(TypeDecl),
    ExternFn(ExternFnDecl),
    Lock(NamedDecl),
    Obligation(NamedDecl),
    Source(NamedDecl),
    Invariant(InvariantDecl),
    Machine(MachineDecl),
    Component(ComponentDecl),
    Flow(Box<FlowDecl>),
    Macro(MacroDecl),
}

/// Visibility modifier (`internal`, `pub`, `pub(parent)`, `pub(in Path)`).
///
/// Omitting visibility defaults to `internal`; `Visibility::Internal` is parsed so `faro fmt`
/// can normalize it away deterministically.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Visibility {
    Internal,
    Pub,
    PubParent,
    PubIn(Path),
}

/// `::`-separated namespace or item path (`App::Payments::Settlement`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Path {
    pub segments: Vec<String>,
}

/// `Path` followed by `.word` member projections (`settlement_db.dedup_claims.order_id`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldPath {
    pub path: Path,
    pub fields: Vec<String>,
}

/// `import` / `use` target specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSpec {
    pub path: Path,
    pub tail: ImportTail,
}

/// Trailing alias or `{ ... }` group on `import` / `use`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportTail {
    Plain,
    Alias(String),
    Group(Vec<ImportGroupItem>),
}

/// Single entry inside an `import` / `use` `{ ... }` group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportGroupItem {
    pub name: String,
    pub alias: Option<String>,
}

/// `relaxations { ... }` block declaring named optimistic fault-model assumptions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelaxationsDecl {
    pub entries: Vec<RelaxationEntry>,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// A single relaxation entry with unescaped prose text (`R2`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelaxationEntry {
    pub comments: Vec<Comment>,
    pub description: Option<String>,
    pub vis: Option<Visibility>,
    pub name: String,
    /// Unescaped rationale text (`R2`).
    pub text: String,
    pub span: Span,
}

/// `datastore <name>: <kind> { <SchemaDecl>* }` (body optional for bodyless datastores).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatastoreDecl {
    pub name: String,
    pub kind: String,
    pub has_body: bool,
    pub schemas: Vec<SchemaDecl>,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// Nested `schema <name> { <SchemaMember>* }` inside a `datastore`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaDecl {
    pub comments: Vec<Comment>,
    pub description: Option<String>,
    pub bracket_attrs: Vec<AttrItem>,
    pub vis: Option<Visibility>,
    pub name: String,
    pub members: Vec<SchemaMember>,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// Column or composite table constraint inside a `schema`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaMember {
    pub comments: Vec<Comment>,
    pub description: Option<String>,
    pub bracket_attrs: Vec<AttrItem>,
    pub kind: SchemaMemberKind,
    pub span: Span,
}

/// Concrete member inside a `schema { ... }` body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaMemberKind {
    Pk(Vec<String>),
    Unique(Vec<String>),
    Fk(ForeignKeyDecl),
    Column(ColumnDecl),
}

/// Composite foreign-key constraint: `fk(col1, col2) -> db.target(tcol1, tcol2)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignKeyDecl {
    pub columns: Vec<String>,
    pub target_schema: FieldPath,
    pub target_columns: Vec<String>,
    pub span: Span,
}

/// Column declaration inside a `schema`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnDecl {
    pub name: String,
    pub ty: TypeExpr,
    pub default: Option<Literal>,
    pub span: Span,
}

/// `struct <Name> { <FieldDecl>* }` product record declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructDecl {
    pub name: String,
    pub fields: Vec<FieldDecl>,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// Field inside a `struct` or inline `{ ... }` record type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldDecl {
    pub comments: Vec<Comment>,
    pub description: Option<String>,
    pub name: String,
    pub ty: TypeExpr,
    pub span: Span,
}

/// `type <Name> = opaque | distinct <TypeExpr> | <TypeExpr>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDecl {
    pub name: String,
    pub rhs: TypeRhs,
    pub span: Span,
}

/// Right-hand side of a `type` declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeRhs {
    Opaque,
    Distinct(TypeExpr),
    Alias(TypeExpr),
}

/// A type expression with optional `?` nullability suffix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeExpr {
    pub base: BaseType,
    pub optional: bool,
}

/// Core non-optional type expression variants in `.faro` v0.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaseType {
    Void,
    Bool,
    Uuid,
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
    Id(FieldPath),
    Row(FieldPath),
    Pick {
        schema: FieldPath,
        fields: Vec<String>,
    },
    Fk {
        schema: FieldPath,
        column: String,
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
    Record {
        fields: Vec<FieldDecl>,
        trailing_comments: Vec<Comment>,
    },
    Named(FieldPath),
}

/// String length unit for `Text(range, bytes | codepoints)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextUnit {
    Bytes,
    Codepoints,
}

/// Precision unit for `Instant(ms | us)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstantUnit {
    Ms,
    Us,
}

/// Inclusive integer range specification (`lo..hi`, `lo..`, or `..hi`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangeSpec {
    pub lo: Option<String>,
    pub hi: Option<String>,
}

/// `extern fn <name>(<ParamList>?) -> <TypeExpr>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternFnDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub ret: TypeExpr,
    pub span: Span,
}

/// Named parameter in a `port` or `extern fn` signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    pub name: String,
    pub ty: Option<TypeExpr>,
    pub span: Span,
}

/// Bodyless named declaration (`lock <name>`, `obligation <name>`, `source <name>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedDecl {
    pub name: String,
    pub span: Span,
}

/// `invariant <name> { <PatternCall | FaroExpr> }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvariantDecl {
    pub name: String,
    pub body_comments: Vec<Comment>,
    pub body: InvariantBody,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// Body of an `invariant` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvariantBody {
    Expr(Expr),
    Pattern(PatternCall),
}

/// `component <name> { <CompMember>* }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentDecl {
    pub name: String,
    pub members: Vec<CompMember>,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// Member inside a `component { ... }` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompMember {
    pub comments: Vec<Comment>,
    pub description: Option<String>,
    pub macro_attrs: Vec<MacroAttr>,
    pub bracket_attrs: Vec<AttrItem>,
    pub vis: Option<Visibility>,
    pub kind: CompMemberKind,
    pub span: Span,
}

/// Concrete `component` member variants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompMemberKind {
    Machine(MachineDecl),
    Port(Box<PortDecl>),
    Macro(MacroDecl),
}

/// `port <name>(<ParamList>?) <PortBody>?`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub body: Option<PortBody>,
    pub span: Span,
}

/// Body of a `port`: optional `requires`, `returns`, and `ensures`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortBody {
    pub requires_comments: Vec<Comment>,
    pub requires: Option<Expr>,
    pub returns_comments: Vec<Comment>,
    pub returns: Option<ReturnsBlock>,
    pub ensures_comments: Vec<Comment>,
    pub ensures: Option<Expr>,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// `returns { ok: ..., logic_err: [...], env_err: [...] }` inside a `port`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnsBlock {
    pub ok_comments: Vec<Comment>,
    pub ok: Option<OkChannel>,
    pub logic_err_comments: Vec<Comment>,
    pub logic_err: Option<Vec<OutcomeSpec>>,
    pub env_err_comments: Vec<Comment>,
    pub env_err: Option<Vec<OutcomeSpec>>,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// `ok: <TypeExpr> (when <FaroExpr>)? <OblMod>*`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OkChannel {
    pub ty: TypeExpr,
    pub guard: Option<Expr>,
    pub obl_mods: Vec<OblMod>,
    pub span: Span,
}

/// Single `logic_err` or `env_err` tag outcome with optional `when` guard and obligation modifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutcomeSpec {
    pub tag: String,
    pub guard: Option<Expr>,
    pub obl_mods: Vec<OblMod>,
    pub span: Span,
}

/// Inline obligation modifier on an `ok`, `logic_err`, or `env_err` outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OblMod {
    Creates(Vec<Path>),
    Discharges(Vec<Path>),
    DischargesIfActive(Vec<Path>),
    Transforms { from: Vec<Path>, to: Path },
}

/// `machine <Name> (= <PatternCall> | { <MachineMember>* })`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineDecl {
    pub name: String,
    pub tail: MachineTail,
    pub span: Span,
}

/// Right-hand side of a `machine` declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MachineTail {
    Pattern(PatternCall),
    Inline {
        members: Vec<MachineMember>,
        trailing_comments: Vec<Comment>,
    },
}

/// Member inside an inline `machine { ... }` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MachineMember {
    Counter(CounterDecl),
    Transition(TransitionRule),
}

/// `counter <name>: <TypeExpr> = <SignedInt>` inside a `machine`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CounterDecl {
    pub comments: Vec<Comment>,
    pub description: Option<String>,
    pub name: String,
    pub ty: TypeExpr,
    pub init: String,
    pub span: Span,
}

/// State-machine transition rule with optional label, prefix attributes, and exact span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionRule {
    pub comments: Vec<Comment>,
    pub description: Option<String>,
    pub bracket_attrs: Vec<AttrItem>,
    pub name: Option<String>,
    pub from: Vec<String>,
    pub rhs: TransitionRhs,
    pub span: Span,
}

/// Right-hand side of `StateSet -> TransitionRhs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionRhs {
    Normal {
        to: TransitionTarget,
        trigger: TransitionTrigger,
        guard: Option<Expr>,
        updates: Vec<CounterUpdate>,
    },
    Uncertain {
        outcomes: Vec<String>,
        port: FieldPath,
        env_tag: String,
    },
}

/// Target state of a normal machine transition (`'State'` or `self`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionTarget {
    Tag(String),
    SelfState,
}

/// Event triggering a machine transition (`timer(ident)` or `port(.logic_err|'Tag')?`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionTrigger {
    Timer(String),
    Port {
        port: FieldPath,
        err: Option<(ErrChannel, String)>,
    },
}

/// Error outcome channel selector (`.logic_err` or `.env_err`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrChannel {
    LogicErr,
    EnvErr,
}

/// Single counter mutation inside `{ c += 1, d -= 2 }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CounterUpdate {
    pub counter: String,
    pub op: CounterOp,
    pub amount: String,
}

/// Counter update operator (`+=` or `-=`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CounterOp {
    AddAssign,
    SubAssign,
}

/// Generic decorator macro attribute: `@Path ( "(" AttrList? ")" )?`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroAttr {
    /// Path segments without leading `@` (e.g. `["tx_rw"]` or `["Patterns", "audited_tx_rw"]`).
    pub path: Vec<String>,
    pub args: Option<Vec<AttrItem>>,
    pub span: Span,
}

/// Generic generator macro declaration: `[Vis] @Path Name(AttrList?) { MacroBodyItem* }?`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroDecl {
    /// Path segments without leading `@` (e.g. `["webhook"]` or `["std", "http", "webhook"]`).
    pub path: Vec<String>,
    pub name: String,
    pub args: Vec<AttrItem>,
    pub body: Option<Vec<MacroBodyItem>>,
    pub trailing_comments: Vec<Comment>,
    pub span: Span,
}

/// Single entry inside a generator macro's `{ ... }` body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroBodyItem {
    pub comments: Vec<Comment>,
    pub description: Option<String>,
    pub name: String,
    pub kind: MacroBodyKind,
    pub span: Span,
}

/// Field type or attribute assignment inside a generator macro body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacroBodyKind {
    Field(TypeExpr),
    Assign(AttrVal),
}

/// Pattern or property helper call: `Path(AttrList?)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternCall {
    pub path: Path,
    pub args: Vec<AttrItem>,
    pub span: Span,
}

/// Single item inside `[...]` attributes, macro arguments, `concurrency`, `retry`, or `PatternCall`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttrItem {
    Named { key: AttrKey, value: AttrVal },
    Positional(AttrVal),
}

/// Key of a named `AttrItem`: single `Word` or multi-segment `FieldPath`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttrKey {
    Word(String),
    FieldPath(FieldPath),
}

/// Attribute value in `[...]`, `@...(...)`, `concurrency { ... }`, `retry(...)`, or `PatternCall`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttrVal {
    List {
        items: Vec<Self>,
        fat_arrow: Option<Path>,
    },
    /// Spread item such as `...local` or `...target_port.relaxed_by`.
    Spread(FieldPath),
    /// Pattern table wildcard cell (`*`).
    Wildcard,
    Record(Vec<(String, Self)>),
    Range(RangeSpec),
    Expr(Expr),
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
    FieldPath(FieldPath),
    Call {
        callee: FieldPath,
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

/// Literal values in expressions, defaults, and `in [...]` lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Literal {
    Int(String),
    Dec(String),
    Str(String),
    Tag(String),
    Bool(bool),
    None,
}

/// Unary expression operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
}

/// Binary expression operator.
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
