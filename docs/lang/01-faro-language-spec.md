# `.faro` Language Specification (v0.1 — Superseded Archive)

> **Superseded by `v0.2`:** The active `.faro 0.2` syntax, EBNF grammar, real-world defaults, `what-if` op-line specification, and Deep `E3` SQL semantics live in [`03-faro-v0.2-syntax-spec.md`](./03-faro-v0.2-syntax-spec.md). This document is preserved as the historical `v0.1` architecture and decidability-boundary baseline.
>
> **Status:** Archived v0.1 (Superseded by `03-faro-v0.2-syntax-spec.md`)  
> **Owner:** `@lang-core` (PL & Type-System Architect)  
> **Foundations:** Phase 1 Guardrails [`00`](../phase1/00-paradigms-and-phase2-guardrails.md) (`G1`–`G16`), Decisions [`03`](../phase1/03-critical-review-and-decisions.md), Agent-First Notes [`04`](../phase1/04-notes-and-agent-first-ideas.md), MCP Contract [`05`](../phase1/05-agent-mcp-contract.md), DSL Benchmark [`06`](../phase1/06-dsl-and-abstraction-benchmark.md).  
> **Companion Docs:** [`02-multi-domain-validation.md`](./02-multi-domain-validation.md) (3-domain stress test) · [`03-language-review-and-prototype-plan.md`](./03-language-review-and-prototype-plan.md) (audit & Rust prototype blueprint).

---

## 1. Design Philosophy & Decidability Boundary

