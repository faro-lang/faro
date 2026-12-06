# M7 Implementation Plan — Phase-2 Polyglot Code-Drift Conformance (C# / Rust) & Test Bindings (`bind > 0`)

> **Status:** **GO — ready to implement** (Path A locked; all 9 `plan-critic` findings + 4 missed items folded in; Step 7b contract checklist green)
> **Target Milestone:** `M7` (`M7a` → `M7b`) in [`docs/roadmap/roadmap.md`](../roadmap/roadmap.md#L223-L236)
> **Milestone Tracker:** [`docs/roadmap/milestones/m7.md`](../roadmap/milestones/m7.md)
> **Critique Record:** [`docs/plans/m7-conformance-and-bindings.review.md`](./m7-conformance-and-bindings.review.md)
> **Grounding Specs:** [`docs/lang/03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) (zero `.faro` syntax changes), [`../faro-studio/docs/phase1/00-paradigms-and-phase2-guardrails.md`](../../../faro-studio/docs/phase1/00-paradigms-and-phase2-guardrails.md) (§6 `G1`–`G16`, especially `G6`, `G7`, `G9`, `G13`, `G14`), [`../faro-studio/docs/release-checklist.md`](../../../faro-studio/docs/release-checklist.md), [`../faro-studio/docs/business-model/01-licensing-and-monetization.md`](../../../faro-studio/docs/business-model/01-licensing-and-monetization.md), [`AGENTS.md`](../../AGENTS.md), and [`../faro-studio/AGENTS.md`](../../../faro-studio/AGENTS.md)

---

## 1. Example Usage

### 1.1 `M7a` — `.faro/bindings/*.yaml`, `bind > 0` in `faro prove` / `faro packet`, & `faro conformance` (`faro-lang`)

```yaml
# examples/faro-self/.faro/bindings/rust.yaml (strict YAML 1.2 subset, schema_version: 1)
schema_version: 1
bindings:
  - ir: Faro::Catalog::catalog_loader.loadCatalog
    impls:
      - lang: rust
        file: crates/faro_engine/src/catalog/mod.rs
        symbol: faro_engine::catalog::Catalog::load
        error_style: result
  - ir: Faro::Engine::static_checker.runE0E1E2a
    impls:
      - lang: rust
        file: crates/faro_engine/src/check/mod.rs
        symbol: faro_engine::check::check_catalog
        error_style: report
  - ir: Faro::Engine::no_leaked_solver_frames
    tests:
      - lang: rust
        file: crates/faro_engine/tests/prove_and_mutants.rs
        symbol: disk_faro_self_proves_all_eight_flows_zero_vacuous_and_catches_self_mutants
```

```bash
# 1. `faro prove` validates `.faro/bindings/*.yaml` structurally inside `faro_engine::prove_catalog_with_solver`
#    and surfaces `bind > 0` (keeping `semantic_digest` invariant per G7 and `code_sync=unverified`)
faro prove --vacuity examples/faro-self
# Observable result (exit 0):
# flow Faro::Host::prove_catalog_flow: PROVED (...)
# ...
# vacuity: 8/8 enforced invariant(s) broken by automatic mutants
# bindings: ports=5/37, invariants=8/8, tests=8 (code_sync=unverified)
# prove `faro-self`: 10 flow(s), smt=z3, digest=..., 0 error(s), 0 warning(s)

# 2. `faro packet checklist` surfaces `bind > 0` and conditional `[anchor:...]` on visible bound items
#    (unbound catalogs omit `[anchor:...]` and stay exact `bind=0/N anchors=unbound`)
faro packet examples/faro-self --target Faro::Engine --kind checklist
# Observable result (exit 0):
# FARO packet dom=faro-self Faro::Engine approved digest=... items=... tok=.../1200 bind=2/8 code_sync=unverified anchors=partial truncated=0
# K1  [guard ] static_checker.runE0E1E2a: enforce requires precondition <Faro::Engine::static_checker.runE0E1E2a> [anchor:rust:faro_engine::check::check_catalog] ...

# 3. `faro conformance` evaluates pre-extracted facts or pluggable extractor subprocesses
#    (exits 0 on verified/partial/unverified, 1 on drifted or `--strict-unknown` with unknowns)
faro conformance examples/faro-self --repo-root . --facts /tmp/faro_self_facts.json --format line
# Observable result (exit 0):
# FARO conformance dom=faro-self digest=... code_sync=partial bind_ports=5/37 bind_inv=8/8 checked=13 ok=11 violated=0 unknown=2 tok=.../2000
# UNKNOWN(report_error_style) Faro::Engine::static_checker.runE0E1E2a [crates/faro_engine/src/check/mod.rs] error_style=report cannot statically prove logic_err tags
# UNKNOWN(incomplete_error_extraction) Faro::Catalog::catalog_loader.loadCatalog [crates/faro_engine/src/catalog/mod.rs] opaque Result<_, String> error type

# 4. 8th MCP tool `faro_conformance` (confined to open workspace roots; never accepts client commands)
# {"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"faro_conformance","arguments":{"catalog":"examples/faro-self","repo_root":".","facts_files":[".faro/out/conformance-facts.rust.json"],"format":"json"}}}
# -> {"hdr":{"dom":"faro-self","digest":"...","tok":[...],"code_sync":"partial","bind_ports":[5,37],"bind_inv":[8,8],"truncated":0},"summary":{"checked":13,"ok":11,"violated":0,"unknown":2,"design_only_invariants":0,"bound_tests":8,"files":["rust.yaml"]},"findings":[...]}
```

### 1.2 `M7b` — Commercial C# (Roslyn) & Rust (`syn` v2) Extractors, `iam-showcase` Fixtures & Studio API (`../faro-studio`)

```bash
# 1. Run Rust `syn` v2 extractor + `faro conformance` on the clean Rust `iam-showcase` fixture (10 ports, 2 flows, 3 invariants)
faro conformance ../faro-studio/examples/conformance-iam-rust \
  --extractor rust=../faro-studio/target/debug/faro-conformance-rust
# Observable result (exit 0):
# FARO conformance dom=iam-showcase digest=... code_sync=verified bind_ports=10/10 bind_inv=3/3 checked=26 ok=26 violated=0 unknown=0 tok=.../2000

# 2. Run C# Roslyn extractor + `faro conformance` on a mutated C# `iam-showcase` fixture
#    (dropped tx scope + PK-only WHERE without security_stamp + deleted race test)
faro conformance /tmp/iam-csharp-mutated \
  --extractor csharp="dotnet ../faro-studio/tools/faro-conformance-csharp/bin/Debug/net8.0/FaroConformanceCSharp.dll"
# Observable result (exit 1 because code_sync=drifted):
# FARO conformance dom=iam-showcase digest=... code_sync=drifted bind_ports=10/10 bind_inv=3/3 checked=26 ok=23 violated=3 unknown=0 tok=.../2000
# VIOLATED E_DRIFT_MISSING_TX_SCOPE App::Security::Iam::rotate_password_flow [src/IamService.cs] write to `users` (`iam_db.users`) executed outside transaction(iam_db)
# VIOLATED E_DRIFT_MISSING_WRITE_GUARD App::Security::Iam::user_accounts.update_password_guarded [src/IamStores.cs] guarded write to `users` has PK-only WHERE clause (missing non-PK guard column)
# VIOLATED E_DRIFT_MISSING_TEST App::Security::Iam::at_most_one_rotation_per_stamp [src/IamServiceTests.cs] bound test `IamShowcase.Tests.IamServiceTests.ConcurrentRotationRejectsStaleStamp` not found

# 3. Faro Studio HTTP API (`POST /api/conformance`, confined via `resolve_allowed_dir` -> 403 E_PATH_DENIED on escape)
# POST http://127.0.0.1:4173/api/conformance
# Body: {"catalog":"examples/conformance-iam-rust","repo_root":"examples/conformance-iam-rust"}
# -> 200 OK ConformanceReportDto JSON (`code_sync: "verified"`, `findings: []`, `extractors: {"rust": "faro-conformance-rust"}`)
```

---

## 2. Decisions (Locked — Path A) & Closed Decisions Table

**Locked Path: Path A** (incorporating user locks A1–A5, Path A + Locks 2–4, and all 9 `plan-critic` findings + 4 missed items):

1. **Repository & Licensing Split (A1):**
   - `faro-lang/crates/faro_syntax` (MIT) is untouched; `faro-lang/crates/faro_engine` (BSL 1.1) remains **100% zero-dependency** and owns `.faro/bindings/*.yaml` loading/validation (`faro_engine::bindings`), engine-owned structural binding validation inside `prove_catalog_with_solver` (`FullProofReport.bindings`), `@boundary`-safe `bind > 0` / anchor propagation in `faro_packet` (`query/packet/bindings.rs`), and the language-neutral `ConformanceFacts` (`schema_version: 1`) IR + 6-check evaluator + renderer (`faro_engine::conformance`).
   - `faro-lang/crates/faro_cli` adds `faro conformance` and the 8th MCP tool `faro_conformance`.
   - `../faro-studio` (private commercial Tier 3 repo) owns `crates/faro_conformance_rust` (`syn = "2"` `2.0.119`), `tools/faro-conformance-csharp/` (`net8.0` + `<RollForward>Major</RollForward>` + Roslyn `Microsoft.CodeAnalysis.CSharp 4.14.0`, verified installed locally), thin `faro_studio_core::conformance` + `POST /api/conformance` (`spawn_blocking` outside workspace mutex), and canonical C#/Rust `iam-showcase` reference fixtures (`10` ports, `2` flows, `3` enforced invariants).
2. **Strict Zero-Dep YAML Subset & Engine-Owned Validation (A2, Lock 2, Finding #5):**
   - `crates/faro_engine/src/bindings/yaml.rs` parses a strict YAML 1.2 subset into `crate::json::JsonValue`, rejecting fail-closed anchors (`&`), aliases (`*`), merge keys (`<<`), tags (`!`), multi-doc streams (`---`/`...`), tabs, duplicate keys, and nesting > 64 (`E_BINDING_YAML_SYNTAX` with baked-in `line:col` in diagnostic message).
   - Every `file:` path must be a clean forward-slash relative path without leading `/` or `..` (`E_BINDING_INVALID_PATH`), and every `lang` must match `[a-z0-9_]+` (`E_BINDING_INVALID_LANG`).
   - `Catalog::semantic_digest()` and `Catalog::source_digest()` remain strictly invariant under bindings edits (`G7`). `prove_catalog_with_solver` loads & structurally validates `.faro/bindings/*.yaml` when `catalog.catalog_dir.is_some()` and `.faro/bindings/` exists, populating `FullProofReport.bindings: Option<BindingReport>` and appending `E_BINDING_*` diagnostics to `report.diagnostics` so CLI, Studio, and library callers share one path.
3. **Hardened 6-Check Semantics & `G14` / `G6` Honesty (Path A, Lock 3, Findings #1, #3, #4):**
   - **Check #1 (Symbol existence):** Bound `impls[].symbol` must match an extracted symbol (`E_DRIFT_MISSING_SYMBOL`). In `faro_conformance_rust`, single-file `syn` matches bound `(file, symbol)` against file-local AST paths (`[mod::][Type::]fn_name`) by exact match or `::`-delimited suffix, keying the emitted `ExtractedSymbolFacts` by the matched bound `symbol` and emitting `UNKNOWN(ambiguous_symbol)` if `>= 2` definitions in the same file collide.
   - **Check #2 (`deps`/`async_deps`):** Extract shared `pub(crate) fn collect_component_deps(expanded, resolved)` in `check/e1_graph.rs` and reverse-map extracted `deps` **only** against symbols/modules/files bound to *other catalog components* (ignoring external stdlib/framework imports and honoring `G6` many-to-many mappings) → `E_DRIFT_UNDECLARED_DEP`.
   - **Check #3 (Table write authorization):** Check `writes` + `writable_by_components` → `E_DRIFT_UNAUTHORIZED_WRITE`; `dynamic_writes: true` → `UNKNOWN(dynamic_sql)`.
   - **Check #4 (Normative transaction boundaries under `G14`):** Explicitly checks **only normative transactional/atomicity membership** (`transaction(db)` & `[atomic: db_txn(db)]`), never step order or retry loop shapes (`G14`). Distinguishes flow-orchestrator `tx_scopes` (matching bound callee symbols or bound table writes inside vs outside tx, plus forbidding bound `external` ports inside tx → `E_DRIFT_EXTERNAL_IO_IN_TX`) from store helpers receiving a typed tx handle parameter (`in_tx: true`); untyped/dynamic handles or unresolved delegate receivers emit `UNKNOWN(unprovable_tx_scope)`.
   - **Check #5 (Non-PK guarded write predicates):** A `[writes]` port with a `when` guard on `ok` requires at least one **non-PK** `guard_column` (checked against `SchemaSummary::pk_cols`), plus the `stored_in` column when `when` references `.state`, OR an explicit optional `guard_columns: [...]` list on `BindingImpl`. PK-only `WHERE user_id = $2` emits `E_DRIFT_MISSING_WRITE_GUARD`; dynamic SQL emits `UNKNOWN(unprovable_write_guard)`.
   - **Check #6 (Error outcomes & bound tests):** Checks declared `logic_err` tags (honoring `error_map` → `E_DRIFT_MISSING_ERROR_OUTCOME`). Adds `ErrorStyle::Report` (`error_style: report` → honest `UNKNOWN(report_error_style)` for diagnostic-report structs like `faro_engine::check::check_catalog`); `!outcomes_complete` → `UNKNOWN(incomplete_error_extraction)`. Missing bound `tests:` symbol → `E_DRIFT_MISSING_TEST`.
   - **`G6` multi-impl aggregation:** Each `impl` in `BindingEntry.impls` is evaluated against its own `lang`'s `FactsBundle`; `VIOLATED` in any `impl` → `Drifted`; missing extractor for one `lang` → `UNKNOWN(no_extractor:<lang>)` without masking violations in other languages.
4. **Honest `code_sync`, Enforced-Invariant Coverage & `@boundary`-Safe `faro_packet` (Lock 4, Findings #6, #9):**
   - `BindingCoverage` tracks `bound_invariants` / `total_invariants` strictly over **flow-enforced invariants** (matching `E3` vacuity: `8/8` on `faro-self`, `3/3` on `iam-showcase`), plus `design_only_invariants: usize`.
   - `CodeSyncStatus`: `Drifted` > `Unverified` (`0` bindings or `0` verified checks) > `Verified` (`0` `VIOLATED`, `0` `UNKNOWN`, `verified_checks > 0`, `bound_ports == total_ports`, `bound_invariants == total_invariants`) > `Partial`.
   - `query/packet/bindings.rs` loads & validates bindings against `resolved_subject.catalog` (emitting `UNKNOWN(invalid_bindings)` on binding errors or proposal-deleted bound ports), counts `bound_ports` strictly over visible port FQNs in `selection.node_ids`, gates anchors so `@boundary` packets never leak internal implementation symbols, renders `[anchor:...]` in Line mode only when `!= "unbound"`, passes `bound_ports` to `render_checklist_result`, `render_blueprint_result`, AND `render_artifact_summary_result`, and computes header `anchors=bound|partial|unbound` over items with non-empty `src`.
5. **Security, Path Confinement, Subprocess Bounds & Studio Concurrency (Finding #2, #8):**
   - Add `StudioWorkspace::resolve_allowed_dir(&self, target: &str) -> Result<PathBuf, StudioError>` (canonical containment inside `self.allowed_roots` without calling `Catalog::find_dir` → HTTP `403` `E_PATH_DENIED`).
   - `routes_conformance.rs` drops `state.lock_workspace()` before calling `tokio::task::spawn_blocking` for Rust/C# extraction & evaluation.
   - MCP `faro_conformance` checks `RootsState::Pending` → `E_ROOTS_PENDING`, uses `WorkbenchPool::resolve_session` + `effective_roots` (and `McpBackend::Single` root confinement), canonicalizes every joined `facts_files` entry inside `canon_repo_root`, and never accepts client-supplied executable commands.
   - `run_extractor_subprocess` uses quote-aware `split_cmd_argv` (no `sh -c`), `16 MiB` stdout cap (`UNKNOWN(extractor_output_too_large)`), and `30 s` wall-clock host safety valve (`G13` → `UNKNOWN(host_budget)`, `reproducible: false`).
   - `faro_conformance_rust/src/main.rs` is a 5-line wrapper over unit-tested `run_cli`; `faro_studio_core/src/conformance.rs` injects the C# probe command for full `>= 90%` coverage; `RoslynExtractor.cs` fails closed on C# syntax errors (`UNKNOWN(csharp_syntax_error)`) and maintains an intra-class field/constructor-parameter type map for receiver resolution.

### Closed Decisions Table

| Decision | Choice | Status | Why / new facts |
|---|---|---|---|
| `.faro` syntax changes | Zero changes (`crates/faro_syntax` untouched) | Accepted | `G7`: bindings live strictly in `.faro/bindings/*.yaml` sidecars |
| Repo & licensing split | Bindings loader + `FullProofReport.bindings` + `bind>0` + Fact IR + `faro conformance` CLI/MCP in `faro-lang`; Rust (`syn` v2) & C# (Roslyn) extractors + `iam-showcase` fixtures + Studio API in `../faro-studio` | Accepted | User lock A1 + `01-licensing-and-monetization.md` Tier 2 vs Tier 3 + zero-dep `faro_engine` |
| Sidecar format & parser | `.faro/bindings/*.yaml` parsed by zero-dep strict YAML 1.2 subset parser into `JsonValue` with `line:col` errors | Accepted | User lock A2 + `G7`; rejects anchors/aliases/tags/tabs/dup-keys fail-closed |
| Path & lang validation | `file:` clean forward-slash relative path without `..` or leading `/`; `lang` strictly `[a-z0-9_]+` | Accepted | Finding #2: prevents traversal and malformed `FARO_EXTRACTOR_*` env lookups |
| `faro prove` binding validation | Engine-owned inside `prove_catalog_with_solver` (`FullProofReport.bindings: Option<BindingReport>`); `ProofOptions::validate_bindings: bool` (`true` default, `false` for `what_if`/`propose` scratch catalogs); runs independently of `has_static_errors` so YAML errors never abort `E2b`/`E3`; `semantic_digest` invariant | Accepted | User Lock 2 + Finding #5 + Readiness #3: CLI, Studio, and library callers share one path without breaking `what_if`/`propose` port deletions |
| `ErrorStyle` variants | `Result`, `Exception`, `Tuple`, and `Report` (`UNKNOWN(report_error_style)` on diagnostic-report structs like `check_catalog`) | Accepted | User Lock 3 + Finding #3: honest `faro-self` dogfooding without false drift |
| Check #2 (`deps`) | Share `e1_graph::collect_component_deps`; reverse-map only deps matching *other bound catalog components* | Accepted | Path A + Finding #1: zero false positives on stdlib/framework imports |
| Check #4 (`transaction(db)` / `G14`) | Normative tx/atomicity boundaries only (never step order/retries); distinguish flow-orchestrator `tx_scopes` from typed tx-handle store helpers; untyped handles → `UNKNOWN(unprovable_tx_scope)` | Accepted | Path A + Finding #1: preserves `G14` and catches `iam-showcase` dropped-tx mutation |
| Check #5 (`when` write guards) | Require >= 1 **non-PK** `guard_column` (vs `SchemaSummary::pk_cols`), plus `stored_in` for `.state` or binding `guard_columns` override; PK-only `WHERE` → `E_DRIFT_MISSING_WRITE_GUARD` | Accepted | Path A + Finding #1: prevents PK-only `WHERE` false passes on `iam-showcase` |
| `syn` v2 symbol matching | Match bound `(file, symbol)` against file-local AST paths (`[mod::][Type::]fn_name`) by exact or `::`-suffix; key output by bound `symbol`; collisions → `UNKNOWN(ambiguous_symbol)` | Accepted | Path A + Finding #4: works on single-file `syn::parse_file` without crate metadata |
| Invariant coverage & `code_sync` | `BindingCoverage.total_invariants` counts **flow-enforced invariants** (plus separate `design_only_invariants`); `Verified` requires `0` violated, `0` unknown, `>0` verified, `100%` ports & enforced invariants bound | Accepted | User Lock 4 + Finding #9: aligns with `E3` vacuity (`8/8` `faro-self`, `3/3` `iam-showcase`) |
| `faro_packet` parity & `@boundary` | Dedicated `query/packet/bindings.rs`; visible port count only; `@boundary` redacts internal anchors; conditional Line `[anchor:...]`; `render_artifact_summary_result` gets `bound_ports`; `anchors` over non-empty `src`; `UNKNOWN(invalid_bindings)` | Accepted | Path A + Findings #6 & #9: zero privacy leaks, Line/JSON parity, `subject.rs` under LOC cap |
| Confinement & subprocess safety | Studio `resolve_allowed_dir` (`E_PATH_DENIED` `403`) + `spawn_blocking` outside mutex; MCP `E_ROOTS_PENDING` + `resolve_session`/`effective_roots` + canonical `facts_files`; `split_cmd_argv`, `16 MiB` cap, `30 s` `G13` `UNKNOWN(host_budget)` | Accepted | Path A + Finding #2: closes all confinement, RCE, and Tokio blocking hazards |
| Rust & C# extractor builds & coverage | Rust `syn = "2"` (`2.0.119`), 5-line `main.rs` over tested `run_cli`; C# `net8.0` + `<RollForward>Major</RollForward>` + Roslyn `4.14.0` (verified installed locally), syntax diagnostics fail-closed (`UNKNOWN(csharp_syntax_error)`), intra-class receiver type map, injectable Studio probe | Accepted | Path A + Finding #8: offline-buildable, `>= 90%` Studio coverage, graceful degradation without `dotnet` |
| Catalog counts & fixtures | `faro-self`: `37` ports, `10` flows, `8/8` enforced invariants, `8` MCP tools; `iam-showcase`: `10` ports, `2` flows, `3/3` enforced invariants | Accepted | Finding #7: verified directly against `.faro` sources |

---

## 3. Out of Scope (Owned by Post-M7 Milestones)

- **Additional language extractors:** Go (`go/ssa`), TypeScript (TS Compiler API), Python (`ast`/pyright), and Java extractors.
- **Runtime trace conformance (`G8`/`G12`):** OpenTelemetry / structured log replay against the guarded workflow net (set-based conformance over hidden environment outcomes).
- **`FaroExpr` runtime guard codegen (`G3`) & G2 repr overflow verification:** Compiling `FaroExpr` predicates into target-language assertion code or validating host numeric/text representations against IR ranges (`repr` is parsed & preserved on `BindingImpl` for forward compatibility).
- **Faro Studio React UI Conformance Panel:** Visual drift badges, inline binding editor, and interactive code-to-spec jump views in `../faro-studio/ui/`.
- **Whole-program inter-procedural points-to / reflection analysis:** M7b checks intra-file bound handler methods, typed tx handles, and intra-class receiver type maps; reflection, dynamic SQL, or opaque delegates honestly emit `UNKNOWN(reason)`.
- **Multi-repo federated catalogs & SCIP index ingestion:** Binding `symbol` strings are opaque matching keys between `.faro/bindings/*.yaml` and extractor outputs (`G7`).

---

## 4. File Tree (`A` = Add, `M` = Modify, `D` = Delete)

Every new and modified non-test `.rs` file stays comfortably **`<= 870` non-test LOC** (hard cap `<= 1,000`).

### 4.1 `faro-lang` (`M7a` + Docs/Gates)

```text
faro-lang/
├── crates/faro_engine/src/
│   ├── lib.rs                                      M  (export `pub mod bindings; pub mod conformance;`)
│   ├── catalog/
│   │   ├── manifest.rs                             M  (exclude `.faro/bindings` in `collect_faro_paths`)
│   │   ├── overlay.rs                              M  (exclude `.faro/bindings` in `load_disk_entries` & `from_cached_with_overlays`)
│   │   └── mod.rs                                  M  (add `Catalog::bindings_dir()`)
│   ├── check/
│   │   ├── e1_graph.rs                             M  (extract `pub(crate) fn collect_component_deps`)
│   │   └── mod.rs                                  M  (populate `FullProofReport.bindings: Option<BindingReport>` in `prove_catalog_with_solver`)
│   ├── bindings/
│   │   ├── mod.rs                                  A  (~190 LOC: public types, `BindingReport`, `BindingCoverage`, `load_catalog_bindings`)
│   │   ├── yaml.rs                                 A  (~320 LOC: zero-dep strict YAML 1.2 subset parser -> `JsonValue` with `line:col`)
│   │   ├── schema.rs                               A  (~250 LOC: `JsonValue` -> `BindingEntry`/`BindingImpl`/`ErrorStyle::Report`/`guard_columns`/`TestBinding`)
│   │   └── validate.rs                             A  (~240 LOC: validate `ir` FQNs, kinds, duplicates, clean relative paths, `[a-z0-9_]+` lang, enforced-invariant coverage)
│   ├── conformance/
│   │   ├── mod.rs                                  A  (~230 LOC: `ConformanceRequest`, `CodeSyncStatus`, `ConformanceReport`, `run_conformance`)
│   │   ├── facts.rs                                A  (~280 LOC: `schema_version: 1` `FactsBundle` JSON, `split_cmd_argv`, `16 MiB` cap, `30 s` `G13` timeout runner)
│   │   ├── eval.rs                                 A  (~440 LOC: hardened 6-check evaluator: non-PK `WHERE`, `G14` tx scope, bound-comp `deps`, `G6` multi-impl, `ErrorStyle::Report`)
│   │   └── render.rs                               A  (~280 LOC: token-budgeted deterministic line & JSON renderer + `E_BUDGET`)
│   └── query/
│       ├── mod.rs                                  M  (exclude `.faro/bindings` in `collect_disk_fingerprint`)
│       ├── guide/content.rs                        M  (document `faro conformance`, `.faro/bindings/*.yaml`, 8th MCP tool `faro_conformance`)
│       └── packet/
│           ├── mod.rs                              M  (declare `mod bindings;`; update `PacketItem::anchor` doc)
│           ├── bindings.rs                         A  (~170 LOC: `PacketBindingView`, `@boundary`-safe anchor lookup, visible port counting, `UNKNOWN(invalid_bindings)`)
│           ├── subject.rs                          M  (+~15 LOC: build `PacketBindingView` against `resolved_subject.catalog` — stays ~822 LOC)
│           ├── checklist.rs                        M  (resolve `PacketItem.anchor` via `PacketBindingView`)
│           ├── render.rs                           M  (conditional Line `[anchor:...]`, dynamic `bind=B/T` on checklist & artifact summary, `anchors` over non-empty `src`)
│           └── blueprint.rs                        M  (dynamic `bind=B/T` in line & JSON)
├── crates/faro_engine/tests/
│   ├── prove_and_mutants.rs                        M  (update `faro-self` flow count `9 -> 10` and assert `report.bindings` `bind > 0`)
│   └── v02_bindings_and_conformance.rs             A  (YAML strictness, validation, `FullProofReport.bindings`, `@boundary` packet anchors, 6-check drift, `UNKNOWN`, `G6`, determinism)
├── crates/faro_cli/src/
│   ├── lib.rs                                      M  (dispatch `conformance`, update CLI help, update MCP tool count `7 -> 8` + CLI conformance tests)
│   ├── cmd_core.rs                                 M  (pure renderer for `FullProofReport.bindings` in line & JSON — zero validation logic in CLI)
│   ├── cmd_conformance.rs                          A  (~260 LOC: `faro conformance` CLI flags, `--facts`, `--extractor`, `--strict-unknown`, exit codes)
│   └── mcp/
│       ├── schema.rs                               M  (register 8th MCP tool `faro_conformance` with no `extractor` param)
│       ├── parse.rs                                M  (parse `faro_conformance` args with strict validation)
│       └── mod.rs                                  M  (dispatch `faro_conformance` with `E_ROOTS_PENDING`, `resolve_session` + `effective_roots`, canonical `facts_files` confinement)
├── crates/faro_cli/tests/
│   └── mcp_guide_and_multi_root.rs                 M  (update `7 -> 8` tools + `faro_conformance` `E_ROOTS_PENDING`, root confinement, symlink escape & fact-file tests)
├── examples/faro-self/.faro/
│   ├── bindings/rust.yaml                          A  (bind core `Faro::*` ports [`error_style: report` on `check_catalog`, `result` on `Catalog::load`] & all `8` enforced invariants)
│   └── faro/
│       ├── query.faro                              M  (add `ConformanceSummary` + `checkConformance` port)
│       └── host.faro                               M  (add `handleConformance` port + `mcp_conformance_flow` -> `37` ports, `10` flows, `8/8` vacuity)
├── tools/ci/verify_gates.py                        M  (assert `bindings.bound_ports > 0` & `bound_invariants == 8` on `prove:faro-self` + add `conformance:faro-self` determinism entry)
└── learn/src/content/docs/
    ├── reference/cli.md                            M  (document `faro conformance`, `faro prove` & `faro packet` bindings output)
    ├── reference/mcp-tools.md                      M  (document 8th MCP tool `faro_conformance`)
    ├── guides/architecture.md                      M  (document `.faro/bindings/*.yaml` sidecar & Phase-2 conformance flow)
    └── guides/agent-workflow.mdx                   M  (add code-drift conformance verification step)
```

### 4.2 Sibling `../faro-studio` (`M7b`)

```text
../faro-studio/
├── Cargo.toml                                      M  (add `crates/faro_conformance_rust` member + `syn = { version = "2", features = ["full", "visit"] }`)
├── Makefile                                        M  (add `test-conformance-csharp` target probing `dotnet`)
├── crates/faro_conformance_rust/
│   ├── Cargo.toml                                  A  (depends on `faro_engine`, `syn = "2"`)
│   ├── src/
│   │   ├── main.rs                                 A  (~5 LOC: thin wrapper calling `faro_conformance_rust::run_cli` so `llvm-cov >= 90%` stays clean)
│   │   ├── lib.rs                                  A  (~250 LOC: `extract_rust_facts`, `run_cli(args, stdin, stdout, stderr)`, suffix symbol matcher + `UNKNOWN(ambiguous_symbol)`)
│   │   ├── ast_walk.rs                             A  (~360 LOC: `syn::visit::Visit` walking mods, `use`/call deps, fns/impl methods, `struct`/`enum` schemas, `#[test]`/`#[tokio::test]`, `Err(...)` & opaque `Result<_, String>`)
│   │   └── sql_detect.rs                           A  (~280 LOC: tx blocks & typed tx handles, SQL/store writes, `WHERE` guard columns, dynamic SQL -> `UNKNOWN`)
│   └── tests/
│       └── rust_conformance_iam.rs                 A  (clean `iam-showcase` `verified` + 5 negative mutations + dynamic SQL `UNKNOWN` + live `faro-self` dogfooding + `run_cli` tests)
├── tools/faro-conformance-csharp/
│   ├── FaroConformanceCSharp.csproj                A  (`net8.0`, `<RollForward>Major</RollForward>`, `Microsoft.CodeAnalysis.CSharp 4.14.0`)
│   ├── Program.cs                                  A  (CLI entry reading `--repo-root` + bindings JSON stdin, emitting `ConformanceFacts` `schema_version: 1` JSON)
│   ├── RoslynExtractor.cs                          A  (`CSharpSyntaxTree` + syntax diagnostic fail-closed check + intra-class receiver type map + tx/SQL/guard/error/test extraction)
│   └── FactModels.cs                               A  (deterministic sorted DTOs matching `ConformanceFacts` `schema_version: 1`)
├── crates/faro_studio_core/
│   ├── Cargo.toml                                  M  (depend on `faro_conformance_rust`)
│   └── src/
│       ├── lib.rs                                  M  (export `mod conformance;` + add `pub(crate) fn resolve_allowed_dir` — stays ~885 LOC)
│       ├── conformance.rs                          A  (~250 LOC: `StudioWorkspace::prepare_conformance`, `run_conformance_prepared`, injectable C# probe -> `UNKNOWN(no_extractor:csharp)`)
│       └── model/
│           ├── mod.rs                              M  (re-export conformance DTOs)
│           └── conformance.rs                      A  (~190 LOC: `serde` DTOs for `ConformanceRequestDto` / `ConformanceReportDto`)
├── crates/faro_studio_server/
│   ├── src/
│   │   ├── lib.rs                                  M  (mount `POST /api/conformance`)
│   │   └── routes_conformance.rs                   A  (~55 LOC: resolve under lock, drop mutex, `tokio::task::spawn_blocking` extraction/eval)
│   └── tests/
│       └── workbench_api.rs                        M  (add `POST /api/conformance` positive, `403 E_PATH_DENIED`, nested `repo_root`, and drift tests)
└── examples/
    ├── conformance-iam-rust/
    │   ├── faro.toml                               A
    │   ├── .faro/app/security/iam.faro             A  (canonical copy of `iam.faro`, `10` ports / `2` flows / `3` invariants)
    │   ├── .faro/bindings/rust.yaml                A  (binds all `10` ports, `3` schemas, `2` flows, `3` enforced invariants)
    │   └── src/                                    A  (`iam_service.rs`, `stores.rs`, `tests.rs`)
    └── conformance-iam-csharp/
        ├── faro.toml                               A
        ├── .faro/app/security/iam.faro             A
        ├── .faro/bindings/csharp.yaml              A  (binds all `10` ports, `3` schemas, `2` flows, `3` enforced invariants)
        └── src/                                    A  (`IamService.cs`, `IamStores.cs`, `IamServiceTests.cs`)
```

---

## 5. Reuse Map

| Layer | Existing Code Reused | How Extended |
|---|---|---|
| JSON parsing & serialization (`faro_engine`) | `crates/faro_engine/src/json.rs` (`JsonValue`, `parse_json`, `to_json_string`, `to_json_pretty`) | `bindings/yaml.rs` parses strict YAML directly into `JsonValue`; `conformance/facts.rs` parses/emits `FactsBundle`; `conformance/render.rs` uses `crate::query::json_str` & `estimate_tokens`. |
| Catalog discovery & path confinement (`faro_engine`) | `crates/faro_engine/src/catalog/{manifest.rs, mod.rs}` (`collect_faro_paths`, `validate_root_dir`, `sha256_hex`) | Add `Catalog::bindings_dir()` and exclude `.faro/bindings` alongside `.faro/proposals` & `.faro/out`; reuse canonical containment checks for `.faro/bindings/*.yaml` and `repo_root`. |
| Resolution & component `deps` (`faro_engine`) | `crates/faro_engine/src/check/e0_resolve/` (`ResolvedCatalog`, `SchemaSummary::pk_cols`) + `check/e1_graph.rs` + `check/mod.rs` (`prove_catalog_with_solver`) | Extract shared `e1_graph::collect_component_deps`; populate `FullProofReport.bindings` inside `prove_catalog_with_solver`; derive all 6 conformance expectations directly from expanded AST + `ResolvedCatalog`. |
| Subprocess optional-probe idiom (`faro_engine`) | `crates/faro_engine/src/check/smt_solver.rs` (`Z3SubprocessSolver::try_spawn()`) | Mirror spawn-or-`UNKNOWN` pattern with `G13` host-budget timeout & bounded stdout for external conformance extractors. |
| Packet & checklist rendering (`faro_engine`) | `crates/faro_engine/src/query/packet/{subject.rs, checklist.rs, render.rs, blueprint.rs}` | Add `query/packet/bindings.rs`; wire `bound_ports` & `@boundary`-safe anchors into checklist, blueprint, and artifact summary renderers. |
| Multi-root MCP confinement (`faro_engine` / `faro_cli`) | `crates/faro_engine/src/query/pool/mod.rs` (`WorkbenchPool::resolve_session`, `effective_roots`) + `crates/faro_cli/src/mcp/{mod,parse,schema}.rs` | Wire 8th MCP tool `faro_conformance` with `E_ROOTS_PENDING` check, `resolve_session` + `effective_roots`, and canonical `facts_files` confinement. |
| Studio root confinement & routes (`faro-studio`) | `../faro-studio/crates/faro_studio_core/src/lib.rs` (`resolve_allowed_catalog_dir`, `E_PATH_DENIED` `403`) + `diff.rs` + `faro_studio_server/src/routes_diff.rs` | Add `resolve_allowed_dir` for arbitrary allowed `repo_root` directories (without requiring `faro.toml`), mirror `routes_diff.rs` with `spawn_blocking` in `routes_conformance.rs`. |
| Strict YAML parser (`faro_engine`) | `none: searched "yaml", "yml" across crates/faro_engine/src` | Author minimal (~320 LOC) zero-dep strict YAML 1.2 subset parser targeting `JsonValue`. |
| Rust & C# static extractors (`faro-studio`) | `none: searched "syn", "roslyn", "conformance" across ../faro-studio/crates` | Author `crates/faro_conformance_rust` (`syn 2.0.119` already in `../faro-studio/Cargo.lock`) and `tools/faro-conformance-csharp` (Roslyn `4.14.0` + `net8.0` targeting pack verified locally). |

---

## 6. Phased Implementation Steps

### Phase `M7a` — Sidecar Bindings Loader, `bind > 0`, Conformance Fact IR & `faro conformance` (`faro-lang`)

#### Step `M7a.1` — Strict Zero-Dep YAML Parser, `.faro/bindings/*.yaml` Loader & `FullProofReport.bindings`
- Export `pub mod bindings;` in `crates/faro_engine/src/lib.rs`.
- Add `Catalog::bindings_dir(&self) -> Option<PathBuf>` in `catalog/mod.rs`; exclude `.faro/bindings` in `catalog/manifest.rs` (`collect_faro_paths`), `catalog/overlay.rs` (`load_disk_entries` & `from_cached_with_overlays`), and `query/mod.rs` (`collect_disk_fingerprint`).
- Implement `bindings/yaml.rs` (`pub fn parse_yaml_subset(input: &str) -> Result<JsonValue, YamlError>`):
  - Deterministic zero-dep parser for YAML 1.2 subset (block mappings, block sequences incl. `- key: val`, flow `[...]` / `{...}`, `'...'` / `"..."` / plain scalars, `#` comments outside quotes).
  - Fail-closed with `line:col`: rejects `&`, `*`, `<<`, `!`, `---`/`...`, tabs, duplicate mapping keys, nesting > 64 (`E_BINDING_YAML_SYNTAX`).
- Implement `bindings/schema.rs` & `bindings/mod.rs` with full `///` docs on every public item:
  - **Strict YAML schema rules (unknown keys rejected fail-closed with `E_BINDING_SCHEMA_INVALID`):**
    - Top-level keys allowed: `schema_version` (required integer `1`), `bindings` (required sequence of entries).
    - Entry keys allowed: `ir` (required string), `kind` (optional: `component` | `port` | `schema` | `flow` | `invariant`), `impls` (optional sequence), `tests` (optional sequence). At least one of `impls` or `tests` must be non-empty (both omitted/empty → `E_BINDING_SCHEMA_INVALID`).
    - `impls[]` keys allowed: `lang` (required `[a-z0-9_]+`), `file` (required clean relative path), `symbol` (required non-empty string), `error_style` (optional: `result` | `exception` | `tuple` | `report`), `granularity` (optional: `one_to_one` | `many_to_one` | `one_to_many`), `guard_columns` (optional string list), `error_map` (optional string→string map), `repr` (optional string→string map).
    - `tests[]` keys allowed: `lang` (required `[a-z0-9_]+`), `file` (required clean relative path), `symbol` (required non-empty string), `scenario` (optional string).
  - `pub enum BindingTargetKind { Component, Port, Schema, Flow, Invariant }`
  - `pub enum ErrorStyle { Result, Exception, Tuple, Report }`
  - `pub enum BindingGranularity { OneToOne, ManyToOne, OneToMany }`
  - `pub struct BindingImpl { pub lang: String, pub file: String, pub symbol: String, pub error_style: Option<ErrorStyle>, pub granularity: Option<BindingGranularity>, pub guard_columns: Vec<String>, pub error_map: BTreeMap<String, String>, pub repr: BTreeMap<String, String> }`
  - `pub struct TestBinding { pub lang: String, pub file: String, pub symbol: String, pub scenario: Option<String> }`
  - `pub struct BindingEntry { pub ir: String, pub kind: Option<BindingTargetKind>, pub impls: Vec<BindingImpl>, pub tests: Vec<TestBinding>, pub source_file: String }`
  - `pub struct BindingCoverage { pub bound_ports: usize, pub total_ports: usize, pub bound_invariants: usize, pub total_invariants: usize, pub design_only_invariants: usize, pub bound_tests: usize }`
  - `pub struct BindingReport { pub files: Vec<String>, pub coverage: BindingCoverage }`
  - `pub struct BindingSet { pub files: Vec<String>, pub entries: BTreeMap<String, BindingEntry>, pub diagnostics: Vec<(String, Diagnostic)> }`
  - `pub fn load_catalog_bindings(catalog: &Catalog) -> BindingSet` (canonical containment inside `<catalog_dir>/.faro/bindings/`, sorted lexicographically; empty if dir absent).
- Implement `bindings/validate.rs`:
  - `pub fn validate_bindings(expanded: &Catalog, resolved: &ResolvedCatalog, bindings: &mut BindingSet) -> BindingCoverage`
  - Enforces: `E_BINDING_YAML_SYNTAX`, `E_BINDING_SCHEMA_INVALID`, `E_BINDING_INVALID_PATH` (rejects leading `/`, `..`, `\`, NUL), `E_BINDING_INVALID_LANG` (requires `[a-z0-9_]+`), `E_BINDING_DUPLICATE_ENTRY`, `E_BINDING_UNKNOWN_TARGET`, `E_BINDING_KIND_MISMATCH`. Bakes `line:col` into every diagnostic message.
  - Computes `total_invariants` strictly over **flow-enforced invariants** (union of `[enforces: ...]` across catalog flows) and populates `design_only_invariants` separately.
- Wire into `crates/faro_engine/src/check/{mod.rs, e3/mod.rs}` & `query/{what_if/eval.rs, propose/workflow.rs}`:
  - Add `pub validate_bindings: bool` to `ProofOptions` (`true` in `ProofOptions::default()`; explicitly set to `false` in `what_if/eval.rs` and `propose/workflow.rs` scratch evaluations so deleting/renaming a bound port in a speculative `what-if` or `propose` never falsely triggers `VIOLATED` via disk `E_BINDING_UNKNOWN_TARGET`).
  - Add `pub bindings: Option<BindingReport>` to `FullProofReport`.
  - In `prove_catalog_with_solver`, compute binding validation **independently of `has_static_errors`** (never short-circuiting `E2b`/`E3` if a sidecar YAML has an error; populating `bindings` on both return paths when `options.validate_bindings && catalog.catalog_dir.is_some()` and `.faro/bindings/` exists, then appending binding diagnostics to `diagnostics`).
  - Keep `crates/faro_cli/src/cmd_core.rs` (`run_prove`) as a pure renderer: emit `bindings: ports=B/T, invariants=BI/TI, tests=NT (code_sync=unverified)` in Line mode when `report.bindings.is_some()` and a flat JSON object `"bindings": {"files":[...],"bound_ports":N,"total_ports":N,"bound_invariants":N,"total_invariants":N,"design_only_invariants":N,"bound_tests":N,"code_sync":"unverified"}` in `--format json` when present.

#### Step `M7a.2` — `@boundary`-Safe `bind > 0` & Anchor Integration in `faro packet`
- Add `crates/faro_engine/src/query/packet/bindings.rs` (`PacketBindingView`):
  - Loads & validates `.faro/bindings/*.yaml` against `resolved_subject.catalog` (`expanded` + `resolved`) when `session.workspace_dir()` exists.
  - If binding validation emits errors (e.g., invalid YAML or a pending proposal removed a bound port), pushes an honesty `UNKNOWN(invalid_bindings): ...` item rather than silently showing `bind=0/N`.
  - Builds a flat `BTreeSet<String>` of canonical port FQNs (`format!("{ns}::{comp}.{port}")`) from 3-level `ResolvedCatalog::ports` (`BTreeMap<ns, BTreeMap<comp, BTreeMap<port, PortSummary>>>`). Counts `bound_ports` over port FQNs in `selection.node_ids` matching `selection.total_ports` (guaranteeing `bound_ports <= selection.total_ports`), while **redacting `anchor` to `"unbound"`** for any `boundary_only_node` or non-public cross-boundary symbol (preventing internal implementation symbol leaks across `@boundary`!).
  - Resolves per-item `anchor` for each `PacketItem`: returns `"unbound"` if `item.src` is empty or redacted; otherwise formats deterministically sorted `"<lang>:<symbol>"` (comma-joined if multiple).
- Wire into `query/packet/{mod,subject,checklist,render,blueprint}.rs`:
  - Pass `bound_ports: usize` (keeping `PacketResult`'s existing public struct fields intact and updating the inline unit tests in `render.rs:699` and `blueprint.rs:312`) into `render_checklist_result`, `render_blueprint_result`, AND `render_artifact_summary_result`.
  - In `render_checklist_result` Line mode, format each item as `{id:<3} [{kind:<6}] {text}{src_sfx}{anchor_sfx}{test_sfx}`, where `anchor_sfx` is ` [anchor:{anchor}]` **only when `it.anchor != "unbound"`** (omitted when `"unbound"`, preserving exact unbound formatting & token budgets).
  - Compute header `anchors` (`"bound"` | `"partial"` | `"unbound"`) **inside `render_checklist_result`'s budget loop over the post-truncation `items` with `!it.src.is_empty()`** (consistent with `items={}`).

#### Step `M7a.3` — Language-Neutral Conformance Fact IR, Locked Wire Schemas & Hardened 6-Check Evaluator (`crates/faro_engine/src/conformance/`)
- Extract `pub(crate) fn collect_component_deps(expanded: &Catalog, resolved: &ResolvedCatalog) -> BTreeMap<String, BTreeSet<String>>` in `check/e1_graph.rs`.
- Export `pub mod conformance;` in `crates/faro_engine/src/lib.rs` with full `///` docs on all public types/functions.
- **Locked Cross-Repo Wire Schemas (`conformance/facts.rs`):**
  1. **Extractor stdin JSON (`bindings_json`, pre-filtered to the target `lang`):**
     ```json
     {
       "schema_version": 1,
       "lang": "rust",
       "entries": [
         {
           "ir": "App::Security::Iam::user_accounts.update_password_guarded",
           "kind": "port",
           "impls": [{"file": "src/stores.rs", "symbol": "stores::UserAccounts::update_password_guarded", "error_style": "result", "granularity": "one_to_one", "guard_columns": ["security_stamp"]}],
           "tests": []
         }
       ]
     }
     ```
  2. **`FactsBundle` (`schema_version: 1`) stdout / `--facts` JSON:**
     ```json
     {
       "schema_version": 1,
       "extractor": {"lang": "rust", "tool": "faro-conformance-rust", "version": "0.2.0"},
       "file_unknowns": {"src/Broken.cs": ["csharp_syntax_error"]},
       "symbols": [
         {
           "symbol": "IamShowcase.IamService.RotatePasswordAsync",
           "file": "src/IamService.cs",
           "kind": "method",
           "deps": ["IamShowcase.UserAccounts"],
           "tx_scopes": [{"kind": "db_txn", "calls": ["..."], "writes": ["users"], "external_calls": [], "unresolved_callees": []}],
           "outside_tx_calls": ["..."],
           "outside_tx_writes": [],
           "writes": [{"table": "users", "in_tx": true, "guarded": true, "guard_columns": ["user_id", "security_stamp"]}],
           "dynamic_writes": false,
           "error_outcomes": ["AccountRotated", "StaleSecurityStamp"],
           "outcomes_complete": true,
           "unknowns": []
         }
       ],
       "tests": [{"symbol": "IamShowcase.Tests.IamServiceTests.ConcurrentRotationRejectsStaleStamp", "file": "src/IamServiceTests.cs", "kind": "fact"}]
     }
     ```
     (`symbols[].kind` accepts `"fn" | "method" | "struct" | "enum" | "class" | "record" | "schema" | "module"`; `file_unknowns` maps repo-relative file paths to file-level extractor unknowns such as `"csharp_syntax_error"` or `"rust_syntax_error"`, causing every obligation bound to that file to emit `UNKNOWN(<code>)` rather than silent pass or false missing-symbol drift!)
  3. **`faro conformance --format json` envelope:**
     - Normal result: `{"hdr":{"dom":"...","digest":"...","tok":[used,cap],"code_sync":"verified|partial|unverified|drifted","bind_ports":[B,T],"bind_inv":[BI,TI],"truncated":N},"summary":{"checked":N,"ok":N,"violated":N,"unknown":N,"design_only_invariants":N,"bound_tests":N,"files":[...]},"findings":[{"code":"...","verdict":"violated|unknown","unknown_reason":null|"...","ir":"...","lang":"...","file":"...","symbol":"...","message":"...","reproducible":true|false}]}`
     - Budget / load error: `{"hdr":{"dom":"...","digest":"...","tok":[used,cap],"code_sync":"unverified","truncated":0},"error":{"code":"E_BUDGET|E_CATALOG_LOAD|E_BINDING_*","msg":"..."}}` (setting `ConformanceReport.budget_error = true` on `E_BUDGET` for MCP `isError`).
- Implement `conformance/facts.rs`:
  - `ExtractorMeta`, `ExtractedWrite`, `ExtractedTxScope`, `ExtractedSymbolFacts`, `ExtractedTestFacts`, `FactsBundle` (`schema_version: 1`, `BTreeMap` keyed by `symbol`, plus `file_unknowns: BTreeMap<String, Vec<String>>`).
  - `pub fn parse_facts_bundle(json_src: &str) -> Result<FactsBundle, String>`, `pub fn facts_bundle_to_json(bundle: &FactsBundle) -> JsonValue`, and `pub fn build_extractor_stdin_json(lang: &str, bindings: &BindingSet, resolved: &ResolvedCatalog) -> String`.
  - `pub fn split_cmd_argv(cmd: &str) -> Result<Vec<String>, String>` (quote-aware argv splitter, zero `sh -c`).
  - `pub fn run_extractor_subprocess(cmd_spec: &str, repo_root: &Path, bindings_json: &str, timeout_secs: u64) -> Result<FactsBundle, ExtractorError>` with `MAX_EXTRACTOR_STDOUT_BYTES = 16 * 1024 * 1024` (`ExtractorError::OutputTooLarge`), `DEFAULT_EXTRACTOR_TIMEOUT_SECS = 30` (`ExtractorError::HostBudget` → `G13` `UNKNOWN(host_budget)` with `reproducible: false`), and `ExtractorError::Unavailable` (`UNKNOWN(no_extractor:<lang>)`).
- Implement `conformance/eval.rs`:
  - `pub enum CodeSyncStatus { Unverified, Partial, Verified, Drifted }`
  - `pub enum ObligationVerdict { Verified, Violated, Unknown(String) }`
  - `pub struct ConformanceFinding { pub code: String, pub verdict: ObligationVerdict, pub ir: String, pub lang: String, pub file: String, pub symbol: String, pub message: String, pub reproducible: bool }`
  - `pub fn evaluate_conformance(catalog: &Catalog, bindings: &BindingSet, coverage: &BindingCoverage, bundles: &BTreeMap<String, FactsBundle>, unavailable_extractors: &BTreeMap<String, (String, bool)>) -> ConformanceReport`
  - Implements all 6 hardened checks deterministically (`BTreeMap`/`BTreeSet`) per Finding #1/#3/#4 + `G6` multi-impl aggregation + honest 4-state `CodeSyncStatus` rollup:
    - **`Schema` & `Component` bindings:** Checked for Check #1 symbol existence (matching `struct`/`enum`/`class`/`record`/`schema`/`module` symbols in `FactsBundle.symbols`), and supply the table-name (`db.schema -> symbol`) & component-symbol (`comp -> symbols/files`) lookup maps used by Checks #2, #3, #4, and #5.
    - **`Flow` vs target `Port` resolution in Check #4:** Prefers the `flow` binding's `impls`, falling back to the flow's target `port` binding if no explicit `flow` binding exists, and deduplicates when both bind the same `(lang, file, symbol)` so checks never double-count.
- Implement `conformance/render.rs` & `conformance/mod.rs`:
  - Token-budgeted line & JSON renderer (`MIN_CONFORMANCE_TOKENS = 80`, `MIN_CONFORMANCE_JSON_TOKENS = 160`, `DEFAULT_CONFORMANCE_TOKENS = 2000`, `E_BUDGET` guard, priority `VIOLATED` → `UNKNOWN` → summary).

#### Step `M7a.4` — `faro conformance` CLI, 8th MCP Tool `faro_conformance`, `faro-self` Dogfooding & Tests
- Add `crates/faro_cli/src/cmd_conformance.rs` and wire `conformance` in `crates/faro_cli/src/lib.rs`:
  - Flags: `[catalog_dir]`, `--repo-root <dir>`, `--facts <file>...`, `--extractor <lang>=<cmd>...`, `--strict-unknown`, `--max-tokens <N>`, `--format line|json`.
  - Reads optional `FARO_EXTRACTOR_<UPPER_LANG>` (only for validated `[a-z0-9_]+` langs when not overridden by `--extractor`).
  - Exits `1` on `Drifted`, load/binding errors, invalid args, or (`--strict-unknown` && `unknown > 0`); `0` otherwise.
- Wire 8th MCP tool `faro_conformance` in `crates/faro_cli/src/mcp/{schema.rs, parse.rs, mod.rs}`:
  - Schema properties: `catalog?`, `repo_root?`, `facts_files?`, `max_tokens?`, `format?` (**zero** `extractor` parameter).
  - Checks `self.roots_state == RootsState::Pending` → `E_ROOTS_PENDING` first; resolves catalog via `WorkbenchPool::resolve_session` (or single session); validates `repo_root` via canonical containment in `pool.effective_roots()` (or single-session root); canonicalizes every joined `facts_files` entry asserting `canon_file.starts_with(&canon_repo_root)` before reading. `isError = res.budget_error || pool_error`.
- Update `crates/faro_engine/src/query/guide/content.rs`.
- Dogfood `examples/faro-self/`:
  - Add `examples/faro-self/.faro/bindings/rust.yaml` (`error_style: report` on `check_catalog`, `error_style: result` on `Catalog::load` & `parse_manifest`, all `8` enforced invariants bound to real `crates/faro_engine/tests/` tests).
  - Add `ConformanceSummary`, `checkConformance`, `handleConformance`, and `mcp_conformance_flow` in `examples/faro-self/.faro/faro/{query,host}.faro` (`37` ports, `10` flows, `8/8` vacuity, `0` warnings).
  - Update `crates/faro_engine/tests/prove_and_mutants.rs` (`9 -> 10` flows + assert `report.bindings` `bind > 0`) and `crates/faro_cli/{src/lib.rs, tests/mcp_guide_and_multi_root.rs}` (`7 -> 8` MCP tools).
- Add `crates/faro_engine/tests/v02_bindings_and_conformance.rs` and pass `make verify-gates` (`>= 90%` coverage).

---

### Phase `M7b` — Commercial C# (Roslyn) & Rust (`syn` v2) Extractors, `iam-showcase` Fixtures & Studio API (`../faro-studio`)

#### Step `M7b.1` — Rust `syn` v2 Static Extractor (`../faro-studio/crates/faro_conformance_rust`)
- Add `crates/faro_conformance_rust` to `../faro-studio/Cargo.toml` with `syn = { version = "2", features = ["full", "visit"] }` (`2.0.119`, already in `Cargo.lock`) and `faro_engine`.
- Make `src/main.rs` a 5-line wrapper delegating to `faro_conformance_rust::run_cli(args, stdin, stdout, stderr)` so `../faro-studio`'s `>= 90%` `cargo llvm-cov` gate covers all CLI logic.
- Implement `src/lib.rs`, `src/ast_walk.rs`, and `src/sql_detect.rs`:
  - Walks only bound `lang == "rust"` files strictly canonicalized inside `repo_root` (if `syn::parse_file` fails, records `file_unknowns[file] = ["rust_syntax_error"]`).
  - Matches bound `(file, symbol)` entries against file-local AST paths (`[mod::][Type::]fn_name`, plus `ItemStruct`/`ItemEnum`/`ItemMod` for `schema`/`component` bindings) by exact match or `::`-delimited suffix; keys emitted `ExtractedSymbolFacts` by the bound `symbol` (emitting `unknowns: ["ambiguous_symbol"]` if `>= 2` definitions collide).
  - Extracts `use`/receiver deps, `#[test]`/`#[tokio::test]`/`#[async_std::test]` functions, tx scopes (closure/block helpers + typed tx-handle parameters recognizing `in_tx: true`, reserving `UNKNOWN(unprovable_tx_scope)` for untyped/dynamic handles), literal SQL/store writes + `WHERE` guard columns (`dynamic_writes: true` on `format!`/non-literal SQL), and `Err(Type::Variant)` outcomes (explicitly marking opaque `Result<_, String>` / `Box<dyn Error>` / non-enum `Err(...)` expressions as `outcomes_complete: false` → honest `UNKNOWN(incomplete_error_extraction)` so `faro-self`'s `Catalog::load` and `parse_manifest` never falsely drift).

#### Step `M7b.2` — C# Roslyn Static Extractor (`../faro-studio/tools/faro-conformance-csharp/`)
- Create `FaroConformanceCSharp.csproj` (`<TargetFramework>net8.0</TargetFramework>`, `<RollForward>Major</RollForward>`, `<PackageReference Include="Microsoft.CodeAnalysis.CSharp" Version="4.14.0" />`).
- Implement `Program.cs`, `RoslynExtractor.cs`, `FactModels.cs`:
  - Canonicalizes every bound `file` inside `repo_root`; parses via `CSharpSyntaxTree.ParseText`; checks `tree.GetDiagnostics()` for `DiagnosticSeverity.Error` and records `file_unknowns[file] = ["csharp_syntax_error"]` (fail-closed `UNKNOWN(csharp_syntax_error)`).
  - Extracts `class`/`record`/`struct` type declarations (for `schema`/`component` bindings) and `Namespace.Type.Method` declarations, building an intra-class field/constructor-parameter type map (`_userAccounts -> UserAccounts`) so `_userAccounts.UpdatePasswordGuardedAsync(...)` resolves deterministically to `IamShowcase.UserAccounts.UpdatePasswordGuardedAsync` without requiring MSBuild/`SemanticModel` (recording unresolved dynamic/delegate calls in `tx_scopes[].unresolved_callees` → `UNKNOWN(unprovable_tx_scope)`).
  - Extracts `BeginTransaction[Async]`/`TransactionScope` scopes (including C# 8 `using var tx = ...` declaration scopes), typed tx-handle helper methods (`IDbTransaction` / `SqlTransaction` / `NpgsqlTransaction`), SQL/EF writes + `WHERE` guard columns (`dynamic_writes: true` on interpolated/non-literal SQL), error outcomes (`throw new <Tag>Exception`, `Error.<Tag>`, `Result.Fail("<Tag>")`), and `[Fact]`/`[Theory]`/`[Test]`/`[TestMethod]` test methods.

#### Step `M7b.3` — Thin Studio Orchestrator, Non-Blocking `POST /api/conformance` & Canonical `iam-showcase` Fixtures
- Add `pub(crate) fn resolve_allowed_dir(&self, target: &str) -> Result<PathBuf, StudioError>` in `../faro-studio/crates/faro_studio_core/src/lib.rs` (canonical directory containment inside `self.allowed_roots` without calling `Catalog::find_dir` → HTTP `403` `E_PATH_DENIED`).
- Add `../faro-studio/crates/faro_studio_core/src/{model/conformance.rs, conformance.rs}` with locked DTO & orchestrator contracts:
  - `ConformanceRequestDto { pub catalog: Option<String>, pub repo_root: Option<String> }` (`catalog` defaults to active catalog dir; `repo_root` defaults to resolved `catalog_dir`).
  - `ConformanceFindingDto { pub code: String, pub verdict: String, pub unknown_reason: Option<String>, pub ir: String, pub lang: String, pub file: String, pub symbol: String, pub message: String, pub reproducible: bool }`
  - `ConformanceReportDto { pub catalog: String, pub semantic_digest: String, pub code_sync: String, pub bound_ports: usize, pub total_ports: usize, pub bound_invariants: usize, pub total_invariants: usize, pub design_only_invariants: usize, pub bound_tests: usize, pub checked: usize, pub ok: usize, pub violated: usize, pub unknown: usize, pub binding_files: Vec<String>, pub binding_diagnostics: Vec<String>, pub extractors: BTreeMap<String, String>, pub findings: Vec<ConformanceFindingDto> }` (HTTP `200 OK` even when `code_sync == "drifted"` or `binding_diagnostics` is non-empty so Studio UI displays drift/binding errors cleanly; HTTP `400` on catalog load failure; HTTP `403 E_PATH_DENIED` on root escape).
  - `pub struct PreparedConformance { pub catalog_dir: PathBuf, pub repo_root: PathBuf }`
  - `StudioWorkspace::prepare_conformance(&self, req: &ConformanceRequestDto) -> Result<PreparedConformance, StudioError>` (runs under workspace mutex: resolves `catalog` via `resolve_allowed_catalog_dir` and `repo_root` via `resolve_allowed_dir`).
  - `pub fn run_conformance_prepared(prepared: &PreparedConformance, csharp_cmd_override: Option<&str>) -> Result<ConformanceReportDto, StudioError>` (runs outside mutex inside `tokio::task::spawn_blocking`: loads catalog & bindings, runs Rust `syn` in-process, probes C# Roslyn via `csharp_cmd_override` / `FARO_CONFORMANCE_CSHARP_CMD` / built DLL degrading to `UNKNOWN(no_extractor:csharp)` when absent, and calls `faro_engine::conformance::evaluate_conformance`).
- Mount `POST /api/conformance` in `../faro-studio/crates/faro_studio_server/src/{routes_conformance.rs, lib.rs}` releasing `state.lock_workspace()` before calling `tokio::task::spawn_blocking`.
- Add canonical C# & Rust `iam-showcase` fixtures (`../faro-studio/examples/conformance-iam-csharp/`, `../faro-studio/examples/conformance-iam-rust/` — all `10` ports, `3` schemas, `2` flows, `3` enforced invariants bound).
- Add integration tests (`rust_conformance_iam.rs`, `workbench_api.rs`, `Makefile` `test-conformance-csharp`) proving clean `verified`, live `faro-self` dogfooding (`0` violated), all 5 negative drift mutations (`drifted`, `exit 1`), dynamic SQL `UNKNOWN(dynamic_sql)` (`partial`), and `403 E_PATH_DENIED` confinement.
- Update `tools/ci/verify_gates.py` and `learn/` docs (`cli.md`, `mcp-tools.md`, `architecture.md`, `agent-workflow.mdx`):
  - In `check_examples`: when `rel == "examples/faro-self"`, assert `payload["bindings"]["bound_ports"] > 0` and `payload["bindings"]["bound_invariants"] == 8` (alongside existing `errors == 0`, `warnings == 0`, `killed == total`).
  - In `emit_determinism_manifest`: write an inline deterministic JSON fixture (`tmp_root / "faro_self_facts.json"`) and run `faro conformance` with `--facts`, verifying `faro conformance` never echoes `--facts` or `--repo-root` absolute paths into stdout/JSON so `assert_no_temp_leak` stays green.

---

## 7. Must-Fail Matrix (Blocking Tests — 8 Rows)

| # | Test Case | Expected Failure / Behavior | Where Tested |
|---|---|---|---|
| 1 | **Strict YAML fail-closed, `lang` & path traversal rejection** | `.faro/bindings/*.yaml` containing `&a`, duplicate key, tab indent, invalid `lang: "rust;rm"`, or `file: ../secret.rs` fails with `E_BINDING_YAML_SYNTAX` / `E_BINDING_INVALID_LANG` / `E_BINDING_INVALID_PATH` (with `line:col`). | `crates/faro_engine/tests/v02_bindings_and_conformance.rs` |
| 2 | **Engine-owned `faro prove` binding validation & unbound backwards-compat** | Unknown `ir` FQN fails `prove_catalog` with `E_BINDING_UNKNOWN_TARGET`; unbound catalogs (`acme-platform`, `webhook-showcase`) keep exact `bind=0/N`, `anchors=unbound`, `code_sync=unverified`, zero `[anchor:...]`, and invariant `semantic_digest()`. | `v02_bindings_and_conformance.rs` + `crates/faro_cli/src/lib.rs` |
| 3 | **Dropped `transaction(iam_db)` scope (Rust & C#)** | Moving `update_password_guarded` / `revoke_user_sessions` outside the tx block in `iam-showcase` flips `code_sync` from `verified` → `drifted` with `E_DRIFT_MISSING_TX_SCOPE` (`exit 1`). | `../faro-studio/crates/faro_conformance_rust/tests/rust_conformance_iam.rs` + `test-conformance-csharp` |
| 4 | **Unauthorized table write (`writable_by_components`) (Rust & C#)** | Writing to `users` inside `session_store` / `revoke_user_sessions` emits `E_DRIFT_UNAUTHORIZED_WRITE` (`drifted`, `exit 1`). | `rust_conformance_iam.rs` + `test-conformance-csharp` |
| 5 | **PK-only `WHERE` (dropped `security_stamp` guard) & missing error (Rust & C#)** | Mutating `UPDATE users ... WHERE user_id = $2 AND security_stamp = $3` to PK-only `WHERE user_id = $2` emits `E_DRIFT_MISSING_WRITE_GUARD`; removing `StaleSecurityStamp` emits `E_DRIFT_MISSING_ERROR_OUTCOME` (`drifted`, `exit 1`). | `rust_conformance_iam.rs` + `test-conformance-csharp` |
| 6 | **Deleted bound invariant race test (Rust & C# + `faro-self`)** | Renaming or deleting a test bound in `tests:` emits `E_DRIFT_MISSING_TEST` (`drifted`, `exit 1`). | `v02_bindings_and_conformance.rs` + `rust_conformance_iam.rs` + `test-conformance-csharp` |
| 7 | **Honest `UNKNOWN` on dynamic SQL, `ErrorStyle::Report`, & absent C# extractor** | Dynamic SQL → `UNKNOWN(dynamic_sql)` (`partial`); `ErrorStyle::Report` → `UNKNOWN(report_error_style)` (`partial`, zero false drift on `faro-self`); missing C# extractor → `UNKNOWN(no_extractor:csharp)` without failing Rust-only `make ci`. | `v02_bindings_and_conformance.rs` + `rust_conformance_iam.rs` + `workbench_api.rs` |
| 8 | **MCP, `@boundary`, & Studio confinement (`E_ROOTS_PENDING` / `E_OUTSIDE_ROOTS` / `E_PATH_DENIED`)** | `faro_conformance` MCP enforces `E_ROOTS_PENDING`, canonical `repo_root` & `facts_files` symlink confinement; `@boundary` packets never leak internal anchors; Studio `POST /api/conformance` returns `403 E_PATH_DENIED` on escape and accepts nested `catalog` + parent `repo_root` via `resolve_allowed_dir`. | `crates/faro_cli/tests/mcp_guide_and_multi_root.rs` + `v02_bindings_and_conformance.rs` + `../faro-studio/crates/faro_studio_server/tests/workbench_api.rs` |

### Non-Blocking Nice-to-Have Tests
- Byte-identical stdout/JSON determinism across repeated `faro conformance` runs with shuffled YAML key order / multiple `.faro/bindings/*.yaml` files.
- `faro conformance --strict-unknown` returning exit `1` when `code_sync=partial` due to `UNKNOWN(dynamic_sql)`.
- `G13` extractor timeout (`timeout_secs: 1` against a slow mock script) emitting `UNKNOWN(host_budget)` with `reproducible: false`.

---

## 8. Edge Cases & Soundness Risks

| Risk / Edge Case | Why It Matters | Mitigation |
|---|---|---|
| **PK-only `WHERE` false-pass on guarded writes** | `UPDATE users SET password_hash = $1 WHERE user_id = $2` has a `WHERE` clause yet drops optimistic concurrency. | Check #5 compares `guard_columns` against `SchemaSummary::pk_cols`, requiring >= 1 non-PK guard column (or `stored_in` / binding `guard_columns` override); PK-only `WHERE` emits `E_DRIFT_MISSING_WRITE_GUARD`. |
| **False-pass on unprovable static code (dynamic SQL, untyped tx handle, C# syntax error)** | Silencing unresolvable code as `VERIFIED` violates `G9`. | Emit `UNKNOWN(dynamic_sql)`, `UNKNOWN(unprovable_tx_scope)`, `UNKNOWN(unprovable_write_guard)`, `UNKNOWN(incomplete_error_extraction)`, `UNKNOWN(ambiguous_symbol)`, `UNKNOWN(csharp_syntax_error)`, or `UNKNOWN(report_error_style)` — downgrading `code_sync` to `partial`/`unverified`. |
| **`@boundary` anchor leakage & pending proposal drift in `faro_packet`** | Exposing internal Rust/C# symbol paths on boundary-hidden nodes breaks encapsulation; proposal deletions could crash packet generation. | `query/packet/bindings.rs` redacts anchors on `boundary_only_nodes`/non-public items and validates bindings against `resolved_subject.catalog`, surfacing proposal drift as `UNKNOWN(invalid_bindings)`. |
| **Blocking Tokio / holding workspace mutex during `dotnet` extraction** | Holding `std::sync::Mutex` across blocking subprocess I/O stalls all Studio HTTP requests. | `routes_conformance.rs` drops `state.lock_workspace()` immediately after `prepare_conformance` and runs extraction/evaluation inside `tokio::task::spawn_blocking`. |
| **MCP command injection or symlink escape in `facts_files`** | Untrusted MCP inputs must never execute arbitrary binaries or read outside workspace roots. | MCP schema omits `extractor`; `facts_files` entries are canonicalized after joining `repo_root` and rejected if escaping `canon_repo_root`; `split_cmd_argv` never invokes a shell. |
| **Cross-OS determinism & `verify_gates.py` temp-dir isolation** | Temp dir copies `examples/` without `crates/`; OS path separators or `HashMap` could break SHA-256 parity. | `prove_catalog_with_solver` checks bindings structurally inside `catalog_dir` only; `BTreeMap`/`BTreeSet` everywhere; `/` path normalization; `verify_gates.py` tests `conformance:faro-self` with a temp-local `--facts` bundle and asserts zero temp-path leaks. |

---

## 9. Step 7b Consistency Pass & Contract Checklist (`GO`)

| Slot | Lock | Status |
|---|---|---|
| **Grammar / AST / IR** | Zero `.faro` syntax/formatter/Core Kernel changes (`crates/faro_syntax` untouched). Sidecar `.faro/bindings/*.yaml` (`schema_version: 1`, unknown keys fail-closed) parsed into `JsonValue`; locked extractor stdin `bindings_json` + `ConformanceFacts` (`schema_version: 1`, `file_unknowns`, `symbols`, `tests`) wire schemas in `faro_engine::conformance::facts`. | `Accepted` |
| **Determinism & bounds** | `BTreeMap`/`BTreeSet` everywhere; `/` path normalization; YAML nesting cap `64`; stdout cap `16 MiB` (`UNKNOWN(extractor_output_too_large)`); `G13` host safety-valve timeout `30 s` (`UNKNOWN(host_budget)`, `reproducible: false`); explicit `UNKNOWN(dynamic_sql \| unprovable_tx_scope \| unprovable_write_guard \| incomplete_error_extraction \| report_error_style \| ambiguous_symbol \| rust_syntax_error \| csharp_syntax_error \| no_extractor:<lang> \| invalid_bindings)`. | `Accepted` |
| **Diagnostics & provenance** | Exact codes: `E_BINDING_YAML_SYNTAX`, `E_BINDING_SCHEMA_INVALID`, `E_BINDING_INVALID_PATH`, `E_BINDING_INVALID_LANG`, `E_BINDING_DUPLICATE_ENTRY`, `E_BINDING_UNKNOWN_TARGET`, `E_BINDING_KIND_MISMATCH`; `E_DRIFT_MISSING_SYMBOL`, `E_DRIFT_UNDECLARED_DEP`, `E_DRIFT_UNAUTHORIZED_WRITE`, `E_DRIFT_MISSING_TX_SCOPE`, `E_DRIFT_EXTERNAL_IO_IN_TX`, `E_DRIFT_MISSING_WRITE_GUARD`, `E_DRIFT_MISSING_ERROR_OUTCOME`, `E_DRIFT_MISSING_TEST`. All `E_BINDING_*` bake `line:col`; `OriginSpan`/`E_PATTERN_OWNED` unaffected. | `Accepted` |
| **CLI & MCP contract** | CLI `faro conformance [dir] [--repo-root] [--facts]... [--extractor <lang>=<cmd>]... [--strict-unknown] [--max-tokens] [--format line\|json]` (`MIN=80/160`, `DEFAULT=2000`, exit `1` on `Drifted`); 8th MCP tool `faro_conformance` (confined via `E_ROOTS_PENDING` + `resolve_session`/`effective_roots` + canonical `facts_files`, zero `extractor` param, `isError = budget_error \|\| pool_error`); Line/JSON parity on `faro prove`, `faro packet` (conditional `[anchor:...]`, `bind=B/T`, `anchors`), and `faro conformance`; Studio `POST /api/conformance` (`resolve_allowed_dir` `403 E_PATH_DENIED`, `spawn_blocking`). | `Accepted` |
| **Self-model & examples** | `examples/faro-self` updated to `37` ports, `10` flows (`+mcp_conformance_flow`), `8/8` enforced invariants bound in `.faro/bindings/rust.yaml` (`error_style: report` on `check_catalog`, `result` on `Catalog::load`), `prove_and_mutants.rs` `9 -> 10`, `faro_cli` `7 -> 8` MCP tools; `../faro-studio/examples/conformance-iam-{rust,csharp}` mirror `examples/iam-showcase` (`10` ports, `2` flows, `3/3` enforced invariants). | `Accepted` |
| **Performance gate** | Zero impact on `faro_engine` `E0`–`E3` warm proof latency (`< 200 ms` across all 4 catalogs); YAML sidecar loading is `< 1 ms`; `syn` / Roslyn extraction runs only on bound files (`< 200 ms` for Rust `syn` fixtures). | `Accepted` |

**Consistency Pass Verdict:** **GO — ready to implement** (all slots locked `Accepted`; zero open implementer guesses).

---

## 10. Success Criteria & Final Quality Gates

1. **Zero `.faro` syntax regressions:** `crates/faro_syntax` untouched; all `.faro` files pass `faro fmt --check` and `faro_strict_parse.py`.
2. **All `faro-lang` gates green:**
   - `make ci` (`fmt-check`, `clippy` pedantic + nursery `-D warnings`, `cargo llvm-cov >= 90%` line coverage, zero `unsafe`, zero `#[allow(dead_code)]`, every non-test `.rs` file `<= 1,000` LOC).
   - `make verify-gates` (4-catalog live-`z3` vacuity including `examples/acme-platform` and updated `10`-flow `examples/faro-self` with `bind > 0` + `conformance:faro-self` determinism manifest).
   - `make docs` (`4/4` snippets + Starlight build) and `make bench` (`< 200 ms` warm).
3. **All `../faro-studio` gates green:**
   - `make -C ../faro-studio ci-all` (`fmt-check`, `clippy -D warnings`, Rust coverage `>= 90%`, Vitest, `tsc --noEmit`, Vite build, zero `unsafe`, zero `#[allow(dead_code)]`, every non-test `.rs` file `<= 1,000` LOC).
   - `make -C ../faro-studio test-conformance-csharp` (live Roslyn C# positive + 5 negative mutation tests + dynamic SQL `UNKNOWN` green on machines with `.NET SDK`).
4. **Independent review clear:** Run `fresh-context-review-loop` across both repos and resolve all Critical/High/valid findings with regression tests.
5. **Tracking updated:** Update `docs/roadmap/milestones/m7.md`, `docs/roadmap/roadmap.md`, and `docs/roadmap/progress.md`.
