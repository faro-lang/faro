# Faro — Implementation roadmap

| | |
|---|---|
| **Updated** | 2026-12-22 · roadmap revision 1.5 |
| **Current** | M0–[M9](milestones/m9.md) complete. [M10](milestones/m10.md) M10a and M10b complete with pinned Git inputs. [M10b.1](../plans/m10b.1-implementation.review.md) completed PostgreSQL DDL separation. [M10b.2](../plans/m10b.2-implementation.review.md) corrected PostgreSQL defaults and long identifiers. [M10c](../plans/m10c-implementation.review.md) verified private operational evidence. [M10d](../plans/m10d-implementation.review.md) verified staged actors, transactions and waits. [M10e](../plans/m10e-implementation.review.md) verified staged Effects, retries, sources and faults. [M10f planning](../plans/m10-standard-library-migration.review.md#m10f-readiness-verification) passed independent review. M10f stopped on prior-step outcome validation. The isolated trial failed its safety checkpoint. The [Reference history correction](../plans/m10f-reference-history-correction.plan.md) passed [independent readiness](../plans/m10f-reference-history-correction.review.md#independent-readiness-verification) and stopped on a confirmed data binding error. The [operational binding correction](../plans/m10f-operational-binding-correction.plan.md) passed [independent readiness](../plans/m10f-operational-binding-correction.review.md#independent-readiness-verification) and [cleared implementation review](../plans/m10f-operational-binding-correction-implementation.review.md#final-independent-verification). The [Reference reconciliation](../plans/m10f-reference-history-correction.review.md#reconciliation-readiness) passed independent readiness. The [Reference implementation](../plans/m10f-reference-history-correction-implementation.review.md) is integrated. [A1 independent readiness](../plans/m10f-prior-outcome-validator.review.md#a1-independent-readiness) passed for a fresh isolated trial subject to separate authorization. [A1 integration](../plans/m10f-prior-outcome-validator-implementation.review.md) followed trial 03. [M10f](../plans/m10f-implementation.review.md#independent-verification) verified staged disclosure, lifts and replay. M10g requires separate authorization and per-site author review. No catalog migration or activation has begun. See the [locked v0.3 specification](../lang/04-faro-v0.3-syntax-spec.md) and [M8e review](milestones/m8.md#m8e-review-evidence). [Progress and handoff](progress.md) |
| **Baseline** | [v0.2 language specification](../lang/03-faro-v0.2-syntax-spec.md) · [repository rules](../../AGENTS.md) · [history](#changelog) |

## M8–M20 roadmap

The next three phases answer different questions. Can authors share policies without losing sight of their effective settings? Can Faro model technology-specific behavior while keeping proofs reproducible? Can it find faults that teams miss in real systems?

Release numbers are candidate boundaries. Sizes (M, L, XL) indicate relative effort. Plan one milestone at a time using the [milestone format](milestones/README.md). See the [reviewed M10 implementation plan](../plans/m10-standard-library-migration.plan.md). M11–M20 remain high level. The [definition of done](#2-definition-of-done-every-milestone) continues to apply to implementation work.

### Design references

Use the [decision index](../architecture/decisions/README.md) for accepted choices, rejected alternatives and supersession. The guides describe direction across releases. Each milestone records open questions and completion evidence.

| Work | Guide | Decisions |
|---|---|---|
| M8–M11 · Language and tooling | [Language design principles](../lang/design-principles.md) | [001 · Attribute sets](../architecture/decisions/001-named-attribute-sets.md), [002 · Arguments and attributes](../architecture/decisions/002-arguments-and-attributes.md), [005 · Configuration and guarantees](../architecture/decisions/005-configuration-and-guarantees.md) |
| M8–M15 · Assumptions, queries and proof reuse | [Current limitations](known-issues-later.md) | [008 · Assumption ownership](../architecture/decisions/008-explicit-assumption-ownership.md), [009 · Semantic identity and edit ownership](../architecture/decisions/009-semantic-identity-and-edit-ownership.md) |
| M12 and M17 · Proof reporting and evaluation | [Verification philosophy](../architecture/verification-philosophy.md) | [006 · Proof coverage](../architecture/decisions/006-proof-coverage.md) |
| M13–M16 and M18–M19 · Profile architecture and validation | [Technology profiles](../architecture/technology-profiles.md) | [003 · Profiles](../architecture/decisions/003-technology-profiles.md), [004 · Closed kernel](../architecture/decisions/004-closed-verification-kernel.md), [005 · Configuration and guarantees](../architecture/decisions/005-configuration-and-guarantees.md) |
| M20 · Production conformance | [Technology profiles](../architecture/technology-profiles.md) | [007 · Extraction and semantics](../architecture/decisions/007-extraction-and-semantics.md) |

### Phase 1 — Language foundations · v0.3 candidate

| Milestone | Size | Outcome and completion evidence |
|---|---|---|
| **[M8 — Language specification](milestones/m8.md)** | M | Complete. See [review evidence](milestones/m8.md#m8e-review-evidence). |
| **M9 — Named attribute sets** | L | Parse, format, resolve and expand typed, composable `attrs` with defaults, aliases, provenance and deterministic diagnostics. Inline and equivalent composed declarations agree on effective behavior. Reject implicit opt-ins and invalid destination values. |
| **[M10 — Standard library migration](milestones/m10.md)** | M | Apply the argument and attribute conventions across `std::patterns`, `std::bus`, `std::http` and `std::props`. Stage catalog and fixture migrations, check every audited field and explain verdict changes. Retire superseded forms at the coordinated cutover. |
| **M11 — Toolchain and ecosystem** | M | Expose effective attributes, visibility-filtered origins, edit ownership and affected consumers in CLI, MCP, LSP, Studio and queries including `what-if`, `slice` and `packet`. Validate editor grammars, Learn examples and migration guidance together. |

**M8 is done when** the reviewed v0.3 specification, attribute audit, reference examples, diagnostics matrix and cutover plan agree, all language forks are resolved, and M9 can be planned without guessing how a declaration expands.

### Coordinated v0.3 cutover

Require [watchdog isolation](../plans/m10-standard-library-migration.plan.md#mandatory-watchdog-isolation-before-activation) before the staged solver reaches any non-test host, even ahead of cutover. A failed worker must leave the host available and publish no partial evidence.

Breaking pre-release syntax is acceptable. Keep the v0.2 baseline usable on `main`. The completed M9a harness and M9p optimization are on the `main` working tree. The v0.3 integration branch remains planned for coordinated candidate changes across M9–M11. Keep each slice buildable. Authors must be able to use shared policies without a technology profile.

1. **M8** defines version compatibility, retirement diagnostics, migration evidence and proposal handling. M9 requires a reviewed implementation plan after the specification lock.
2. **M9–M10** stage the parser, formatter, library changes, manifests, file headers and fixtures together. Bring forward any M11 dependencies needed to keep the strict parser, examples and snippet checks green. The [strict oracle](../../tools/faro_ref/faro_strict_parse.py#L1810) currently reads the v0.2 spec.
3. **M11** finishes tool and host integration. Before merging, validate the same release candidate across the four catalogs, self-model, offline eval, Learn, CLI/MCP, editor grammars, Rider and Studio using the [implementation gates](#2-definition-of-done-every-milestone). The [Learn workflow](../../.github/workflows/docs.yml#L5) runs on example changes to `main`. Publish the compatible set together. If any gate fails, retain the last green baseline and correct the candidate before release.

Follow the [migration contract](../lang/04-faro-v0.3-syntax-spec.md#coordinated-cutover). Preserve all 22 named invariant checks and test reviewed outcomes per claim, including scoped unknowns and positive controls. Do not retain permanent dual parsers. Track changes to verification behavior separately from mechanical migrations. Record unresolved defects in the [risk register](known-issues-later.md).

### Phase 2 — Extensible verification · v0.4 candidate

| Milestone | Size | Outcome and completion evidence |
|---|---|---|
| **M12 — Verification transparency and soundness** | M | Deepen coverage, vacuity analysis and reporting for effective assumptions, isolation, flow pairs and bounds. The [v0.3 soundness requirements](known-issues-later.md#release-priorities) already apply at cutover. |
| **M13 — Technology profiles** | L | Define an internal Rust profile registry, validated configuration, supported capabilities, versions and proof identity. Test the design against PostgreSQL, SQLite and Kafka. Profiles lower to a bounded model. The kernel explores it and owns verdicts. |
| **M14 — Concurrency primitives** | L | Support bounded symbolic resource identities, aliasing and ordering, compatible holders, upgrades and wait dependencies. Distinguish shared access, sorted multi-row acquisition and genuine deadlocks in traces. |
| **M15 — Generic profile migration** | L | Move existing relational, key-value and messaging behavior behind the profile contract. Demonstrate parity on existing catalogs and document intentional corrections. |

Technology configuration belongs to the profile. Application requirements remain explicit in Faro. Invalid settings receive diagnostics. Unsupported behavior relevant to a proof yields `UNKNOWN(reason)`. Include effective configuration and profile versions in proof and cache identity.

### Phase 3 — Real-world verification · v0.5 candidate

| Milestone | Size | Outcome and completion evidence |
|---|---|---|
| **M16 — PostgreSQL** | XL | Compare all 16 row-lock pairs, upgrades, multi-row order, implicit foreign-key locks and unique-index transaction waits against a pinned PostgreSQL version. Publish the supported subset and replayable witnesses. |
| **M17 — Blind evaluation** | M | Replay IAM cases with old and new writers together. Test both the incomplete assignment-only fix and guarded deletion. Target ≥4/5 blind faults, 0/2 false alarms and median modeling time under 30 minutes. Record misses, unknowns, performance and reproducibility against real database tests and ordinary review. |
| **M18 — SQLite** | M | Exercise a different concurrency model, including single-writer contention, and check the profile boundary against real SQLite behavior. |
| **M19 — Messaging and Kafka** | L | Model bounded partitions, consumer positions, acknowledgement, replay and crashes. Check delivery and ordering requirements against the selected configuration. |
| **M20 — Production conformance** | XL | Extend language-neutral transaction facts in Faro and C#/SQL extraction in Studio. Discover unchanged writers and evaluate mutation detection, CI latency, false failures and added value over existing checks. |

M17 is the investment decision for **provisional M18–M20**. Revisit scope and order using measured results. Keep private customer code, patches and commercial extractor details in Studio. Use portable, anonymized cases in Faro.

**Beyond M20** — Possible follow-ups include MySQL/InnoDB, DynamoDB, Redis, NATS, RabbitMQ, SQS, ZeroMQ, a public profile SDK and distribution, cross-technology comparisons and larger exploration bounds.

---

## Completed baseline — M0–M7

The following v0.2 cutover rules, benchmarks and milestone plans record the completed program. Branch and staging instructions in that history applied to the v0.2 rewrite.

> **Clean cutover, green-CI staging & branch rule:**
> 1. **Zero long-term dual parsers:** `.faro` v0.2 replaces `v0.1` cleanly.
> 2. **Green `make ci` at every slice boundary (`M1a` → `M2d`):** Because workspace integration tests load `examples/{acme-platform, faro-self, webhook-showcase}` directly from disk for `≥ 90%` line coverage, **`M1`** builds `crates/faro_syntax/src/v02/` side-by-side and **`M2a`–`M2c`** build `crates/faro_engine/src/v02/` side-by-side while `v0.1` tests stay green; then **`M2d`** atomically migrates those 3 existing catalogs + all workspace test/bench targets + `faro_cli`, promotes `v02`, and deletes all `v0.1` code.
> 3. **Dedicated `v0.2` branch until `M5b`:** `.github/workflows/docs.yml` auto-deploys `learn/` to GitHub Pages whenever `examples/**` changes on `main`. Run `M1`–`M5` on a `v0.2` branch and merge to `main` once `M5b` updates `learn/` and `editors/grammars/`.

### Reference Benchmarks & Downstream Consumers

Every milestone is validated against four concrete `.faro` specification benchmarks and one live host application:

1. **`webhook-showcase` (`examples/webhook-showcase/`) — Idempotent PSP Webhook Consumer:**
   - Exercises `@webhook` generator macro, `///` Markdown doc comments, `relaxations`, `pub struct` (with unreserved `description:` field), nested `datastore.schema`, `[pk, auto_increment]`, `@tx_rw`, void port shorthand, `counter`, `source`, `retry` + `catch`, and `if / else` compensation.
   - Canonical v0.2 catalog at [`examples/webhook-showcase/.faro/app/payments/settlement.faro`](../../examples/webhook-showcase/.faro/app/payments/settlement.faro) (initially staged at `docs/lang/prototypes/settlement.faro` during `M1`–`M2c` and retired in `M4a`).
2. **`acme-platform` (`examples/acme-platform/`) — 9-File Multi-Domain Enterprise Architecture:**
   - Exercises hierarchical namespaces (`App::Security::*`, `App::Commerce::*`, `App::Pipeline::*`), `pub(parent)` / `pub import` facades, Go-style cross-file qualification, `extern fn` PKCE (`oauth.faro`), `Uuid` + `Fk<...>` + `Pick<...>` (`checkout.faro`), `two_phase_lease`, `@idempotent_external`, `@reconcile_outbox`, `@message` (`events.faro`), scoped `lock(...) { ... }` (`refresh_session_flow`), `conservation_table`, and unified `port.requires` (retiring all 10 `on invoke` invariants).
3. **`faro-self` (`examples/faro-self/`) — 5-File Self-Model of Faro's Own Toolchain:**
   - Exercises Faro modeling its own `Syntax` → `Catalog` → `Engine` → `Query` → `Host` architecture, cross-step boolean postconditions (`InputBoolFact`), CAS proposal lockfiles, and vacuity proofs.
4. **`iam-showcase` (`examples/iam-showcase/`, added in `M4a`) — Real PostgreSQL `read_committed` IAM Flows:**
   - Exercises practitioner-driven `v0.2` verification capabilities from `M3`: multi-step `transaction(iam_db) { ... }` with mid-block crash rollback, post-commit crash-leak detection on `scope: flow` obligations (proving why mail outbox rows belong inside `transaction(iam_db)`), implicit row write-locks held until commit, `read_committed` vs. `snapshot` verdict sensitivity, guarded single-statement `UPDATE ... WHERE` vs. blind overwrites, and bounded `security_stamp` version tokens captured via `let`.
5. **Sibling `faro-studio` Workbench (`../faro-studio`) — Commercial Visual Host & Trial 1 Review Kit:**
   - Consumes `../faro-lang/crates/{faro_syntax, faro_engine}` via path dependencies (`faro_studio_core`, `faro_studio_server`, `ui/`, and `tools/v01_eval/authoring`). Synced in `M4b` so Studio renders `v0.2` schemas, scoped `transaction`/`lock` blocks, `writable_by_components`, and `relaxed_by` ledgers with zero engine duplication.

---

## 1. Overview of M0–M7

```mermaid
flowchart LR
    M0["M0<br/>v0.1 baseline &<br/>v0.2 spec lock"] --> M1["M1<br/>faro_syntax v0.2<br/>parser, opline & fmt"]
    M1 --> M2["M2<br/>faro_engine core,<br/>3 catalogs & CLI"]
    M2 --> M3["M3<br/>Deep E3 SQL:<br/>tx, locks & stamps"]
    M3 --> M4["M4<br/>iam-showcase, gates<br/>& faro-studio sync"]
    M4 --> M5["M5<br/>Eval, Learn docs,<br/>grammars & v0.2.0"]
    M5 --> M6["M6<br/>faro diff & trace<br/>scenarios"]
    M6 --> M7["M7<br/>Phase-2 C#/Rust<br/>code drift & bind"]
```

| Milestone | Outcome | Size | Key risk checks |
|---|---|---|---|
| **M0** `v0.1` baseline & `v0.2` spec lock | Shipped `v0.1.1` toolchain + LSP/Rider (`73483fb`); locked [`03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) & [`settlement.faro`](../../examples/webhook-showcase/.faro/app/payments/settlement.faro) | M | LL(2) grammar ambiguity & `plan-critic` audit |
| **M1** `faro_syntax` `v0.2` rewrite | Zero-dep MIT `v0.2` lexer (`///`), AST, left-factored LL(2) + Pratt parser, `opline` parser, and lossless idempotent `faro fmt` (`pub mod v02` keeping workspace `make ci` green) | M | `.logic_err` `FieldPath` split, `@Path` disambiguation, `41` reserved keywords + `Word`, `faro fmt` idempotence |
| **M2** `faro_engine` core, 3 catalogs & CLI cutover | `std::*` expanders, Go-style `E0`, `E1`, `E2` + unified `port.requires` (`bool_const` + `InputBoolFact` + `E_REQUIRES_VIOLATED`), `E3` core + RAII scoped `lock` + `TrustedContract`, `query`/`ddl`/`ide`, atomic cutover of 3 catalogs + `faro_cli` + curated tests/benches, and `v0.1` deletion | L | Pre-splitting 9 near-1,000-LOC engine files, vacuity non-blocking `port.requires`, native `UUID`/`IDENTITY` DDL |
| **M3** Deep `E3` SQL semantics | Multi-step `transaction(db) { ... }` rollback, post-tx crash `scope: flow` obligation checks, commit-boundary `unknown_on_err`, reentrant implicit row write-locks, `read_committed` vs. `snapshot` isolation, `E_PORT_NON_TOTAL` on unguarded SQL writes, and bounded version-stamp `let` tokens | M | Sound post-tx crash & `unknown_on_err` semantics, `canonicalize` lock safety, `< 200 ms` warm state budget |
| **M4** `iam-showcase`, `verify-gates` & `faro-studio` sync | New `examples/iam-showcase`, updated `faro_strict_parse.py` & `verify_gates.py` (`make verify-gates` + `verify-determinism` green), and `../faro-studio` (`crates/*/tests`, `ui/`, Trial 1 specs) `make ci-all` green | M | Zero `W_VACUOUS_INVARIANT` across all 4 catalogs, Linux/macOS SHA-256 parity, Studio AST span bridge |
| **M5** Eval replay, Learn portal, Grammars/Rider & `v0.2.0` | Migrated `tools/v01_eval` (`make verify-eval`), shared TextMate `editors/grammars/*` + Rider plugin (`make jetbrains-plugin`), Starlight `learn/` + `docs.yml` (`make docs`), and `v0.2.0` tag | M | Trial 1 + Trial 2A–2D replay parity, compile-checked tutorial snippets, shared TextMate grammar parity |
| **M6** `faro diff`, trace-driven `scenarios` & saved `what-if` | Standalone `faro diff <a_dir> <b_dir>`, multi-actor race/crash/stamp scenario synthesis from `E3` traces, and `faro what-if --save-proposal` | M | Deterministic trace minimization & token-budget discipline |
| **M7** Phase-2 C#/Rust code-drift & test bindings | Static Roslyn (C#) & Rust code-to-spec conformance (`faro conformance`, `.faro/bindings/*.yaml`) verifying tx scopes, writes, guards, boundaries, and `bind > 0` test links | L | Low-false-positive static extraction without coupling `.faro` to host frameworks |

Faro reaches **complete `v0.2.0` language, verifier, workbench, docs, and IDE parity after `M5`**, unlocks **counterexample-driven test packs and catalog diffing after `M6`**, and unlocks **continuous CI code-to-spec drift enforcement in C#/Rust repositories after `M7`**.

---

## 2. Definition of done (every milestone)

Every slice and milestone must satisfy the repository quality gates from [`AGENTS.md`](../../AGENTS.md) (and [`../faro-studio/AGENTS.md`](../../../faro-studio/AGENTS.md) when touching Studio bridges):

- **Strict 3-crate & license boundary:**
  - `crates/faro_syntax` (**MIT**): Pure, zero-dependency lexer, CST/AST, `opline`, diagnostics, and canonical lossless formatter. Never depends on `faro_engine` or `faro_cli`.
  - `crates/faro_engine` (**BSL 1.1**): Synchronous, zero-async, zero-network, zero-`serde` resolver, expanders, `E0`–`E3` + `z3` verifier, LSP engine, and query/render engine.
  - `crates/faro_cli` (**BSL 1.1**): Thin native CLI + stdio JSON-RPC 2.0 MCP & LSP adapters.
- **Deterministic ordering & honest verdicts:** `BTreeMap` / `BTreeSet` everywhere; byte-identical outputs across runs and OSes; unsupported constructs or budget caps emit `UNKNOWN(reason)`, never a silent pass.
- **Zero `unsafe` & zero `#[allow(dead_code)]`:** `[workspace.lints.rust] unsafe_code = "forbid"`; Clippy `pedantic` + `nursery` clean (`-D warnings`); never add `#[allow(dead_code)]`.
- **Modular file size (`≤ 1,000` non-test LOC):** Every non-test `.rs` source file stays at or below 1,000 lines (excluding inline `#[cfg(test)]` modules and `tests/` integration files). Pre-split near-ceiling modules before adding new features.
- **CI & Coverage:** `make ci` (`fmt-check`, `lint`, `coverage` **≥ 90%** line coverage) passes at the end of every slice; `make verify-gates`, `make verify-eval`, `make docs`, `make jetbrains-plugin`, and `make -C ../faro-studio ci-all` pass at their milestone gates.
- **Plans & progress updated:** Slice plan locked under `docs/plans/` (when design forks exist), progress ticked in [`progress.md`](progress.md) and [`milestones/m<N>.md`](milestones/).

---

## 3. Completed milestones

### M0 — `v0.1` Baseline & `v0.2` Language Specification Lock · M

**Goal:** Ship the complete `v0.1` formal verification engine, MCP/CLI workbench, static HTML/Mermaid renderer, LSP, and JetBrains Rider plugin, then design and consistency-audit the `.faro` `v0.2` specification and roadmap before touching compiler code.

**Scope:** Shipped `crates/{faro_syntax, faro_engine, faro_cli}` (`73483fb`); locked [`docs/lang/03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) and reference prototype (now [`examples/webhook-showcase/.faro/app/payments/settlement.faro`](../../examples/webhook-showcase/.faro/app/payments/settlement.faro)); audited roadmap with adversarial `plan-critic`.

**Done when:** `03-faro-v0.2-syntax-spec.md`, `prototypes/settlement.faro`, and `docs/roadmap/` pass end-to-end LL(2) grammar, `E3` soundness, and green-CI sequencing review while `make ci` remains green.

*Status: ✅ **Done** (`73483fb` baseline + locked `03-faro-v0.2-syntax-spec.md` & `docs/roadmap/`).*

---

### M1 — `faro_syntax` `v0.2` Lexer, AST, LL(2) Parser, Op-Lines & Lossless `faro fmt` · M

**Goal:** Build the complete, dependency-free MIT `v0.2` syntax front-end (`crates/faro_syntax/src/v02/`, promoted to root `syntax`/`fmt` at `M2d`) with 100% lossless comment/doc-comment preservation and idempotent formatting while keeping workspace `make ci` green throughout.

**Before starting:** Follow locked `M1` §0 rules `R1`–`R7` in [`milestones/m1.md`](milestones/m1.md) (`pub` `v02` side-by-side staging to avoid `dead_code` lints, `///` single-space `strip_prefix(' ')` + `leading_comments` preservation, unescaped `description` & `RelaxationEntry.text`, `.logic_err`/`PatternCall`/`@Path` left-factoring, exact declaration `Span`s, and `≤ 1,000` LOC submodule split).

**Slices:**
1. **M1a — `v0.2` Lexer, Token Set, `///` Doc Comments & Complete AST:**
   - Lex `///` (exact 3 slashes, stripping at most one leading `' '`) as `TokenKind::DocComment` while preserving `//` (2 slashes), `////` (4+ slashes), and `/* ... */` as non-semantic `Comment` trivia (`#` outcome sigil and `~>` retired).
   - Enforce the **41** reserved keywords (`transaction`, `relaxations`, `struct`, `extern`, `returns`, `let`, `catch`, `rethrow`, `return`, `goto`, `if`, `void`, `macro`, etc.), contextual keywords (`counter`, `distinct`, `opaque`, `fn`, `in`, `local`, `global`, `pk`, `unique`, `fk`, `retry`, `timer`, etc.), and keyword-free `Word` helper.
   - Define clean `v0.2` AST types (all `pub` under `faro_syntax::v02`) with unescaped `description`/`RelaxationEntry.text` strings and exact `Span`s on every top-level entry, nested `SchemaDecl`, `ColumnDecl`, `CompMember`, `PortDecl`, `MachineMember`, `FlowStepItem` (`Step`, `Transaction`, `Lock`), and generic `@Path` `MacroAttr` / `MacroDecl`.
2. **M1b — Left-Factored LL(2) Recursive-Descent Parser + Pratt `FaroExpr`:**
   - Parse `///` attachment (merging `leading_comments` across `DocComment` tokens; `E_UNATTACHED_DOC_COMMENT` when trailing/orphaned), `[...]` prefix attributes (`...FieldPath` spreads, `*` table wildcards, left-factored `FieldPath: AttrVal`), left-factored `@Path` decorator vs. `[Vis] @Path Name(...)` generator macros, `relaxations`, nested `datastore.schema` (`Uuid`, `Fk<...>`, `Pick<...>`, `Option<T>`, composite `pk`/`unique`/`fk`), `struct`, `type`, `extern fn`, `lock`, `obligation`, `source`, `invariant` (`PatternCall` committed only before `}`), `component`, `machine` (`counter`, `on` with `.logic_err`/`.env_err` suffix split, `uncertain[...]`, `timer(...)`, `{ c += 1 }`), `port` (`requires`, `returns` with optional commas & inline obligation modifiers, `ensures`, plain void shorthand), and `flow` (`concurrency`, `steps`, `compensate`, nested `transaction`/`lock` blocks, `let` / `let _`, `retry`, `catch`, `if / else if / else`).
   - Parse `docs/lang/prototypes/settlement.faro` and all 5 domain examples from `03-faro-v0.2-syntax-spec.md` with zero diagnostics, plus error-recovery and negative diagnostic tests.
3. **M1c — `v0.2` Single-Line `opline` Parser & Canonical Lossless `faro fmt`:**
   - Implement `v0.2` `opline.rs` reusing `v0.2` sub-parsers: `add [attrs...] <kind> ...`, `add transaction <flow>.<id>(<db>) { <IdentList> }`, `add lock_scope <flow>.<id>(<lock>) { <IdentList> }`, containment dot-paths, flat per-flow `<flow>.<step_or_block_id>` `set`/`del` dispatch (including parenthesized `retry = (...)`, `ok.when`, `ok.creates`), and unquoted `set <target>.description = ...`.
   - Implement canonical 100-column, 2-space idempotent `v0.2` formatter: blank line after `faro 0.2`, trailing commas on multiline lists/params/`returns`, `Option<T>` → `T?`, plain void port shorthand, stripped redundant `internal`, `///` flush above `[...]`/`@...`/`pub`, preserved `//` & `/* */` comments, and generic `@Path` macro formatting.

**Done when:** `docs/lang/prototypes/settlement.faro` and all `03-faro-v0.2-syntax-spec.md` snippets parse, match `format(settlement.faro) == settlement.faro` and `format(format(x)) == format(x)`, and pass `make ci` (`fmt-check`, `clippy`, `≥ 90%` workspace coverage) with every non-test file `≤ 1,000` LOC.

*Status: ✅ **Done** ([`milestones/m1.md`](milestones/m1.md)).*

---

### M2 — `faro_engine` Core `v0.2` Rewrite, 3 Canonical Catalogs, Query/LSP/CLI Cutover & `v0.1` Deletion · L

**Goal:** Build the `v0.2` `faro_engine` pipeline (`expand`, `E0`–`E2`, core `E3` + RAII scoped `lock`, `query`, `ide`), atomically migrate the 3 existing catalogs (`webhook-showcase`, `acme-platform`, `faro-self`) + `faro_cli` + all workspace tests/benches, and delete all `v0.1` syntax/engine code while keeping `make ci` (`≥ 90%` coverage, `≤ 1,000` LOC) green at every slice.

**Before starting:** Follow locked `M2` §0 rules `R1`–`R10` in [`milestones/m2.md`](milestones/m2.md) and [`docs/plans/m2-engine-v02.plan.md`](../plans/m2-engine-v02.plan.md) (neutral AST-independent shared modules, pre-split boundaries for all 9 near-ceiling files ≥ 890 LOC, and `src/v02/*` ≥ 92% per-slice coverage staging across `M2a`–`M2c` before `M2d` cutover).

**Slices:**
1. **M2a — Neutral Shared Modules, `std::*` Expanders, Go-Style `E0` Resolver & `E1` Architecture/Lock Graph (Side-by-Side):**
   - Extract 6 neutral AST-independent modules (`catalog/{manifest,discover_core}`, `check/{graph_cycles,interval,smt_solver}`, `query/render_shared/{layout,html_assets}`) and build `v0.2` `expand/` (`@tx_ro`, `@tx_rw`, `@idempotent_external`, `@reconcile_outbox`, `two_phase_lease`, `@webhook`, `@message`, `std::props::*` incl. `require_states` in `port.requires`, `.Lifecycle` component machine access, and user-namespace `use` macro hooks), `e0_resolve/` (implicit `internal`, Go-style cross-namespace qualification `E_BARE_ITEM_IMPORT`, `faro = "0.2"` / `E_UNSUPPORTED_FARO_VERSION`, nested `datastore.schema` with `narrower_vis` + opaque `Id<internal>` exemption, `writable_by_components`, compiler-checked full-path `per:`, `Fk<...>` + composite keys, disjoint `logic_err`/`env_err` tags, `[...local, ...]` / `without_relaxations` + flow inheritance, flat step/block ID uniqueness, `E_UNBOUND_STEP_OUTPUT`, `E_LOCK_HELD_ACROSS_EXTERNAL_IO`, real-world defaults), and `e1_graph` (inferred component writes, nested `lock(...)` rank cycles, `W_EXTERNAL_IO_IN_TXN`) with unit tests (`src/v02/*` ≥ 92% coverage).
2. **M2b — `E2` Interval/SMT Contracts & Core `E3` Explorer + Scoped `lock(...)` (Side-by-Side):**
   - Build `v0.2` `e2_interval/` & `e2_smt/`: unify `input.`/`result`, resolve non-recursive physical PKs (`Uuid`, `Int(1..)`, `Text`) with nominal table-key tags + `Fk<...>` inheritance, add `bool_const: Option<bool>` to `E2a` `TypeInfo` alongside `E3` `SigmaPred::InputBoolFact` (`faro-self` Self-mutant 4 parity), and check data conjuncts of `port.requires` at every call site (retiring `on_invoke*.rs`).
   - Pre-split `e3/explore/actor.rs` + `invariants.rs` (`≤ 1,000` LOC) and build `v0.2` `e3/`: check state-machine + boolean-fact conjuncts of `port.requires` at every call site emitting `E_REQUIRES_VIOLATED` (**non-blocking when `vacuity.rs` probes `target_inv_fqn.is_some()`** so `skip_step` mutants reach quiescence cleanly!), retain `TrustedContract` + `relax_derived_perm` (deferring `E_PORT_NON_TOTAL` to `M3b`), emit honest `UNKNOWN(m3_tx_semantics_pending)` for `FlowStepItem::Transaction`, resolve `comp.Machine` + top-level shared machines, infer `obligation` cleanup ports & `invariant` participants, compile `catch`/`rethrow`/`if-else`, and implement RAII scoped `lock(l) { ... }` (including early-`goto` exits).
3. **M2c — `v0.2` `query` (`slice`, `what-if`, `propose`, `packet`, Native `UUID`/`IDENTITY` `ddl`, `render`, `guide`) & `ide` LSP:**
   - Pre-split `render/{extract_scope,extract,html}.rs`, `what_if/{eval,core_extract,repairs}.rs`, and `ide/navigation.rs` (`≤ 1,000` LOC).
   - Emit native SQL `UUID`, `BIGINT GENERATED ALWAYS AS IDENTITY`, composite `PRIMARY KEY`/`UNIQUE`/`FOREIGN KEY` (`DEFERRABLE`), and `Fk<...>` in `ddl_types.rs` & `ddl.rs`.
   - Update `refs`, `slice`, `patch`, `what_if`, `sensitivity`, `propose`, `pool`, `packet`, `render` (`FlowView`/`TraceSnapshot` scoped `transaction` & `lock` groups), `guide/content.rs` (`v0.2` syntax & op-line guide for MCP agents), and `ide/` (`semantic_tokens.rs`, `navigation.rs`, `hover.rs`, `completion/`).
4. **M2d — Atomic Cutover: Migrate 3 Canonical Catalogs, `faro_cli`, Curated Behavioral Tests/Benches & Delete `v0.1`:**
   - Migrate `examples/webhook-showcase` (`prototypes/settlement.faro` → `settlement.faro` + `webhooks.faro` + `faro.toml` `"0.2"`), `examples/acme-platform` (9 files), and `examples/faro-self` (5 files) to `v0.2`.
   - Switch `faro_cli` (`cmd_*`, `mcp/`, `lsp/`, and inline tests in `faro_cli/src/lib.rs`), `crates/faro_syntax/tests/syntax_and_fmt.rs`, curated behavioral ports of `crates/faro_engine/tests/*.rs`, `crates/faro_cli/tests/*.rs`, and `crates/faro_engine/benches/latency.rs` to `v0.2`, promote `v02` to canonical `faro_syntax`/`faro_engine` modules, and delete all legacy `v0.1` code.

**Done when:** Zero `v0.1` parser/engine code remains in `faro-lang`, `examples/{webhook-showcase, acme-platform, faro-self}` verify cleanly with zero `W_VACUOUS_INVARIANT`, and `make ci` passes (`fmt-check`, `clippy`, `≥ 90%` coverage, all non-test files `≤ 1,000` LOC).

*Status: ✅ **Done** ([`milestones/m2.md`](milestones/m2.md)).*

---

### M3 — Deep `E3` SQL Semantics (`transaction`, Implicit Row Write-Locks, Isolation & Version Stamps) · M

**Goal:** Make `E3` verdicts reflect real PostgreSQL/SQL transactional, locking, isolation, and optimistic-concurrency behavior out of the box—eliminating the four practitioner pain points where `v0.1` models diverged from real database code.

**Before starting:** Create `milestones/m3.md` settling compact `E3` state-vector encoding for transaction undo snapshots, reentrant implicit row write-locks, transaction-start read snapshots, and bounded version-token registers (`< 200 ms` warm).

**Slices:**
1. **M3a — Multi-Step `transaction(db) { ... }` Atomicity, Rollback, Commit-Boundary `unknown_on_err` & Post-Tx Crash Leaks:**
   - Record pre-transaction snapshot for `db` upon entering `transaction(db) { ... }`; suppress per-step `unknown_on_err` inside the transaction and evaluate `commit_outcome: unknown_on_err` (`[not_applied, applied]`, including `db`-minted obligations) once atomically at `}`.
   - On mid-transaction `crash_between_steps`, unhandled inner step error (bubbling to the transaction's `retry`/`catch`), or aborting `rethrow`/`goto`, atomically restore `db`-backed machine states, counters, and `db`-minted obligations to their pre-transaction snapshot.
   - Enforce **`E_OBLIGATION_LEAK` when a post-commit `ExitKind::Crashed` actor terminates with active `scope: flow` obligations**—proving honestly that post-tx external notifications require a durable outbox written inside `transaction(db)` when `crash_between_steps` is active!
2. **M3b — Reentrant Implicit Row Write-Locks, SQL Isolation Levels, `'SerializationConflict'` & `E_PORT_NON_TOTAL`:**
   - Automatically acquire an actor-reentrant per-key (`per:`) row write-lock in `E3` whenever a port with `writes: [db.schema]` executes, holding it until the enclosing `transaction(db)` or `atomic: db_txn(db)` commits or rolls back (zero false `E_SELF_DEADLOCK` on multi-write transactions; `canonicalize` preserves actor order while any actor holds an implicit row write-lock or active transaction snapshot).
   - Enforce `E_PORT_NON_TOTAL` on unguarded SQL `writes` ports alongside guarded `UPDATE ... WHERE` semantics (deferred cleanly from `M2b` so `acme-platform` retains `TrustedContract` + `relax_derived_perm` during `M2`).
   - Make `datastore : relational` `isolation` directly govern `E3` interleavings:
     - `read_committed` (default): separate read-then-write steps observe latest committed state between steps, exposing lost updates unless row-locked or `when`-guarded.
     - `repeatable_read` / `snapshot` / `serializable`: reads inside `transaction(db)` bind to a transaction-start snapshot; `'SerializationConflict'` is surfaced when a multi-step `transaction(db)` reads a schema before writing it without holding a covering `lock` under `max_actors >= 2` (keeping `snapshot(relaxed_by: ...)` on single-port `@tx_rw` clean without spurious unhandled outcomes).
3. **M3c — Bounded Version / Security-Stamp Tokens & Vacuity/Sensitivity Coverage:**
   - Support bounded `Int(lo..hi)` `counter` version-token capture (`ensures: result == comp.Machine.stamp` → `let seen_stamp = ...` → `expected_stamp: seen_stamp` in `when` guards) inside `E3`'s finite actor state, emitting `UNKNOWN(version_register_budget)` if register/range bounds exceed `E3` limits.
   - Extend `check/e3/vacuity.rs` and `query/sensitivity/` to probe transaction unwrapping, isolation downgrades (`snapshot` → `read_committed`), and stamp-guard removal.

**Done when:** Dedicated `E3` regression tests prove that (a) unguarded read-then-write under `read_committed` is flagged `VIOLATED`, (b) guarded `UPDATE ... WHERE stamp == expected` + transactional outbox inside multi-step `transaction(iam_db)` proves `VERIFIED` with `crash_between_steps` enabled while omitting the transactional outbox fails `E_OBLIGATION_LEAK` on post-commit crash, and `make ci` passes (`≥ 90%` coverage, `< 200 ms` warm, `≤ 1,000` LOC).

*Status: ✅ **Done** ([`milestones/m3.md`](milestones/m3.md)).*

**Goal:** Add `examples/iam-showcase`, restore `make verify-gates` + Linux determinism gates in `faro-lang`, and synchronize `../faro-studio` (`faro_studio_core`, `faro_studio_server`, integration tests, `ui/`, and Trial 1 specs) onto `v0.2`.

**Before starting:** Create `milestones/m4.md` listing all `verify_gates.py` probes and `faro-studio` files/tests touched.

**Slices:**
1. **M4a — `examples/iam-showcase`, `faro_strict_parse.py` & `verify_gates.py` (`make verify-gates` + `verify-determinism`):**
   - Add `examples/iam-showcase/` (`faro.toml` + `.faro/app/security/iam.faro`) showcasing multi-step `transaction`, `read_committed`, implicit write-locks, `security_stamp`, and transactional mail outbox under active `crash_between_steps`.
   - Rewrite `tools/faro_ref/faro_strict_parse.py` for the locked `v0.2` EBNF, update `tools/ci/verify_gates.py` (`run_live_z3_negative_probe` `v0.2` probe + `submit_order` snake_case CLI targets + 4-catalog check), and delete `docs/lang/prototypes/settlement.faro` once `examples/webhook-showcase` is verified by `verify-gates`.
2. **M4b — Sibling `faro-studio` Workbench, Integration Tests & Trial 1 Authoring Kit `v0.2` Sync:**
   - Update `../faro-studio/crates/faro_studio_core` (`convert.rs` using exact AST `Span`s and unescaped `description`/`relaxations` strings; `explain.rs` and `model.rs` projecting `relaxed_by`, `writable_by_components`, scoped `transaction` & `lock` containers, and `M3` SQL conflict/rollback steps).
   - Migrate `v0.1` `.faro` fixtures and op-lines in `../faro-studio/crates/faro_studio_core/tests/core_projection.rs`, `../faro-studio/crates/faro_studio_server/tests/workbench_api.rs`, and `../faro-studio/tools/v01_eval/authoring/specs/*`, plus update `../faro-studio/ui/` labels/group visuals.

**Done when:** `make verify-gates` (including 4-catalog vacuity + live `z3` + `faro fmt --check` + `faro_strict_parse.py`), `make verify-determinism` (macOS vs. Linux SHA-256 parity), and `make -C ../faro-studio ci-all` all pass with zero warnings.

*Status: ✅ **Done** ([`milestones/m4.md`](milestones/m4.md)).*

---

### M5 — Offline Eval Replay (`verify-eval`), Shared Grammars, Learn Portal (`make docs`), Rider Plugin & `v0.2.0` Release · M

**Goal:** Bring the offline evaluation replay suite, shared TextMate grammar, public Astro Starlight Learn site, language documentation, and JetBrains Rider plugin up to 100% `v0.2` parity and merge/tag `v0.2.0`.

**Before starting:** Create `milestones/m5.md` auditing fixture counts in `tools/v01_eval/`, snippet counts in `learn/`, and TextMate token scopes in `editors/grammars/`.

**Slices:**
1. **M5a — Offline Evaluation Suite Migration (`tools/v01_eval`) & Latency Benchmarks:**
   - Migrate Trial 1 authoring specs and Trial 2A/2B/2C/2D `.faro` catalogs/prompts/oracles in `tools/v01_eval/` to `v0.2` so `make verify-eval` runs deterministically offline against `target/release/faro`.
   - Run `cargo bench` (`crates/faro_engine/benches/latency.rs`) and verify `< 200 ms` warm proof & `what-if` targets across all 4 catalogs.
2. **M5b — Shared TextMate Grammar (`editors/grammars/`), Faro Learn (`learn/`), Rider Plugin & `v0.2.0` Release:**
   - Update shared `editors/grammars/{faro.tmLanguage.json, language-configuration.json}` (consumed by both Starlight `learn/` and JetBrains Rider!) for `///`, `[...]`, `@macro`, `transaction`, `relaxations`, `struct`, `extern fn`, `catch`, `Uuid`, `Fk`; update `editors/jetbrains/` (`FaroTextMateBundleTest.kt` & LSP integration) and pass `make jetbrains-plugin`.
   - Migrate all tutorial pages and compile-checked `.faro` snippets in `learn/` (adding guides for `transaction(db)`, scoped `lock(l)`, SQL isolation, and version stamps), add `verify_snippets.py` to `.github/workflows/docs.yml`, mark `01-faro-language-spec.md` superseded by `03-faro-v0.2-syntax-spec.md`, bump `Cargo.toml` to `0.2.0`, and pass `make docs`.

**Done when:** `make ci`, `make verify-gates`, `make verify-eval`, `make docs`, `make jetbrains-plugin`, and `make -C ../faro-studio ci-all` all pass cleanly on `v0.2.0`.

*Status: ✅ **Done** ([`milestones/m5.md`](milestones/m5.md), `v0.2.0` ready to commit & merge to `main`).*

---

### M6 — Post-`v0.2` Catalog Diffing, Counterexample-Driven `scenarios` & Saved `what-if` Variants · M

**Goal:** Deliver the next tier of high-leverage practitioner features from colleague feedback—requiring zero `.faro` syntax changes (`faro_engine::query` + `faro_cli` only).

**Before starting:** Create `milestones/m6.md` with `§0` forks and slice breakdown.

**Slices:**
1. **M6a — Standalone `faro diff <catalog_a> <catalog_b>` (CLI + MCP + Studio JSON):** Structural + normative verdict/relaxation/trust-anchor diff across any two catalog directories or git refs (planned vs. built, legacy flow vs. target design), reusing `query::propose::diff`.
2. **M6b — Trace-Driven `faro packet scenarios` & `faro what-if --save-proposal`:** Synthesize concrete multi-actor race, mid-flow crash-window, and stale-stamp integration test scenarios directly from `E3` counterexample traces and vacuity-mutant traces (alongside `E2` boundary checks), plus `--save-proposal` to persist verified `what-if` explorations directly into `.faro/proposals/`.

**Done when:** `faro diff` compares two catalogs in line and JSON formats, `faro packet scenarios` emits trace-backed concurrency race tests on `iam-showcase` and `acme-platform`, and `make verify-gates` passes.

*Status: ✅ **Done** ([`milestones/m6.md`](milestones/m6.md)).*

---

### M7 — Phase-2 Polyglot Code-Drift Conformance (C# / Rust) & Test Bindings (`bind > 0`) · L

**Goal:** Close the repository upkeep loop so CI detects automatically whenever C# or Rust production code drifts from its `.faro` catalog—making permanent in-repo `.faro` catalogs net-positive for engineering teams.

**Before starting:** Create `milestones/m7.md` grounded against [`../faro-studio/docs/phase1/00-paradigms-and-phase2-guardrails.md`](../../../faro-studio/docs/phase1/00-paradigms-and-phase2-guardrails.md) (`G7`) and real C# / Rust services.

**Slices:**
1. **M7a — `.faro/bindings/*.yaml` Sidecar Loader & Invariant-to-Test Binding Verification (`bind > 0`):** Bind `.faro` components, ports, schemas, and invariants to target-language symbols and integration test names; surface `bind > 0` coverage in `faro prove` / `faro packet checklist` and fail CI when bound tests disappear.
2. **M7b — Static C# (Roslyn) & Rust Drift Extractor (`faro conformance`):** Verify that target-language methods preserve `.faro` architectural boundaries (`deps`, `writable_by_components`), transaction scopes (`transaction(db)` vs. outside-tx I/O), guarded `WHERE` predicates, and declared error outcomes without coupling `.faro` files to host types.

**Done when:** Mutating a bound C# or Rust handler to drop a transaction scope, write an unauthorized table, or remove a bound race test fails `faro conformance` deterministically in CI.

*Status: ✅ **Done** ([`milestones/m7.md`](milestones/m7.md)).*

---

## Changelog

- **v1.5 (2026-12-16)** — Locked the M8 specification, version rules, cutover checks and soundness priorities.

- **v1.4 (2026-12-16)** — Added ADRs 008–009, the M8 attribute audit, explicit version and edit contracts to settle, and coordinated M9–M11 release checks.
- **v1.3 (2026-12-16)** — Linked the language and architecture guides and ADRs 001–007 to the relevant milestones.
- **v1.2 (2026-12-16)** — Added the M8–M20 horizon, candidate release boundaries and the M8 specification handoff.

- **v1.1 (2026-12-05):** Hardened with all 10 adversarial `plan-critic` findings: relocated `settlement.faro` prototype to `docs/lang/prototypes/` so `make ci` stays green today; added `M2a`–`M2c` side-by-side engine staging + `M2d` atomic 3-catalog cutover; locked `.logic_err`/`PatternCall`/`@Path` left-factoring and `41` reserved keywords in `M1`; locked post-tx crash `scope: flow` obligation checks, commit-boundary `unknown_on_err`, reentrant row write-locks, and read-before-write `'SerializationConflict'` in `M3`; pre-scheduled splits for 7 near-1,000-LOC engine files; added shared `editors/grammars/` + `.github/workflows/docs.yml` branch guardrail in `M5b`.
- **v1.0 (2026-12-05):** Initial unified `v0.2` rewrite & Phase-2 roadmap (`M0`–`M7`) in RaviaUI roadmap/progress format.