**`.faro`** is a **Verified Architecture, Schema, Contract & Flow Specification Language** serving as the deterministic shared medium between human intent, fast automated verification (`<200 ms` warm), and AI-generated executable code in any target language (Rust, Go, C#, Python, TypeScript, etc.).

### 1.1 Five Non-Negotiable Principles

1. **Algorithms are Black Boxes (Strictly Non-Turing-Complete):** Complex computation (cryptography, parsing, scoring, ML, sorting) lives in executable target languages, never in `.faro`. An algorithmic unit is a contracted `port` (plus optional bodyless `spec fn` symbols) carrying a first-class plain-language `description`, formal types, nullability, ranges, outcome guards (`ok_when`, `fails ['X' when ...]`), `requires`/`ensures_ok`, and failure variants.
2. **Decidable Core (`QF_UF_DT_LIA` + Finite Guarded Workflow Net):** Every `.faro` program compiles deterministically to a closed **Core Kernel** verified by four layered engines: `E0` (namespaces, visibility, types, wiring), `E1` (Datalog cycles/locks), `E2` (intervals + SMT `QF_UF_DT_LIA`), and `E3`/`E4` (finite 1-safe guarded workflow net + bounded interleaving with net↔SMT CEGAR). Unsupported constructs or counter budgets always emit `UNKNOWN(reason)` (`G9`, `G13`).
3. **100% Language-Neutral (`G1`–`G16`):** No target-language types (`i64`, `number`, `float`), paths, frameworks, or thread/async primitives exist in `.faro`. Code bindings live strictly in optional `.faro/bindings/*.yaml` sidecars (`G7`).
4. **Fixed Grammar, Extensible Semantics:** Standard libraries (`std::patterns`, `std::props`, `std::bus`, `std::http`, `std::cron`) introduce domain constructs through **three fixed syntactic hooks** and lower onto a closed Core Kernel (including the general **`source`** primitive for environment-initiated invocations) — never mutating the lexer, parser, `faro fmt`, visual canvas, or MCP op-line grammar.
5. **Progressive Formalism (`L0` → `L3`):** A valid `.faro` file starts at 5 lines (`L0` topology, descriptions, visibility, cycle checks) and deepens additively through `L1` (schemas/nullability), `L2` (ranges/contracts), and `L3` (state machines, locks, obligations, sources, concurrency, environment faults) without rewriting earlier levels.

### 1.2 Explicit In-Language vs. Strictly Out-of-Language Table

| Concern | Status | `.faro` Representation / Mechanism | Why (Decidability / Polyglot Rule) |
| :--- | :---: | :--- | :--- |
| Topology, nested namespaces, visibility | **In** | `namespace A::B::C`, `import`, `pub` / `pub(parent)` / `pub(in P)` / `internal` | Linear-time `E0`/`E1` DAG & encapsulation checks; maps to visual groups and target modules. |
| Human/agent intent prose | **In** | `description "..."` (non-semantic; excluded from `contract_digest`) | Guides implementing agents and reviewers without proof-cache churn (`04` §6). |
| Schemas, PK/UK/FK, nullability, ranges | **In** | `schema`, `Int(lo..hi)`, `Decimal`, `Text(lo..hi, unit)`, `T?`, `Id<T>`, `opaque`, `distinct` | `G2` mathematical types; `E2` interval + `QF_LIA` decidability; `E_SCHEMA_FK_CYCLE`. |
| Pure algorithmic contracts & UFs | **In** | `port ... effects [pure]` + bodyless `spec fn f(x) -> T` (`QF_UF_DT_LIA`) | Proves algebraic/relational invariants (e.g., PKCE match) without coding SHA-256. |
| Finite-state lifecycles, bags, locks, obligations, env sources | **In** | `machine` (with `instances: N`), bounded `ghost counter`, `lock`, `obligation`, `source` | Finite 1-safe guarded workflow net (`E3`/`E4`); catches deadlocks, races, leaks in ms. |
| Three-way outcomes & environment faults | **In** | `fails ['X' when ...]`, `env ['E']`, `~> [not_applied, applied]`, `via auto_env` | `G4`, `G12`, `G16`: domain errors, adversarial env faults, and UB never conflated. |
| Wired assumptions & honest verdicts | **In** | `assumptions { pub A_...: "..." }` wired to semantic hooks + `used_assumptions` / `trusted_contracts` | `G1`, `G9`, `M1`: every assumption mechanically affects exploration (`W_ASSUMPTION_UNWIRED`). |
| Loops, recursion, mutable vars, arbitrary code | **OUT** | *Forbidden.* Algorithms live in target code behind a `port` + `description`. | Preserves termination, `<200 ms` verification, non-Turing-completeness. |
| Quantifiers (`forall`/`exists`), axioms, non-linear math (`x * y`), floats, regex | **OUT** | *Forbidden* (`E_NONLINEAR_ARITH`). Constant scaling (`2 * x`) is allowed. | `G3`: preserves `QF_UF_DT_LIA` decidability and cross-language runtime guard parity. |
| Unbounded FIFO queues / dynamic actor spawning | **OUT** | *Forbidden* (`M6`). Modeled via bounded `machine(instances: N)` + `source(max_events: N, max_duplicates: D)` + verdict caveat. | Unbounded FIFO channels are Turing-equivalent (Brand–Zafiropulo). |
| Target types, paths, frameworks, threads/async | **OUT** | *Forbidden* (`G2`, `G5`, `G7`). Lives in `.faro/bindings/*.yaml` and `faro.toml`. | Preserves polyglot portability across Rust, Go, C#, Python, TypeScript. |
| Raw temporal logic (`LTL`/`CTL`/`□`/`◇`) | **OUT** | *Forbidden* (`00` §4.4). Use fixed `InvScope` + `std::props` templates. | Avoids the TLA+ authoring cliff while keeping net/SMT encodings exact. |

---

## 2. Lexical Structure, Concrete Grammar (EBNF) & Op-Lines

`.faro` is **brace-delimited, whitespace-insensitive**, parsed by a **left-factored LL(2) recursive-descent parser + Pratt expression parser** (with single-token `AT_IDENT` attributes and contextual dispatch on `OpKind`/`OpField`), sharing its exact sub-parsers with MCP `faro_what_if` op-lines.

### 2.1 Lexical Rules

- **Encoding:** UTF-8.
- **Comments & Trivia:** Single-line `// ... \n` and nested block comments `/* ... */`. Preserved in the Concrete Syntax Tree (CST) so `faro fmt` and surgical AST/MCP edits are lossless.
- **Disjoint Literal Classes (Zero YAML Quote Ambiguity):**
  - `STR_LIT`: `"..."` (supports `\"`, `\\`, `\n`, `\t`) or multi-line `"""..."""` (common leading indent stripped). Used **only** for `description`, `assumption` prose, and `Text` values.
  - `TAG_LIT`: `'Ident'` matching `' [A-Za-z_][A-Za-z0-9_-]* '` (e.g., `'Held'`, `'VIP'`, `'CardDeclined'`, `'GatewayTimeout'`, `'None'`). **Single lexical class for all enum variants, machine states, and port outcome variants (`fails`/`env`)** — never collides with `Option` `None`, identifiers, or keywords.
  - `INT_LIT`: `[0-9]+(_[0-9]+)*` (e.g., `10_000_000`, `0`).
  - `DEC_LIT`: `[0-9]+(_[0-9]+)* "." [0-9]+` (base-10 `Decimal` literal; also accepted in `FileHeader` `faro 0.1` / `faro 0.1.0`, eliminating any separate `VERSION` token collision).
  - `AT_IDENT`: `@[A-Za-z_][A-Za-z0-9_]*` with **no** intervening whitespace (lexed as **one single token**, e.g., `@pk`, `@uk`, `@fk`, `@tx_rw`, `@std`). A standalone `@` followed by whitespace lexes as `@`.
- **Complete Punctuation & Operator Token Set:**
  `{` `}` `(` `)` `[` `]` `<` `>` `::` `.` `#` `,` `:` `;` `->` `~>` `=>` `...` `..` `@` `!` `?` `|` `&&` `||` `==` `!=` `<=` `>=` `+` `-` `*` `=` `+=` `-=`
  - **Strict Separator Discipline:** `::` = namespace/library/hygienic-macro path (`App::Security::Tokens`, `OrderEvents::Pending`); `.` = member/port/column/field/state projection (`Auth::oauth.verifyToken`, `orders.status`, `OrderEvents.publish`); `#` = port outcome tag (`charge#'GatewayTimeout'`).
- **Minimal Reserved Keywords (26 words only — item starters & logic/option atoms):**
  `namespace`, `import`, `use`, `pub`, `internal`, `datastore`, `assumptions`, `assumption`, `schema`, `type`, `spec`, `lock`, `obligation`, `invariant`, `component`, `machine`, `port`, `flow`, `source`, `when`, `else`, `true`, `false`, `implies`, `Some`, `None`.
- **`IDENT` vs. `Word` (Keyword-Free Field Positions):**
  - `IDENT`: `[A-Za-z_][A-Za-z0-9_]*` excluding the 26 Reserved Keywords.
  - `Word ::= IDENT | <any Reserved Keyword>` — accepted immediately after `.` or `#`, and immediately before `:` or `=` in field/attribute/record/schema-column/macro-body positions! Thus `orders.type`, `x.lock`, `set id.description = ...`, `set svc.op.fails += ...`, `set svc.op.in += ...`, `lock: order_row`, and `env: 'StorageUnavailable'` all parse with zero keyword collisions.
- **Complete Contextual Keywords (lexed as `IDENT`, matched by syntactic position):**
  `faro`, `as`, `parent`, `in`, `description`, `opaque`, `distinct`, `fn`, `compensation`, `step`, `steps`, `compensate`, `hold_locks`, `from`, `to`, `on`, `by`, `for`, `always`, `via`, `err`, `env`, `auto_env`, `fails`, `fail`, `effects`, `atomic`, `idempotent`, `deps`, `async_deps`, `modifies`, `ghost`, `counter`, `delta`, `inhibited_under`, `retry`, `on_fail`, `on_env`, `ok`, `self`, `assert`, `enforces`, `concurrency`, `exemplary`, `normative`, `invoke`, `terminal_exit`, `quiescence`, `requires`, `ok_when`, `ensures_ok`, `assumes`, `creates_on_ok`, `creates_on_fail`, `creates_on_env`, `discharges_on_ok`, `discharges_on_fail`, `discharges_if_active_on_ok`, `transforms_on_ok`, `pure`, `nondet`, `reads`, `writes`, `external`, `acquires`, `releases`, `db_txn`, `single_writer`, `none`, `deferrable`, `bytes`, `codepoints`, `ms`, `us`, `rounding`, `observable`, `active`, `any_active`, `out`, `req`, `outcome`, `state`, `Unit`, `Bool`, `Int`, `Decimal`, `Text`, `Bytes`, `Instant`, `Enum`, `Id`, `Row`, `Pick`, `List`, `Map`, `Option`, and all `BuiltinFn` names (`div_floor`, `div_trunc`, `mod_euclid`, `min`, `max`, `unwrap_or`, `is_some`, `is_none`, `len_bytes`, `len_codepoints`, `len`).

### 2.2 Complete Left-Factored Concrete Grammar (EBNF)

```ebnf
(* ── File & Module Header (Unified Left-Factored Top-Level Loop) ──────── *)
File              ::= FileHeader?
                      NamespaceDecl
                      Description?
                      TopEntry*
(* Semantic ordering rule: UseDecl and ImportTail must precede all ItemTail / AssumptionsBlock *)

FileHeader        ::= "faro" DEC_LIT ("." INT_LIT)?
NamespaceDecl     ::= "namespace" Path
Description       ::= "description" STR_LIT

TopEntry          ::= UseDecl
                    | AssumptionsBlock
                    | Attr* Vis? (ImportTail | ItemTail)
(* Attr* is semantically disallowed before ImportTail *)

ImportTail        ::= "import" Path
                      ( "as" IDENT
                      | "::" "{" ImportItem ("," ImportItem)* ","? "}" )?
ImportItem        ::= IDENT ("as" IDENT)?

UseDecl           ::= "use" Path
                      ( "as" IDENT
                      | "::" "{" UseItem ("," UseItem)* ","? "}" )?
UseItem           ::= IDENT ("as" IDENT)?

Vis               ::= "internal"
                    | "pub" ( "(" ( "parent" | "in" Path ) ")" )?

(* ── Unified Left-Factored References ─────────────────────────────────── *)
(* When scanning Path, stop before "::" "{" (single lookahead after "::") *)
Path              ::= IDENT ("::" IDENT)*
FieldPath         ::= Path ("." Word)*
Ref               ::= FieldPath ("#" TAG_LIT)?
(* Post-parse Ref sub-kinds validated semantically:
   MemberRef  = Path "." Word                  (no "#")
   OutcomeRef = (Path ".")? Word "#" TAG_LIT   (has "#") *)

(* ── Top-Level Items ──────────────────────────────────────────────────── *)
ItemTail          ::= DatastoreTail
                    | AssumptionTail
                    | SchemaTail
                    | TypeTail
                    | SpecFnTail
                    | LockTail
                    | ObligationTail
                    | InvariantTail
                    | ComponentTail
                    | FlowTail
                    | SourceTail
                    | MacroTail

DatastoreTail     ::= "datastore" IDENT ":" IDENT "(" AttrList? ")" ("{" Description "}")?

AssumptionsBlock  ::= "assumptions" "{" AssumptionEntry* "}"
AssumptionEntry   ::= Vis? IDENT ":" STR_LIT ";"?
AssumptionTail    ::= "assumption" IDENT ":" STR_LIT

(* ── Schemas, Types & Black-Box Spec Functions ────────────────────────── *)
SchemaTail        ::= "schema" IDENT ( "@" Path | AT_IDENT ("::" IDENT)* )? ("(" AttrList ")")? "{"
                        Description?
                        SchemaMember*
                      "}"
(* Only @fk takes parens at column level; @pk/@uk(...) is strictly table-level -> LL(2) via AT_IDENT *)
SchemaMember      ::= ("@pk" | "@uk") "(" IdentList ")" ("," | ";")?
                    | Word ":" TypeExpr ("=" Literal)? ColAttr* ("," | ";")?
ColAttr           ::= "@pk" | "@uk" | "@fk" "(" FieldPath ("," "deferrable")? ")"

TypeTail          ::= "type" IDENT "=" TypeRhs ("{" Description "}")?
TypeRhs           ::= "opaque" | "distinct" TypeExpr | TypeExpr

TypeExpr          ::= BaseType "?"?
BaseType          ::= "Unit"
                    | "Bool"
                    | "Int" ("(" RangeSpec ")")?
                    | "Decimal" "(" INT_LIT "," INT_LIT "," "rounding" ":" IDENT ")"
                    | "Text" "(" RangeSpec "," ("bytes" | "codepoints") ")"
                    | "Bytes" "(" RangeSpec ")"
                    | "Instant" "(" ("ms" | "us") ")"
                    | "Enum" "[" TagList "]"
                    | "Id" "<" Path ">"
                    | "Row" "<" Path ">"
                    | "Pick" "<" Path "," "[" IdentList "]" ">"
                    | "List" "<" TypeExpr ">" ("(" RangeSpec ")")?
                    | "Map" "<" TypeExpr "," TypeExpr ">" ("(" RangeSpec ")")?
                    | "Option" "<" TypeExpr ">"
                    | "{" RecordField ("," RecordField)* ","? "}"
                    | Path ( "[" IdentList "]" | "." Word )?

RecordField       ::= Word ":" TypeExpr
RangeSpec         ::= SignedInt ".." SignedInt | SignedInt ".." | ".." SignedInt
SignedInt         ::= "-"? INT_LIT

SpecFnTail        ::= "spec" "fn" IDENT "(" ParamList? ")" "->" TypeExpr
                      ("{" Description "}")?

(* ── Locks, Obligations, Sources & Invariants ─────────────────────────── *)
LockTail          ::= "lock" IDENT "(" AttrList ")" ("{" Description "}")?
ObligationTail    ::= "obligation" IDENT "(" AttrList ")" ("{" Description "}")?
SourceTail        ::= "source" IDENT "(" AttrList ")" ("{" Description "}")?

InvariantTail     ::= "invariant" IDENT "by" "[" PathList "]" InvScope
                      ( ":" FaroExpr
                      | "=" PatternCall
                      | "{" Description? ("assert" ":" FaroExpr | "=" PatternCall) "}" )
InvScope          ::= "always"
                    | "on" "invoke" Ref
                    | "on" "terminal_exit"
                    | "on" "quiescence"

(* ── Components, Machines & Ports (Left-Factored Attr* Vis?) ──────────── *)
ComponentTail     ::= "component" IDENT CompHeaderClause* "{"
                        Description?
                        CompMember*
                      "}"
CompHeaderClause  ::= "deps" "[" PathList "]"
                    | "async_deps" "[" PathList "]"
                    | "modifies" "[" PathList "]"

CompMember        ::= Attr* Vis? CompMemberTail
CompMemberTail    ::= MachineTail
                    | "compensation"? "port" IDENT PortDeclTail
                    | MacroTail

PortDeclTail      ::= "(" ParamList? ")" ("->" TypeExpr)? PortClause* PortBody?
ParamList         ::= Param ("," Param)* ","?
Param             ::= "..." Path "[" IdentList "]"
                    | Word (":" TypeExpr)?

PortClause        ::= "fails" "[" OutcomeSpecList? "]"
                    | "env" "[" TagList? "]"
                    | "effects" "[" EffectList "]"
                    | "atomic" AtomicSpec
                    | "idempotent" "(" AttrList ")"

OutcomeSpecList   ::= OutcomeSpec ("," OutcomeSpec)* ","?
OutcomeSpec       ::= TAG_LIT ("when" FaroExpr)?

EffectList        ::= Effect ("," Effect)* ","?
Effect            ::= "pure" | "nondet"
                    | ("reads" | "writes" | "external" | "acquires" | "releases")
                      "(" Path ")"

AtomicSpec        ::= "none"
                    | "db_txn" "(" Path ")"
                    | "lock" "(" Path ")"
                    | "single_writer" "(" Path ")"

PortBody          ::= "{" PortBodyItem* "}"
PortBodyItem      ::= ( Description
                      | "requires" ":" FaroExpr
                      | "ok_when" ":" FaroExpr
                      | "ensures_ok" ":" FaroExpr
                      | "assumes" ":" ("[" PathList "]" | WildcardSet)
                      | "creates_on_ok" ":" "[" PathList "]"
                      | "creates_on_fail" ":" "{" VariantOblArms? "}"
                      | "creates_on_env" ":" "{" VariantOblArms? "}"
                      | "discharges_on_ok" ":" "[" PathList "]"
                      | "discharges_on_fail" ":" "{" VariantOblArms? "}"
                      | "discharges_if_active_on_ok" ":" "[" PathList "]"
                      | "transforms_on_ok" ":" "[" PathList "]" "=>" Path
                      ) ";"?
VariantOblArms    ::= VariantOblArm ("," VariantOblArm)* ","?
VariantOblArm     ::= TAG_LIT "=>" "[" PathList "]"

MachineTail       ::= "machine" IDENT
                      ( "=" PatternCall
                      | "(" AttrList ")" "{" MachineMember* "}" )
MachineMember     ::= Description
                    | "ghost" "counter" IDENT ":" TypeExpr "=" SignedInt
                    | Attr
                    | TransitionRule

TransitionRule    ::= (IDENT ":")? StateSet
                      ( "->" (TAG_LIT | "self") "via" ("err" | "auto_env")? Ref
                        ("when" FaroExpr)?
                        DeltaClause?
                        ("inhibited_under" "[" PathList "]")?
                      | "~>" "[" EnvBranchList "]" "via" "env" Ref )

StateSet          ::= TAG_LIT | "[" TagList "]"
DeltaClause       ::= "delta" "(" DeltaItem ("," DeltaItem)* ","? ")"
DeltaItem         ::= IDENT ":" ("+" | "-") INT_LIT
EnvBranchList     ::= EnvBranch ("," EnvBranch)* ","?
EnvBranch         ::= IDENT ("(" "observable" ":" BoolLit ")")?

(* ── Flows ────────────────────────────────────────────────────────────── *)
FlowTail          ::= "flow" IDENT ":" FlowMode "for" Ref ("(" AttrList ")")? "{"
                        Description?
                        ConcurrencyDecl?
                        HoldLocksDecl?
                        EnforcesDecl?
                        FlowBody
                      "}"
FlowMode          ::= "exemplary" | "normative"
ConcurrencyDecl   ::= "concurrency" "(" AttrList ")"
HoldLocksDecl     ::= "hold_locks" LockSpan ("," LockSpan)*
LockSpan          ::= Path "from" IDENT "to" IDENT
EnforcesDecl      ::= "enforces" "[" PathList? "]"

FlowBody          ::= ExplicitFlowItem*
                    | "steps" "{" StepDecl* "}" CompensateSection?
ExplicitFlowItem  ::= ("step" | "compensate") StepDecl
CompensateSection ::= "compensate" "{" StepDecl* "}"
                    | "compensate" "=" PatternCall

StepDecl          ::= IDENT ":" StepDeclTail
StepDeclTail      ::= StepBind? Ref "(" CallArgs? ")"
                      RetryClause?
                      ("->" StepTarget)?
                      StepOutcomeClause*
StepBind          ::= (IDENT | "_") "="
CallArgs          ::= CallArg ("," CallArg)* ","?
(* Left-factored: parse Word; if followed by ":", named arg; else FaroExpr *)
CallArg           ::= Word ":" FaroExpr | FaroExpr
RetryClause       ::= "retry" "(" AttrList ")"

(* Non-nested SimpleTarget prevents dangling "|" ambiguity *)
StepTarget        ::= SimpleTarget
                    | "when" FaroExpr "=>" SimpleTarget
                      ("|" "when" FaroExpr "=>" SimpleTarget)*
                      "|" "else" "=>" SimpleTarget
SimpleTarget      ::= IDENT
                    | "ok" "(" FaroExpr? ")"
                    | "err" "(" TAG_LIT ")"
                    | "env" "(" TAG_LIT ")"

StepOutcomeClause ::= "?" "fail" "[" TagList "]"
                    | "?" "env" "[" TagList "]"
                    | "on_fail" "{" OutcomeArm* "}"
                    | "on_env" "{" OutcomeArm* "}"
OutcomeArm        ::= TAG_LIT "=>" SimpleTarget ","?

(* ── Fixed-Grammar Library Extension Hooks (Section 6) ────────────────── *)
MacroTail         ::= Path "!" IDENT "(" AttrList? ")" ("{" MacroBodyItem* "}")?
MacroBodyItem     ::= Description
                    | Word ":" TypeExpr ("," | ";")?
                    | Word "=" AttrVal ("," | ";")?

Attr              ::= AT_IDENT ("::" Word)* ("(" AttrList? ")")?
PatternCall       ::= Path "(" AttrList? ")"

AttrList          ::= AttrItem ("," AttrItem)* ","?
(* Left-factored: positional AttrVal OR named `Word : AttrVal` / `FieldPath # TAG : AttrVal` (V8) *)
AttrItem          ::= Ref (":" AttrVal)?
                    | Word ":" AttrVal
                    | AttrVal
AttrVal           ::= "[" (AttrVal ("," AttrVal)* ","?)? "]"
                      ( "->" (TAG_LIT | "self") | "=>" Path )?
                    | TAG_LIT ("->" (TAG_LIT | "self"))?
                    | WildcardSet
                    | "{" (Word ":" AttrVal ("," Word ":" AttrVal)* ","?)? "}"
                    | SignedInt ".." SignedInt?
                    | ".." SignedInt
                    | FaroExpr

WildcardSet       ::= "*" ( ("-" | "+") "[" PathList "]" )*

(* ── Pure, Total, Quantifier-Free FaroExpr (Pratt Grammar) ────────────── *)
FaroExpr          ::= ImpliesExpr
ImpliesExpr       ::= OrExpr ("implies" ImpliesExpr)?
OrExpr            ::= AndExpr ("||" AndExpr)*
AndExpr           ::= CmpExpr ("&&" CmpExpr)*
CmpExpr           ::= AddExpr ( CmpOp AddExpr
                              | "in" ( "[" LitOrTagList "]" | RangeSpec ) )?
CmpOp             ::= "==" | "!=" | "<" | "<=" | ">" | ">="
AddExpr           ::= MulExpr (("+" | "-") MulExpr)*
MulExpr           ::= UnaryExpr ("*" UnaryExpr)*       (* static rule: >=1 operand INT_LIT *)
UnaryExpr         ::= ("!" | "-") UnaryExpr | PrimaryExpr

(* Single unified Ref + optional CallExpr; obligation.* has a dedicated primary since `obligation` is reserved *)
PrimaryExpr       ::= Literal
                    | "Some" "(" FaroExpr ")"
                    | "obligation" "." ("active" | "any_active") "(" Path ")"
                    | "{" RecordExprField ("," RecordExprField)* ","? "}"
                    | Ref ("(" AttrList? ")")?
                    | "(" FaroExpr ")"

RecordExprField   ::= Word ":" FaroExpr
Literal           ::= INT_LIT | DEC_LIT | STR_LIT | TAG_LIT | BoolLit | "None"

(* ── Shared Lists ─────────────────────────────────────────────────────── *)
BoolLit           ::= "true" | "false"
IdentList         ::= IDENT ("," IDENT)* ","?
PathList          ::= Path ("," Path)* ","?
TagList           ::= TAG_LIT ("," TAG_LIT)* ","?
LitOrTagList      ::= (TAG_LIT | SignedInt | STR_LIT) ("," (TAG_LIT | SignedInt | STR_LIT))* ","?
```

### 2.3 Parsing & Formatting Guarantees

- **Parser Class:** **LL(2) recursive-descent after left-factoring + Pratt (`FaroExpr`)**, with single-token `AT_IDENT` (`@uk`, `@tx_rw`), unified `Ref`, unified `TopEntry` loop (eliminating `Vis?` backtracking between header and items), non-nested `SimpleTarget` in `when` arms, and contextual dispatch on `OpKind`/`OpField`.
- **No chained comparisons:** `CmpExpr` is non-associative (`a < b < c` is a syntax error; write `a < b && b < c`).
- **Canonical Formatting (`faro fmt`):** Target width `100` columns; 2-space indent; `T?` over `Option<T>` (`Int(0..100)?` canonical; `05`/`06`'s infix `Int?(0..100)` is retired); space after schema `@` (`schema orders @ commerce_db`); canonical port clause order `fails` → `env` → `effects` → `atomic` → `idempotent`; canonical component header order `deps` → `async_deps` → `modifies`; strictly idempotent; formats any `MacroTail` uniformly without knowing library semantics.

### 2.4 Complete MCP `faro_what_if` Op-Line Grammar (`05` §4.5, §8)

Op-lines reuse the exact `.faro` sub-parsers with **contextual dispatch by `OpKind` / `OpField`** (so overlapping shapes such as `column` vs `counter` or `spec_fn` vs `port` are unambiguously selected by the preceding `OpKind`/`OpField`) and **zero JSON quote-escaping**:

```ebnf
OpLine       ::= "add" OpKind Ref ("like" Ref)? OpInlineBody(OpKind)?
               | "add" Path "!" Ref "(" AttrList? ")" ("{" MacroBodyItem* "}")?
               | "set" Ref ("=" | "+=" | "-=") OpValue(OpField)
               | "del" Ref

OpKind       ::= "datastore" | "assumption" | "schema" | "column" | "type"
               | "spec_fn" | "lock" | "obligation" | "invariant" | "source"
               | "component" | "machine" | "counter" | "transition"
               | "port" | "flow" | "step"

(* Selected deterministically by OpKind *)
OpInlineBody ::= ":"? TypeExpr ("=" Literal)? ColAttr*                     (* column *)
               | ":" STR_LIT                                               (* assumption *)
               | "=" TypeRhs                                               (* type *)
               | "(" ParamList? ")" "->" TypeExpr                          (* spec_fn *)
               | "(" AttrList ")"                                          (* datastore, lock, obligation, source *)
               | "by" "[" PathList "]" InvScope (":" FaroExpr | "=" PatternCall) (* invariant *)
               | ":" TypeExpr "=" SignedInt                                (* counter *)
               | TransitionRule                                            (* transition *)
               | PortDeclTail                                              (* port *)
               | StepDeclTail                                              (* step *)

(* Selected deterministically by OpField per the table below *)
OpValue      ::= RawRestOfLine               (* `.description` *)
               | Param                       (* `.in` += *)
               | TypeExpr                    (* `.out`, column type *)
               | "[" OutcomeSpecList? "]"    (* `.fails` = *)
               | OutcomeSpec                 (* `.fails` += / -= *)
               | "[" TagList? "]"            (* `.env` = *)
               | TAG_LIT                     (* `.env` += / -= *)
               | "{" OutcomeArm* "}"         (* `.on_fail`, `.on_env` *)
               | "{" VariantOblArms? "}"     (* `.creates_on_*`, `.discharges_on_*` *)
               | LockSpan ("," LockSpan)*    (* `.hold_locks` *)
               | StepTarget                  (* `.next` *)
               | EffectList                  (* `.effects` *)
               | AtomicSpec                  (* `.atomic` *)
               | AttrList                    (* `.retry` *)
               | PathList                    (* `.enforces`, `.assumes`, `.creates_on_ok`, etc. *)
               | AttrVal                     (* exprs, ranges, lists, wildcard sets, scalar attrs *)
```

#### Canonical Op-Field Dispatch Table (`set <Target>.<OpField> (=|+=|-=) <OpValue>`)

Because `set` parses ONE `Ref` and splits the final `.Word` as `OpField` (keyword-free!), every editable field maps deterministically to its exact `OpValue` production:

| Target Kind | Editable `OpField` | Allowed Ops | `OpValue` Production |
| :--- | :--- | :---: | :--- |
| Any item / port / step | `description` | `=` | `RawRestOfLine` (unquoted single-line text; zero escaping) |
| `port` | `in` | `+=`, `-=` | `Param` (for `+=`) / `Word` (for `-=`) |
| `port` | `out` | `=` | `TypeExpr` |
| `port` | `fails` | `=`, `+=`, `-=` | `[OutcomeSpecList]` (`=`) / `OutcomeSpec` (`+=`, `-=`) |
| `port` | `env` | `=`, `+=`, `-=` | `[TagList]` (`=`) / `TAG_LIT` (`+=`, `-=`) |
| `port` | `effects` / `atomic` | `=`, `+=`, `-=` | `EffectList` / `AtomicSpec` |
| `port` | `requires`, `ok_when`, `ensures_ok` | `=` | `FaroExpr` |
| `port` | `assumes`, `creates_on_ok`, `discharges_on_ok`, `discharges_if_active_on_ok` | `=`, `+=`, `-=` | `PathList` / `WildcardSet` / `Path` |
| `port` | `creates_on_fail`, `creates_on_env`, `discharges_on_fail` | `=`, `+=`, `-=` | `"{" VariantOblArms? "}"` |
| `step` | `invokes` / `next` / `retry` | `=` | `Ref` / `StepTarget` / `AttrList` |
| `step` | `in_map.<param>` | `=` | `FaroExpr` |
| `step` | `on_fail`, `on_env` | `=`, `+=`, `-=` | `"{" OutcomeArm* "}"` |
| `flow` | `hold_locks` | `=`, `+=`, `-=` | `LockSpan ("," LockSpan)*` |
| `flow` | `enforces`, `assumes`, `max_actors` | `=`, `+=`, `-=` | `PathList` / `WildcardSet` / `INT_LIT` |
| `schema` / `column` | `<col>` | `=` | `TypeExpr` |
| `machine` | `instances`, `initial`, `absent` | `=` | `INT_LIT` / `TAG_LIT` |
| `MacroDecl` / `source` | `<declared_param>` | `=` | Matches library/source signature (§2.5, §6.2) |

- **Namespace context:** `faro_what_if` accepts optional `"ns": "App::Commerce::Checkout"` for unqualified IDs.
- **Migration note for `05` §4.5/§7:** `.faro` v0.1 uses **flat namespace-relative IDs** (`checkout_flow`, `order_row`, `payment.refundPayment`) rather than `05`'s preliminary `flow.`/`lock.`/`inv.`/`comp.` prefixes, plus `TAG_LIT` variants (`'IdpUnavailable'`) and `hold_locks order_row from r2 to r5`. `05`'s example payloads should be migrated to this table during v0.1 implementation.
- **Pattern ownership:** Targeting a synthesized child of a `MacroDecl` (e.g., `Events::RawTelemetry::Lifecycle`) returns `E_PATTERN_OWNED { callsite, args[] }`; agents edit the callsite directly (`set Events::RawTelemetry.max_attempts = 5`).

### 2.5 Normative `AttrList` Schema Table (Core Kernel Constructs)

No Core Kernel construct accepts arbitrary untyped attributes. Unknown keys or wrong value kinds fail at `E0` (`E_UNKNOWN_ATTR`, `E_ATTR_TYPE`):

| Construct | Key | Value Kind | Req? | Default / Wiring Rule |
| :--- | :--- | :--- | :---: | :--- |
| `datastore : relational` | `isolation` | `read_committed \| repeatable_read \| snapshot(assumes: Path) \| serializable(assumes: Path)` | Yes | `snapshot`/`serializable` wire `A_*` (`B5`). |
| `datastore : relational` | `commit_outcome` | `unknown_on_err \| known_rollback(assumes: Path)` | No | **`unknown_on_err`** (`03` Dec. 2). `known_rollback` wires `A_*`. |
| `datastore : kv` | `consistency` | `strong(assumes: Path) \| eventual` | Yes | `strong` wires `A_*` (`B5`). |
| `datastore : kv` | `commit_outcome` | `unknown_on_err \| known_rollback(assumes: Path)` | No | **`unknown_on_err`**. |
| `schema` | `owner` | `Path` (component) | L3 | Single-writer ownership (`E0`). |
| `schema` | `partition` | `Word \| global` | L3 | `G10` partition key. |
| `lock` | `partition` | `Word \| global` | Yes | `G10`. |
| `lock` | `reentrant` | `Bool` | No | **`false`** (`G11`; self-reacquire is `E_SELF_DEADLOCK`). |
| `lock` | `rank` | `INT_LIT` | Yes | Total lock acquisition order (`E_LOCK_ORDER_CYCLE`). |
| `obligation` | `scope` | `actor_local \| partition` | Yes | `actor_local` checked at `terminal_exit`; `partition` at `quiescence`. |
| `obligation` | `cleanup_via` | `MemberRef` | No | **Normative** (`B9`): escalating without trying it fails `E_UNATTEMPTED_CLEANUP`. |
| `obligation` | `terminal_allowed_on_err` | `Bool` | No | **`false`**. |
| `machine` | `partition` | `Word \| global` | Yes | `G10`. |
| `machine` | `stored_in` | `MemberRef` | Cond | Required for SQL-backed machines; mutually exclusive with `states`. |
| `machine` | `states` | `[TAG_LIT, ...]` | Cond | Required when `stored_in` is absent (`F-7`). |
| `machine` | `absent` | `TAG_LIT` | Cond | Required with `stored_in` (state when row does not exist). |
| `machine` | `initial` | `TAG_LIT` | Yes | Initial state per instance. |
| `machine` | `instances` | `INT_LIT` (`1..4`) | No | **`1`** (bounded symbolic bag size $N$ per partition, `B3`). |
| `idempotent` | `key` | `[Word, ...]` | Yes | Deduplication key params. |
| `idempotent` | `assumes` | `[Path, ...]` | Cond | Required when port has `external(...)` (`M1`). |
| `retry` | `env` | `[TAG_LIT, ...]` | Yes | Retried `env` variants. |
| `retry` | `max_attempts` | `INT_LIT` (`1..16`) | Yes | **Total** attempts (1 initial + `max_attempts - 1` retries, `B10`). |
| `concurrency` | `partition_key` | `Word \| global` | Yes | `G10`. |
| `concurrency` | `conflicts` | `[Path, ...]` | No | `[]` (concurrent flows sharing this partition). |
| `concurrency` | `max_actors` | `INT_LIT` (`1..4`) | Yes | Bounded actor count $k$. |
| `concurrency` | `crash_model` | `none(assumes: Path) \| crash_between_steps` | No | **`crash_between_steps`** unless wired to `A_*` (`B5`). |
| `concurrency` | `liveness` | `fair(assumes: Path) \| unfair` | No | **`unfair`** unless wired to `A_fairness` (`G11`, `B5`). |
| `concurrency` | `assumes` | `[Path, ...] \| WildcardSet` | Yes | Active assumption set for this flow (`*` = current namespace only). |
| `source` | `invokes` | `MemberRef` | Yes | Entry port / flow triggered by the external environment (`D1`). |
| `source` | `partition` | `Word \| global` | Yes | `G10`. |
| `source` | `max_events` | `INT_LIT` (`1..4`) | Yes | Bounded symbolic event bag size $N$. |
| `source` | `max_duplicates` | `INT_LIT` (`0..4`) | No | **`0`** (extra duplicate deliveries/replays per event). |
| `source` | `ordering` | `unordered \| fifo(assumes: Path)` | No | **`unordered`** (`fifo` dispatches lowest seq index & wires `A_*`). |
| `source` | `recurring` | `Bool` | No | **`false`** (`true` allows repeated periodic/consumer triggers). |
| `source` | `assumes` | `[Path, ...]` | Yes | Mandatory `M1` environment assumptions. |

---

## 3. Root Catalog, Multi-File Modules, Namespaces & Visibility

### 3.1 Root Catalog (`faro.toml`) & File Mapping

```toml
[catalog]
name = "faro-reference-system"
faro = "0.1"
root = ".faro"

[libs]
std = "0.1"
```

- **Deterministic Load Order:** `faro` locates `faro.toml` upward from `cwd` and loads all `**/*.faro` under `catalog.root` in lexicographic path order.
- **One File = One Namespace:**
  - Leaf `App::Security::Authentication::OAuth` → `.faro/app/security/authentication/oauth.faro`.
  - Parent/facade `App::Security::Authentication` → `.faro/app/security/authentication/mod.faro` (or `authentication.faro`).
  - Path mismatch → `E_NAMESPACE_PATH_MISMATCH`; two files declaring the same namespace → **`E_DUPLICATE_NAMESPACE`**.
  - **Implicit Parent Namespaces:** Intermediate segments without a `.faro` file (e.g., `App::Security` having children without `security/mod.faro`) exist as **virtual visual grouping containers** (no items, no re-exports); `pub(parent)` and `pub(in App::Security)` resolve against the namespace hierarchy cleanly.
- **Single Flat Value Namespace Per Scope (`C2`):** All top-level items in a file (`datastore`, `assumption`, `schema`, `type`, `spec fn`, `lock`, `obligation`, `invariant`, `component`, `flow`, `source`, `MacroDecl`) AND imported bindings share **one symbol table**. Duplicate names (e.g., declaring both `component checkout` and `flow checkout`) fail immediately with **`E_DUPLICATE_NAME`**.
- **Import Binding Semantics (`C4`):**
  - `import App::Security::Authentication` binds the **final segment** (`Authentication`) as a namespace alias in the current file (conflicts raise `E_DUPLICATE_NAME`; disambiguate with `as Auth`).
  - `pub import App::Security::Authentication as Auth` re-exports the namespace alias `Auth` (subject to `E_VISIBILITY_WIDEN`).
  - `pub import App::Security::Authentication::OAuth::{oauth_service, VerifiedActor}` selectively re-exports `pub` items as part of this namespace's public boundary.
- **Visual Nesting & Target-Code Mapping (`G7`):** Each `::` segment renders as a collapsible visual group (`App` ⊃ `Security` ⊃ `Authentication` ⊃ `OAuth`) and maps idiomatically to target modules (Rust `app::security::authentication::oauth`, C# `App.Security.Authentication.OAuth`, Go `internal/app/security/authentication/oauth`, TS `src/app/security/authentication/oauth/`, Python `app/security/authentication/oauth.py`) without putting any target path inside `.faro`.

### 3.2 Visibility & Encapsulation Rules (`E0`)

Default visibility for every top-level declaration is **`internal`** (**file-only** — visible ONLY inside the declaring `.faro` file, NOT to child namespaces; this differs intentionally from Rust's private-visible-to-children rule so parent facades never leak internal keys to descendants!).

| Modifier | Scope | Use Case |
| :--- | :--- | :--- |
| *(omitted)* / `internal` | Declaring file only | Signing keys, private tables, helper ports, local assumptions |
| `pub(parent)` | Immediate parent namespace and all its descendants (`pub(in <parent>)`) | `App::Security::Tokens` exposing `token_store` to `App::Security::Authentication::OAuth` while blocking `App::Commerce` |
| `pub(in A::B)` | Namespace `A::B` and all descendants of `A::B` (`A::B` must be an ancestor) | Subtree-scoped security/domain internals |
| `pub` | Entire catalog; constitutes the namespace's public black-box boundary | Public ports, DTOs, `opaque` IDs, exported assumptions, topics |

1. **No Visibility Widening (`E_VISIBILITY_WIDEN`):** `pub import` may re-export only items whose visibility is `>=` the re-export modifier.
2. **Public Contract Surface vs. Encapsulated Effects:**
   - A port's **contract surface** (params, return type, `fails`, `env`, `requires`, `ok_when`, `ensures_ok`, obligations, `assumes`) MUST reference only items with visibility `>=` the port's visibility (`E_PRIVATE_IN_PUBLIC_SIGNATURE`). Use `pub type UserId = opaque` or `pub type FamilyId = opaque` to expose cross-domain IDs without exposing `internal` schemas!
   - A port's **encapsulated implementation effects** (`effects [reads(...), writes(...), acquires(...), releases(...)]`, `atomic db_txn(...)`, `modifies [...]`) MAY reference narrower `internal`/`pub(in ...)` items; at the public boundary (`faro_slice(view: "boundary")`) they project opaquely (e.g., `writes(opaque:App::Security::Tokens)`), preserving `G1`.
3. **Single Source of Truth:** There is no separate `exports {}` block; a namespace's public boundary is exactly its `pub` declarations and `pub import` re-exports.

### 3.3 Cross-File Assume–Guarantee Rules (`C3`) & Four Cycle Classes (`C4`, `C5`)

- **Modular Composition (`G1`):** Each namespace verifies internally; cross-namespace callers verify against the callee's **public boundary contract only** (`E_CONTRACT_MISMATCH` if `Guarantees(caller) ⇏ Requires(callee)`).
- **Three Mandatory Boundary Soundness Rules (`C3`):**
  1. **Trusted Contracts Ledger (`trusted_contracts[]`):** Any `pub` port whose `ensures_ok`, `ok_when`, or `fails ['X' when ...]` is **not** backed by a verified witnessing `flow` in its defining namespace is an unverified boundary trust anchor. Every verdict depending on it MUST list it in `trusted_contracts[]` (preventing silent `M1` bypass across boundaries!).
  2. **Split Cross-Namespace Partition Obligations:** A `scope: partition` obligation crossing namespaces (e.g., published in `Ingestion`, acked in `Workers`) decomposes cleanly at the boundary: the **producer namespace** discharges its publish-handoff obligation upon durable publish (wired to `A_broker_durable`, placing a slot in `'Queued'`), while the **consumer namespace** proves delivery conservation (`'Delivering' => 'Acked' | 'DeadLettered'`). The catalog-level check flags published topics with no consumer `source` (`W_ORPHAN_TOPIC`).
  3. **Async Payload Soundness:** A consumer `source` / flow may assume incoming payloads satisfy `PayloadType` invariants **only because** the catalog composition pass verifies that **every** `publish` callsite across all namespaces satisfies `PayloadType`'s types and refinements.
- **Explicit Imported Assumptions (`M1`):** Wildcard `assumes: *` expands **strictly to the current namespace's assumptions**. Any `pub` assumption required by an imported port must be listed explicitly (`assumes: * + [Auth::A_clock_skew_bounded]`), else `E_UNDECLARED_IMPORTED_ASSUMPTION`.
- **Four Cycle Diagnostics:**
  1. **`E_NAMESPACE_IMPORT_CYCLE` (L0 Module DAG):** `import` edges across files must be acyclic. When a synchronous cross-file component cycle also triggers `E_NAMESPACE_IMPORT_CYCLE`, `E0`/`E1` reports **both** the namespace cycle and the underlying component witness path (`C4`).
  2. **`E_COMPONENT_CYCLE` (L0 Architecture Graph):** `E1` derives directed edges from `deps`, synchronous step invocations, AND async `publish` / `source(invokes: ...)` / `consume` links (`C5`). Any cycle fails `E_COMPONENT_CYCLE` unless the closing async feedback consumer explicitly declares `async_deps [Events::BackpressureSignal]`.
  3. **`E_SCHEMA_FK_CYCLE` & `E_CROSS_DATASTORE_FK` (L1 Schema):** Non-null non-deferrable `@fk` cycles fail; `@fk` crossing different `datastore`s fails immediately.
  4. **`E_LOCK_ORDER_CYCLE` & `E_UNBOUNDED_FLOW_CYCLE` (L3):** Conflicting lock ranks/orders and unbounded flow loops fail at `E1`/`E3`.

---

## 4. Type System, Black-Box Algorithms & `FaroExpr`

### 4.1 Language-Neutral Type Vocabulary (`G2`)

| `.faro` Type | Mathematical Semantics | `QF_UF_DT_LIA` Encoding | Notes |
| :--- | :--- | :--- | :--- |
| `Unit` | Singleton `()` | 1-element sort | Void return type (`ack`, `revokeFamily`). |
| `Bool` | `{false, true}` | `Bool` | — |
| `Int` / `Int(lo..hi)` | Unbounded $\mathbb{Z}$ + closed interval $[lo, hi]$ | `Int` + linear bounds | Fit-checked against host `repr` in Phase 2. |
| `Decimal(p, s, rounding: r)` | Exact $\mathbb{Z} \cdot 10^{-s}$, max $p$ digits, `half_even\|half_up\|trunc` | Scaled `Int` | Zero IEEE-754 floats (`G2`). |
| `Text(lo..hi, bytes\|codepoints)` | String with explicit length unit | Length `Int` + UF sort | Eliminates UTF-8 vs UTF-16 vs codepoints drift (`G2`). |
| `Bytes(lo..hi)` | Octet sequence of length $[lo, hi]$ | Length `Int` + UF sort | Tokens, hashes, binary payloads. |
| `Instant(ms\|us)` | Timestamp at declared precision | `Int` | Ordering & differences only. |
| `Enum['A', 'B']` | Closed finite sum of `TAG_LIT` | Finite datatype | Exhaustiveness checked at `E0`/`E2`. |
| `T?` (`Option<T>`) | Tagged sum `Some(T) \| None` | Non-recursive 2-ctor DT | `T??` rejected (`E_NESTED_OPTION`). Canonical: `Int(0..100)?`. |
| `opaque` | Nominal identity (`pub type UserId = opaque`) | Uninterpreted sort (`==`/`!=`) | Cross-domain IDs without leaking `internal` schemas. |
| `distinct T` | Nominal wrapper (`distinct Text(32..512, bytes)`) | Distinct sort + `T` bounds | Prevents mixing unrelated IDs/tokens. |
| `Id<Path>` | Primary-key ID of visible `schema` | Uninterpreted sort | Requires `schema` visibility `>=` declaration site. |
| `Row<Path>` / `Pick<Path, [...]>` / `Path[c...]` | Exact schema column projection | Non-recursive SMT record | `...Path[c1, c2]` projects param types (`D1`). |
| `{ f1: T1, ... }` | Closed product record (no structural subtyping) | Non-recursive SMT record | Constructible inline in `FaroExpr` (`F-3`). |
| `List<T>(lo..hi)` / `Map<K, V>(lo..hi)` | Bounded collection (`hi` req at L2+) | Length `Int` only | Length predicates (`len(x)`); never enters `E3` state (`B4`). |

### 4.2 Black-Box Algorithmic Units (`port` + `spec fn`)

- **Adversarial Outcome Semantics (`B1`):** Any declared outcome in `{ok} ∪ fails ∪ env` of a black-box `port` is **nondeterministically enabled in every reachable state** unless restricted by an explicit permission guard (`ok_when: <FaroExpr>` or `fails ['X' when <FaroExpr>]`). Permission guards restrict *when* an outcome may fire (if multiple guards are simultaneously true, the adversary may choose any enabled outcome; if **no** outcome is enabled in a reachable state, `E2`/`E3` fails with **`E_NO_ENABLED_OUTCOME`**). A machine cannot silently manufacture invariants by omitting transitions (`E_PORT_NON_TOTAL`).
- **Purity & Time (`B8`):** `effects [pure]` asserts referential transparency ($x = y \implies f(x) = f(y)$ across the whole execution, encoded as deterministic `QF_UF`). Any time-dependent check (e.g., JWT expiry verification) MUST either accept an explicit `now: Instant(ms)` parameter (genuinely pure in `(token, now)`) OR declare `effects [nondet]` / `reads(...)` — never `effects [pure]` without `now`. `effects [nondet]` returns a fresh symbolic value per call.
- **External Fault Honesty (`B7`):** Any `port` with `external(S)` MUST declare non-empty `env ['...']`, OR explicitly write `env []` plus a wired `assumes: [A_...]` (otherwise **`E_EXTERNAL_WITHOUT_ENV`**).
- **Bodyless `spec fn` (`QF_UF_DT_LIA`):**
  ```faro
  pub spec fn s256_challenge(verifier: Text(43..128, bytes)) -> Text(43..128, bytes) {
    description "RFC 7636 S256: BASE64URL(SHA-256(verifier)). Bound to pure helper in Phase 2."
  }
  ```
  Declares a pure SMT `declare-fun` with zero body and zero `forall` axioms (congruence only → 100% decidable), usable strictly inside `requires`, `ok_when`, `ensures_ok`, `fails [... when ...]`, and `invariant`.

### 4.3 `FaroExpr` Semantics (`G3`, `G15`)

- **Pure & Total:** Explicit `div_floor`, `div_trunc`, `mod_euclid`; divisor intervals including `0` fail `E_POSSIBLE_DIV_BY_ZERO`. Multiplication `*` requires at least one compile-time `INT_LIT` operand (`E_NONLINEAR_ARITH`).
- **Flow-Sensitive Narrowing (`B1`):** `is_some(x)` narrows `T?` to `T` on the true branch; `unwrap_or(x, d)` yields `T`.
- **Single Post-State Authority (`G14`, `B9`):** `ensures_ok` constrains **data (`out.*`) only**; referencing `Machine.state` in `ensures_ok` fails **`E_STATE_IN_DATA_ENSURES`** (state transitions belong solely to `machine`).
- **Observable-Only Flow Guards (`G15`):** Flow `when` guards may read ONLY observable data (`req.*`, step bindings, `<step>.outcome`); reading `obligation.*`, `ghost counter`, or unexposed `Machine.state` fails **`E_UNOBSERVABLE_FLOW_GUARD`**.

---

## 5. Behavioral Core Kernel (`E3`/`E4`)

### 5.1 Formal `E3` State Vector vs. `E2` Data Abstraction (`B4`)

Every `.faro` program (after library expansion) compiles to **11 Core Kernel primitives** (`namespace`, `datastore`, `assumption`, `schema`/`type`, `lock`, `obligation`, `component`/`port`, `machine`, `source`, `invariant`, `flow`). The `E3`/`E4` finite state vector is strictly:
$$\Sigma = (\text{PC}_{\text{actors}},\; \text{EnumStates}_{\text{machines} \times \text{instances}},\; \text{BoundedCounters},\; \text{ObligationBits},\; \text{LockOwners},\; \text{SourceBagSlots})$$

- **Data fields** (`Int`, `Decimal`, `Text`, `Bytes`, `Instant`, `opaque`, `distinct`, `Record`, `List`, `Map`) **never enter $\Sigma$**.
- Data predicates (`requires`, `ok_when`, `fails [... when ...]`, `ensures_ok`, flow `when`) are over-approximated as nondeterministic branches in `E3`, and candidate counterexample traces are feasibility-checked in `E2` (`QF_UF_DT_LIA`) via CEGAR (`00` §5.4).

### 5.2 Core Kernel Semantics & Anti-Vacuity Rules

1. **Datastores (`B5`):** Only `relational(...)` and `kv(...)` (zero broker magic!). Default `commit_outcome` is **`unknown_on_err`** (`03` Decision 2), causing failed writes to split into ambiguous `[not_applied, applied]` outcomes unless `commit_outcome: known_rollback(assumes: A_...)` is explicitly wired.
2. **Wired Assumptions (`B5` — `W_ASSUMPTION_UNWIRED`):** Every declared `A_*` MUST attach to at least one semantic hook:
   - `commit_outcome: known_rollback(assumes: A)`
   - `isolation: snapshot|serializable(assumes: A)` / `consistency: strong(assumes: A)` (lifting splits `db_txn` reads/writes across interleaving points!)
   - `inhibited_under [A]` on `auto_env` transitions
   - `idempotent(key: [...], assumes: [A])` (lifting allows duplicate external effects on retry/redelivery)
   - `ordering: fifo(assumes: A)` on `source` (lifting allows arbitrary bag reordering)
   - `crash_model: none(assumes: A)` on `concurrency` (lifting injects `auto_env actor_crash` after every non-terminal step)
   - `liveness: fair(assumes: A)` on `concurrency` (wires `A_fairness` to bounded-retry completion)
   - `env []` + `assumes: [A]` on an `external(...)` port (`B7`, e.g., `A_wal`)
   Any unwired prose-only assumption raises **`W_ASSUMPTION_UNWIRED`** so `assume.rank` is never misleading.
3. **Machines, Total Outcomes & Strict Counter Bounds (`B1`, `B2`, `B9`):**
   - `machine` supports `stored_in: schema.col` (with `absent`) OR `states: ['S1', ...]` (for non-SQL entities, `F-7`), plus `instances: N` (default `1`, bounded bag of $N$ independent slots per partition, `B3`).
   - **Totality (`E_PORT_NON_TOTAL`):** Every port referencing a machine's entity MUST have transitions covering every `(reachable_state × allowed_outcome)`.
   - **No Silent Counter Clamping (`B2`):** Every `ghost counter c: Int(lo..hi) = init` is checked strictly; any `delta` leaving `[lo, hi]` fails with **`E_COUNTER_OVERFLOW`**. Guarding `auto_env` with `when counter < bound` to hide unbounded behavior is forbidden (`M1`) — environment cardinality bounds live on `source(max_events, max_duplicates)` and `concurrency(max_actors)` and appear verbatim in the verdict.
   - **Named Transitions (`A5`):** Optional `IDENT:` prefix on `TransitionRule` gives stable IDs for MCP patching.
4. **Locks & Obligations (`B9`, `G10`, `G11`):**
   - `lock` defaults to `reentrant: false` (`E_SELF_DEADLOCK`). `flow` supports `hold_locks lock_id from step_a to step_b`; holding any lock across an `external(...)` port fails **`E_LOCK_HELD_ACROSS_EXTERNAL_IO`**.
   - `obligation` (`actor_local` | `partition`) enforces linear conservation: creating an already-active `actor_local` obligation fails **`E_DOUBLE_CREATE`**; strict `discharges_on_ok` on an inactive obligation fails **`E_DISCHARGE_ABSENT`** (use `discharges_if_active_on_ok` when conditional); transforming an obligation with `cleanup_via: P` without attempting `P` on the path fails **`E_UNATTEMPTED_CLEANUP`**.
5. **Environment Sources (`source` — `D1`, `B3`):**
   - `source` is the **single general Core Kernel primitive** for environment-initiated invocations (message brokers, HTTP webhooks, cron schedulers, cache TTL reapers).
   - A `source` maintains a bounded symbolic bag of `max_events: N` instances (each allowed up to `max_duplicates: D` duplicate invocations), dispatches under `unordered` or `fifo(assumes: A)`, and when `recurring: true` respawns consumer actors after completion so retries/nacks/redeliveries are explored cleanly to quiescence.
   - Verdicts always emit exact bounds: `BOUNDED_OK(k=2, p=1, events<=2, dup<=2)`.
6. **Flows & Strict Three-Way Outcome Routing (`B6`, `B10`, `G4`, `G14`, `M2`, `M5`):**
   - `flow` is `exemplary` (design witness) or `normative` (code must refine).
   - `-> err('V')` requires `'V' ∈ entry.fails`; `-> env('E')` requires `'E' ∈ entry.env` (**`E_OUTCOME_KIND_MISMATCH`** otherwise).
   - `?fail['V']` requires `'V' ∈ callee.fails ∩ entry.fails`; `?env['E']` requires `'E' ∈ callee.env ∩ entry.env`.
   - `retry(env: ['E'], max_attempts: N)` bounds total attempts to $\le N$ (`B10`).
   - Every callee `fails` and `env` variant must be routed (`E_UNHANDLED_PORT_OUTCOME`); every `compensate` step must declare an explicit `-> StepTarget` (`E_IMPLICIT_COMPENSATION_FALLTHROUGH`); non-`Unit` step outputs require `x =` or `_ =` (`E_UNBOUND_STEP_OUTPUT`).

---

## 6. Library & Extensibility Architecture (Fixed Grammar, Closed Kernel)

### 6.1 Three Fixed Syntactic Hooks & Local-Only Attributes (`D4`)

Libraries never modify the lexer, parser, or `faro fmt`. They attach via three fixed hooks:

| Hook | Fixed Syntax | Scoping Rule |
| :--- | :--- | :--- |
| **1. Item Macro** | `[Vis] Path! Name(args) [{ body }]` | Expands into a **hygienic child scope** `Name::...` + component `Name` (`D3`). |
| **2. Declaration Attribute** | `@Path(args)` | **Local-only (`D4`):** may modify ONLY the single declaration it decorates (action-at-a-distance mutating a different machine, like legacy `@ledger_transition`, is forbidden!). |
| **3. RHS Template Call** | `= Path(args)` | Expands the body of a `machine`, `invariant`, or `compensate` section. |

### 6.2 Declared Library Signatures (`D2`) & Hygienic Expansion (`D3`)

Every library construct declares a static **`LibrarySignature`** inspected by `faro fmt`, LSP, visual canvas, and MCP op-line validation *without* running the expander:
```text
LibrarySignature {
  path: "std::bus::message",
  params: [
    { name: "delivery",     kind: Ident("at_least_once"|"at_most_once"), required: true },
    { name: "ordering",     kind: Ident("unordered"|"partition_fifo"),   required: true },
    { name: "max_attempts", kind: Int(1..16),                            required: !terminal },
    { name: "dlq",          kind: Ref,                                   required: !terminal },
    { name: "partition",    kind: Word,                                  required: true },
    { name: "terminal",     kind: Bool,                                  default: false },
    { name: "assumes",      kind: List<Ref>,                             required: true, no_default: true },
  ],
  body_fields: [
    { name: "description",  kind: Str,  required: false },
    { name: "payload",      kind: Type, required: true },
    { name: "guard",        kind: Expr, required: false },
  ]
}
```
- **Hygienic Child Naming (`D3`):** Expanding `pub message! OrderEvents(...)` never pollutes the enclosing namespace with `OrderEventsPayload` or `OrderEventsLifecycle`. It emits strictly scoped child symbols:
  - `OrderEvents::Payload` (type)
  - `OrderEvents::Pending` & `OrderEvents::DeadLettered` (obligations)
  - `OrderEvents::Lifecycle` (bounded bag `machine` with `instances: 2`)
  - `OrderEvents::Dispatch` (`source`)
  - `OrderEvents.publish`, `OrderEvents.consume`, `OrderEvents.ack`, `OrderEvents.nack`, `OrderEvents.dead_letter` (ports on `component OrderEvents`)
- **Provenance (`OriginSpan`):** Every synthesized Core Kernel node carries `{ callsite: FileSpan, arg_span: Option<FileSpan>, library_rule: &'static str }`, mapping counterexamples directly back to the user's callsite argument AND showing the expanded Core Kernel transition inline.

### 6.3 Post-Expansion Validator (`M1`–`M6`)

The Core Kernel runs a mandatory post-expansion validator on every library's output:
- **`M1` (Zero Implicit Assumptions):** Every emitted `A_*` must appear verbatim in an explicit caller argument (`E_LIB_HIDDEN_ASSUMPTION`) and wire to a real semantic hook (`W_ASSUMPTION_UNWIRED`).
- **`M2` (Explicit Fault Visibility):** No swallowed `fails`/`env` variants.
- **`M3` (Explicit Routing, Checked Conservation):** Never auto-guesses business compensation chains.
- **`M4` (One-Way Authority):** Never derives normative contracts from exemplary flows.
- **`M5` (Explicit Compensation Terminators):** No implicit compensation fallthrough.
- **`M6` (Bounded Finite-State Core Target):** Output must use only the 11 Core Kernel primitives (finite bags + `source`, zero unbounded queues) and carry explicit verdict caveats.

### 6.4 Proving Kernel Closure Across Four Distinct Libraries (`D1`, `B3`)

Because `source` + `machine(instances: N)` + `obligation` + `port` live in the Core Kernel, **four completely different domain libraries lower onto the exact same kernel with zero compiler special cases**:

1. **`std::bus::message!`** → `OrderEvents::Lifecycle` (`machine(partition, states: ['Idle','Queued','Delivering','Acked','DeadLettered'], instances: 2)` with `delivery_attempts: Int(0..max_attempts)` where initial dispatch sets `1`, `nack` allowed when `delivery_attempts < max_attempts`, `nack#'MaxRetriesExhausted'` at `max_attempts`, `publish` handles producer retry from `'Queued'`, `consume` requires `'Delivering'`) + `OrderEvents::Dispatch` (`source(invokes: ..., max_events: 2, max_duplicates: 1 [if at_least_once], ordering: ..., recurring: true, assumes: [...])`) + split publish/consume obligations (`C3(b)`) + `compensation port dead_letter`. *(Single authority for `delivery` — no `stream` datastore! `C5`)*
2. **`std::http::webhook!`** → `Webhook::Lifecycle` (`instances: 2`, states `['Pending','Received','Processed']`) + `source(invokes: handler, max_events: 2, max_duplicates: 1, ordering: unordered, recurring: true, assumes: [...])` + `idempotent` obligation check.
3. **`std::cron::schedule!`** → `Job::Lease` (`machine` with lease expiry `auto_env`) + `source(invokes: job_port, max_events: 2, max_duplicates: 0, recurring: true, assumes: [A_scheduler_liveness, ...])`.
4. **`std::cache::ttl_cache!`** → `kv` datastore + `Cache::Lifecycle` (`['Cold','Fresh','Stale']` with `auto_env ttl_expired` and explicit `reads` stale-value branch) + optional refresh `source`.

### 6.5 Honest Implementation Scope (`D5`)

- **`v0.1`:** Ships **closed, versioned built-in Rust expanders** (`std::patterns`, `std::props`, `std::bus`, `std::http`, `std::cron`) implementing `FaroLib` in `faro_core::libs`, validated by `M1`–`M6`.
- **`v0.3+`:** User/third-party declarative `.farolib` templates or fuel-metered Wasm plugins (`faro-lib-abi`), gated on proving Core Kernel closure across ≥3 built-in production libraries first.

---

## 7. Progressive Formalism Walkthrough (`L0` → `L3`, Strictly Additive)

The same file `.faro/app/commerce/pricing.faro` deepens **strictly additively** — zero rewrites of prior levels (`B11`):

### Level 0 — Topology, Visibility & Intent (`CHECKED(L0)`)
```faro
namespace App::Commerce::Pricing
description "Pure cart pricing and discount computation."

pub component pricing {
  description "Computes capped customer discounts and final cart totals."
  pub port priceCart(subtotal_cents, discount_pct)
}
```
*Verdict:* `CHECKED(L0: topology, visibility, acyclic)` · *Unchecked:* `L1 types, L2 ranges/contracts, L3 concurrency`.

### Level 1 — Neutral Types & Nullability (`B1` null-leak check)
```faro
namespace App::Commerce::Pricing
description "Pure cart pricing and discount computation."

pub type PricedCart = { total_cents: Int }

pub component pricing {
  description "Computes capped customer discounts and final cart totals."
  pub port priceCart(subtotal_cents: Int, discount_pct: Int?) -> PricedCart
}
```
*Now catches:* passing `discount_pct: Int?` directly to a non-null `Int` consumer without `unwrap_or` or `is_some` (`B1`).

### Level 2 — Ranges, Guarded Failure Variants & Pure Contracts (`B2`/`B3` SMT unsat cores)
```faro
namespace App::Commerce::Pricing
description "Pure cart pricing and discount computation."

pub type PricedCart = { total_cents: Int(1..10_000_000) }

pub component pricing {
  description "Computes capped customer discounts and final cart totals."
  pub port priceCart(
    subtotal_cents: Int(0..10_000_000),
    discount_pct: Int(0..50)?
  ) -> PricedCart
    fails ['EmptyCart' when in.subtotal_cents == 0, 'ZeroAmountCart' when in.subtotal_cents == 0]
    effects [pure]
  {
    ok_when: in.subtotal_cents >= 1
    requires: in.subtotal_cents >= 0 && unwrap_or(in.discount_pct, 0) in 0..50
    ensures_ok: out.total_cents >= 1 && out.total_cents <= in.subtotal_cents
  }
}
```
*Additive upgrade:* `discount_pct` stays nullable (`Int(0..50)?`) with `unwrap_or`! Because `ok_when` / `fails [... when ...]` partition outcomes (`B1`), deleting `'EmptyCart' when in.subtotal_cents == 0` immediately causes `E2` to flag `subtotal_cents == 0` violating `out.total_cents >= 1` (`B2`/`B3`) with a minimal unsat core + checked repair!

### Level 3 — State Machines, Locks, Obligations, Sources & Concurrency (`B4`/`B5`/`B6`)
Importing `App::Commerce::Pricing` from `App::Commerce::Checkout` and adding `datastore`, wired `assumptions`, `lock`, `obligation`, `machine`, `source`, `invariant`, and `flow` activates `E3`/`E4` — while `pricing.faro` remains untouched!

---

## 8. Diagnostic Code Summary

| Code | Layer | Trigger |
| :--- | :---: | :--- |
| `E_NAMESPACE_PATH_MISMATCH` / `E_DUPLICATE_NAMESPACE` | E0 | File path mismatches `namespace`, or duplicate namespace declaration |
| `E_NAMESPACE_IMPORT_CYCLE` | E0 | Cyclic `import` between files (reports component witness too if sync cycle) |
| `E_DUPLICATE_NAME` | E0 | Name collision in a file's single flat value namespace (`C2`) |
| `E_VISIBILITY_VIOLATION` / `E_VISIBILITY_WIDEN` | E0 | Access outside scope, or `pub import` widening visibility |
| `E_PRIVATE_IN_PUBLIC_SIGNATURE` | E0 | `pub` port contract surface exposes narrower `internal`/`pub(in ...)` item |
| `E_UNKNOWN_ATTR` / `E_ATTR_TYPE` | E0 | Undeclared attribute key or wrong value kind (§2.5, §6.2) |
| `E_UNDECLARED_IMPORTED_ASSUMPTION` | E0 | Caller omits `pub` assumption required by imported port (`M1`) |
| `E_EXTERNAL_WITHOUT_ENV` | E0 | `external(...)` port lacks `env ['...']` and lacks wired `env []` + `assumes` (`B7`) |
| `W_ASSUMPTION_UNWIRED` / `W_ORPHAN_TOPIC` | E0 | Prose-only assumption not wired to any hook (`B5`), or topic without `source` |
| `E_UNBOUND_STEP_OUTPUT` | E0 | Non-`Unit` step output dropped without `x =` or `_ =` |
| `E_COMPONENT_CYCLE` | E1 | Sync or unannotated async component/topic cycle (opt-in via `async_deps`, `C5`) |
| `E_SCHEMA_FK_CYCLE` / `E_CROSS_DATASTORE_FK` | E1 | Non-null non-deferrable FK cycle, or `@fk` across different datastores |
| `E_NESTED_OPTION` / `E_NULLABILITY_LEAK` | E2 | `T??`, or `T?` passed to `T` without narrowing (`B1`) |
| `E_NONLINEAR_ARITH` / `E_POSSIBLE_DIV_BY_ZERO` | E2 | `x * y` with two non-constants, or divisor interval includes `0` (`G3`) |
| `E_STATE_IN_DATA_ENSURES` | E2 | `ensures_ok` asserts `Machine.state` (single post-state authority, `G14`) |
| `E_CONTRACT_MISMATCH` | E2 | `Guarantees(caller) ⇏ Requires(callee)` across ports or namespaces |
| `E_PORT_NON_TOTAL` / `E_NO_ENABLED_OUTCOME` | E3 | Machine omits transition for reachable `(state, enabled_outcome)`, or no port outcome guard is enabled (`B1`, `B9`) |
| `E_COUNTER_OVERFLOW` | E3 | Transition `delta` leaves `ghost counter` declared `Int(lo..hi)` range (`B2`) |
| `E_OUTCOME_KIND_MISMATCH` | E3 | `err('X')` targets an `env` variant or `env('X')` targets a `fails` variant (`B6`, `G4`) |
| `E_UNHANDLED_PORT_OUTCOME` | E3 | Flow omits routing for a callee's `fails` or `env` variant (`M2`) |
| `E_IMPLICIT_COMPENSATION_FALLTHROUGH` | E3 | `compensate` step lacks explicit `-> StepTarget` (`M5`) |
| `E_UNOBSERVABLE_FLOW_GUARD` | E3 | Flow `when` reads ghost counter, obligation, or unexposed state (`G15`) |
| `E_SELF_DEADLOCK` / `E_LOCK_ORDER_CYCLE` | E3 | Non-reentrant self-reacquire or conflicting lock order (`B4`, `G11`) |
| `E_LOCK_HELD_ACROSS_EXTERNAL_IO` | E3 | `hold_locks` spans a step invoking an `external(...)` port (`B9`) |
| `E_UNBOUNDED_FLOW_CYCLE` | E3 | Flow loop without finite `retry(max_attempts: N)` bound (`B10`) |
| `E_DOUBLE_CREATE` / `E_DISCHARGE_ABSENT` | E3 | Creating active `actor_local` obligation, or strict discharge when inactive (`B9`) |
| `E_UNATTEMPTED_CLEANUP` / `E_OBLIGATION_LEAK` | E3/E4 | Escalating without trying `cleanup_via` (`B9`), or active obligation at exit/quiescence (`B6`) |
| `E_LIB_HIDDEN_ASSUMPTION` / `E_PATTERN_OWNED` | Expander | Library injects undeclared `A_*` (`M1`), or MCP op targets expanded child |
| `E_EFFECT_CONFLICT` / `E_DETERMINISTIC_ESCALATION` | E0 / E3 | Contradictory `pure` + `external(...)` effects (`V5`), or escalating a deterministic `fails` arm |
| `W_VACUOUS_INVARIANT` | Vacuity | Enforced invariant is unbroken by every automatic mutation of guards, permissions, locks, obligations, and assumptions |

---

## 9. v0.1 Frozen Amendments (Locked Pre-Implementation Rules)

The following rules from [`03-language-review-and-prototype-plan.md`](./03-language-review-and-prototype-plan.md) (§1.5, §2) and pre-implementation alignment are **normative for v0.1** and supersede any looser wording above:

1. **Derived Port Permissions + Vacuity Gate (Decision 1 / `V1`):** Port outcomes are adversarial, restricted by (a) explicit `ok_when` / `fails ['X' when p]` permission guards (which may read the entity's Σ machine state and ghost counters exactly, while data predicates are over-approximated, `V2`), and (b) implicit restrictions derived from missing machine transitions. Every derived restriction is emitted in `trusted_contracts[]` and automatically mutated by `W_VACUOUS_INVARIANT`. `E_PORT_NON_TOTAL` fires when an *explicit* guard permits an outcome that lacks a machine transition.
2. **Lock Span Exit Semantics (`V3`):** A `hold_locks <Lock> from <s_from> to <s_to>` span is automatically released when control leaves the `[s_from..s_to]` region via *any* outgoing edge (normal, `on_fail`, or `on_env`).
3. **Source-to-Bag Binding (`V4`):** A `source` serving a bounded bag machine binds explicitly via `slots: <Machine>, dispatch: <Port>`. Dispatch atomically fires the slot transition and spawns the consumer actor with `req` bound to the slot payload; duplicates originate solely from `max_duplicates`.
4. **Effect Hygiene, Per-Instance Counters & Clause Deletion (`V5`–`V8`):** Combining `pure` with `external(...)` raises `E_EFFECT_CONFLICT`; ghost counters on `machine(instances: N)` are per instance; `del <Target>.<OpField>` deletes clauses (e.g., `del refresh_session_flow.hold_locks`) via the §2.4 dispatch table; namespace path segments and item names share a single namespace (`E_DUPLICATE_NAME`).
5. **Escalation Policy:** Escalation (`compensation_only` outbox) is permitted only after ambiguous `env` outcomes or failed compensation cleanup—never directly on deterministic `fails` (`E_DETERMINISTIC_ESCALATION`). Every L3 verdict reports `escalation_share`.
6. **Ghost Counters in Normative Invariants:** Invariants reading a `ghost counter` without a declared observable derivation (`derived_from`) remain verifiable in Phase 1 and are automatically tagged `design_only` in the verdict header for Phase-2 honesty.
7. **SMT Solver Boundary (`E2a` / `E2b`):** `E2a` (nullability, integer intervals, callsite contract checks) is pure Rust with zero external dependencies. `E2b` (deep dead-path / realizability queries) runs behind a `Solver` trait over an optional `z3 -in` subprocess and emits `UNKNOWN(no_solver)` when `z3` is unavailable.

