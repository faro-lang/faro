# M6 Implementation Plan — Standalone `faro diff`, Trace-Driven `faro packet scenarios` & `faro what-if --save-proposal`

> **Status:** **GO — ready to implement** (Path A locked; all 9 `plan-critic` findings + 4 missed items folded in; Step 7b consistency pass green)
> **Target Milestone:** `M6` (`M6a` → `M6b`) in [`docs/roadmap/roadmap.md`](../roadmap/roadmap.md#L207-L220)
> **Milestone Tracker:** [`docs/roadmap/milestones/m6.md`](../roadmap/milestones/m6.md)
> **Critique Record:** [`docs/plans/m6-diff-scenarios-save-proposal.review.md`](./m6-diff-scenarios-save-proposal.review.md)
> **Grounding Specs:** [`docs/lang/03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) (zero `.faro` syntax changes), [`AGENTS.md`](../../AGENTS.md), and [`../faro-studio/AGENTS.md`](../../../faro-studio/AGENTS.md)

---

## 1. Example Usage

### 1.1 `M6a` — Standalone `faro diff` (CLI, MCP, and Faro Studio API)

```bash
# 1. Compare two catalog directories (default depth=prove, compact line output, exit 0)
faro diff examples/iam-showcase /tmp/iam-regression-variant
# Observable result (exit 0):
# FARO diff a=iam-showcase(a1b2c3d) -> b=iam-showcase(f9e8d7c) depth=prove norm=2 reg=true tok=184/2000
# VERDICT BOUNDED_OK(k=2,p=1) -> VIOLATED (err 0->1, warn 0->0)
# FLOW App::Security::Iam::rotate_password_flow PROVED -> VIOLATED (states 42->19)
# STRUCT mod=2(flow:1,port:1) files_mod=1(.faro/app/security/iam.faro)
# FINDING +[block] E_INVARIANT_VIOLATED App::Security::Iam::rotate_password_flow: ...
# RELAX_SITE +App::Security::Iam::skip_crash@flow:App::Security::Iam::rotate_password_flow
# TRUST_ANCHOR +extern_fn App::Security::Iam::verify_token
# REGRESSION new_violation; newly_wired_relaxation

# 2. CI regression gate + unified diffs + machine-readable JSON
faro diff examples/iam-showcase /tmp/iam-regression-variant --unified --format json --fail-on-regression
# Observable result (exit 1 because has_regression == true):
# {"hdr":{"a":{...},"b":{...},"depth":"prove","tok":[...],"truncated":0},"structural":{...},"verdicts":{...},"relaxations":{...},"trust_anchors":{...},"has_regression":true,"regression_reasons":["new_violation:...","newly_wired_relaxation:..."]}

# 3. MCP tool call (`faro_diff`, confined to open workspace roots; isError=false even if has_regression=true)
# {"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"faro_diff","arguments":{"catalog_a":"examples/iam-showcase","catalog_b":"examples/webhook-showcase","depth":"prove","format":"line"}}}
# -> returns token-budgeted FARO diff payload (or isError=true E_OUTSIDE_ROOTS if either path escapes roots)

# 4. Faro Studio HTTP API (`POST /api/diff`)
# POST http://127.0.0.1:4173/api/diff
# Body: {"catalog_a":"iam-showcase","catalog_b":"webhook-showcase","depth":"prove","include_unified_diffs":true}
# -> 200 OK CatalogDiffDto JSON (or 403 E_PATH_DENIED if either path escapes allowed_roots)
```

### 1.2 `M6b` — Trace-Driven `faro packet scenarios` & `faro what-if --save-proposal`

```bash
# 1. Generate trace-driven scenarios pack on `examples/iam-showcase`
faro packet examples/iam-showcase --target App::Security::Iam::rotate_password_flow --kind scenarios
# Writes .faro/out/target-app_security_iam-xxxxxxxx.scenarios.json (schema_version: 1):
# - S1 [stale_stamp, origin="vacuity_mutant", mutant="drop_version_check(update_password_guarded)",
#       violated_invariant="App::Security::Iam::at_most_one_rotation_per_stamp",
#       defense="version-stamp guard on update_password_guarded"]:
#       steps: ["A0 s1_read_stamp ...", "A1 s1_read_stamp ...", "A0 s3_update_pwd ...", "A1 s3_update_pwd ..."]
# - S2 [crash_window, origin="vacuity_mutant", mutant="drop_tx_scope(tx_commit_rotation)",
#       violated_invariant="App::Security::Iam::rotation_atomically_revokes_and_queues",
#       defense="transaction(iam_db) atomicity & rollback (tx_commit_rotation)"]:
#       steps: ["A0 s1_read_stamp ...", "A0 s2_hash ...", "A0 s3_update_pwd ..."]
# - Plus happy_path, fail_branch, env_recovery, and E2 guard_boundary checks.

# 2. Generate trace-driven scenarios pack on `examples/acme-platform`
faro packet examples/acme-platform --target App::Security::Authentication::OAuth::refresh_session_flow --kind scenarios
# Emits concrete `concurrency_race` scenario with origin="vacuity_mutant", mutant="drop_lock_scope",
# multi-actor interleaved trace steps proving why `lock(family_row_lock)` is required.

# 3. Explore in `faro what-if` (including multi-variant or `--check-repairs`) and save winning/selected variant
faro what-if /tmp/ws \
  --variant strict --op "set App::Billing::billing.settle_charge.description = Settles verified charge." \
  --save-proposal --title "Clarify settle_charge doc" --rationale "Tighten handoff wording"
# Observable result (exit 0 whenever the saved proposal succeeds, even if sibling variants were VIOLATED):
# FARO what_if dom=billing base=... depth=prove ...
# V strict BOUNDED_OK(k=2,p=1) ... ev=wi-...
# saved_proposal id=P-0001 status=pending variant=strict norm=0 evidence=wi-... html=.faro/proposals/P-0001.html
# Persists .faro/proposals/P-0001.json + .faro/proposals/P-0001.html (still Pending; never auto-approved).
```

---

## 2. Decisions (Locked) & Closed Decisions Table

**Locked Path: Path A** (incorporating user locks A1–A4, post-critique locks, and all 9 `plan-critic` findings):

1. **`M6a` Input Scope, Parse-Error Honesty, `Impact` Trust Anchors & Regression Gate (A1, Finding #6):**
   - `faro diff <catalog_a> <catalog_b>` compares two catalog directories purely in-memory/filesystem (zero `git` subprocesses).
   - File diffs (`added_files`, `removed_files`, `modified_files`) and raw `render_unified_diff` are keyed by `rel_path` across `catalog.files` (`cf.source`, falling back to `format_file(&cf.file)` only when `cf.source.is_empty()` for synthetic catalogs) **union** `catalog.diagnostic_sources` so a file with parse errors in `B` is reported honestly as modified/broken rather than deleted.
   - Re-export `what_if::eval::build_findings_with_maps` so `query::diff` attaches exact `path:line:col` spans to parse/lex findings.
   - Under `depth == Impact`, compile `FlowModel`s statically via `e3::model::compile_catalog_models` (zero BFS) so `TrustAnchorDiff.design_only_invariants` is always populated honestly alongside `TrustedContract`s and `extern fn`s.
   - Exit `0` on valid comparison; `--fail-on-regression` exits `1` iff `has_regression == true` (new blocking error, new overall/per-flow `UNKNOWN` verdict, or newly wired relaxation site). Reject `--max-states 0` cleanly.
2. **`M6a` 7th MCP Tool `faro_diff` & `guide/content.rs` Fix (Findings #4, #8, #9):**
   - Expose `faro_diff` in `faro mcp` using `WorkbenchPool::resolve_catalog_pair` (+ `resolve_catalog_pair_with_cwd` twin) enforcing workspace-root confinement (`E_OUTSIDE_ROOTS` / `E_ROOTS_PENDING`).
   - Lock MCP `isError = res.budget_error` (plus `PoolError`s), **never** `has_regression`.
   - Fix stale `faro_render` → `faro_catalogs` and add `faro_diff` in `crates/faro_engine/src/query/guide/content.rs`.
3. **`M6a` Thin Studio Diff Bridge & Unified `E_PATH_DENIED` (A2, Finding #3):**
   - Extract `pub(crate) fn resolve_allowed_catalog_dir(&self, target: &str) -> Result<PathBuf, StudioError>` from `StudioWorkspace::select_catalog` so `select_catalog` and `diff_catalogs` share one canonical helper returning HTTP `403` **`E_PATH_DENIED`** on root escapes.
   - Add `faro_studio_core/src/model/diff.rs` + `faro_studio_core/src/diff.rs` and wire `POST /api/diff` in `faro_studio_server/src/{routes_diff.rs, lib.rs}` (no new React UI panel in `M6`).
4. **`M6b` Trace-Driven `faro packet scenarios` — Provenanced Redaction & Single-Pass Mutants (A3, Findings #1, #5, #9):**
   - Keep `schema_version: 1` on `.faro/out/<stem>.scenarios.json` with additive nullable fields (`origin`, `mutant`, `violated_invariant`, `defense`) and categories (`counterexample`, `crash_window`, `stale_stamp` ahead of `concurrency_race`, `happy_path`, `fail_branch`, `env_recovery`, `guard_boundary`, `trusted_contract`).
   - Add internal `ProvenancedCounterexample` + `explore_model_with_provenance` in `check/e3/explore/` preserving `(TraceStep, StepProvenance)` and reusing `format_scenario_step` (hardening `FlowCrash` / `exit violated` / `leaked` text when `!flow_vis`) + gating `mutant`, `defense`, `title`, and `violated_invariant` through `is_visible(fqn)`.
   - Run single-pass vacuity mutants (`target_inv_fqn: None`, `max_post_violation_states: 0`, `max_states <= 10_000`, `max_trace_steps: 8`, capped at `<= 4` mutant scenarios/flow) for `Scenarios`, `Checklist`, `WorkPackage`, and `Blueprint` so `S1..Sn` IDs match across all handoff formats, while passing `include_mutant_traces: false` for `Ddl`. Relax live CEX cap in `scenarios.rs` to `collector.counterexamples.len() < 4`. Include mutant label in scenario titles to prevent `dedup_by` collisions; fallback `stale_stamp` → `concurrency_race` → target match in `checklist.rs`.
5. **`M6b` CLI-Only `faro what-if --save-proposal` & `VariantOutcome.effective_ops` (A4, Findings #2, #7):**
   - Add `pub effective_ops: Vec<String>` to `VariantOutcome` (populated in both `evaluate_variant_core` and `verify_and_promote_repairs`) so implicit `"base"`, named `--variant`, AND `--check-repairs` promoted `<V>+R1` variants all save cleanly with exact `evidence_id` parity.
   - Pass `default_ns: req.default_ns.clone()` into `ProposeRequest` inside `save_what_if_proposal` and delegate directly to `run_propose` (CAS `base_digest`, `ProposalEvidence`, OS `.lock`, `Pending` status).
   - Skip `save_what_if_proposal` when `res.budget_error || res.stale_base.is_some() || res.catalog_load_error.is_some()` (emit `res.rendered` and exit `1`). On `--save-proposal`, CLI exits `0` iff the save succeeds (ignoring failing sibling variants). Under `--format json`, `append_saved_proposal_json` updates `hdr.tok_used` and emits one valid JSON object. MCP `faro_what_if` remains strictly stateless.

### Closed Decisions Table

| Decision | Choice | Status | Why / new facts |
|---|---|---|---|
| `.faro` syntax changes | Zero changes (`crates/faro_syntax` untouched) | Accepted | M6 is strictly query/CLI/MCP/Studio bridge over locked `v0.2` |
| `faro diff` input scope & exit code | Pure catalog directories; exit `0` default, `--fail-on-regression` exits `1` on new violation, new `UNKNOWN`, or newly wired relaxation; reject `--max-states 0` | Accepted | Keeps `faro_engine` pure/subprocess-free and CI-friendly |
| `faro diff` parse-error files & unified diffs | Key file diffs & raw `render_unified_diff` by `rel_path` across `files` (`cf.source`, fallback `format_file` if empty) ∪ `diagnostic_sources` | Accepted | Finding #6: prevents parse-broken files from looking deleted |
| `faro diff --depth impact` `design_only_invariants` | Statically compile `FlowModel`s (no BFS) so `design_only_invariants` is always populated | Accepted | User lock + Finding #6: cheap and honest across `impact` and `prove` |
| `faro diff` MCP tool | 7th MCP tool `faro_diff` via `WorkbenchPool::resolve_catalog_pair{,_with_cwd}`; `isError = res.budget_error` (never `has_regression`) | Accepted | Finding #8: aligns with `faro_what_if` MCP semantics |
| `faro-studio` sync | Extract `resolve_allowed_catalog_dir` (`E_PATH_DENIED`, HTTP `403`); add `model/diff.rs` + `diff.rs` + `POST /api/diff` (no React panel) | Accepted | User lock + Finding #3: unified Studio error code & `< 1,000` LOC `lib.rs` |
| `scenarios.json` schema | Keep `schema_version: 1`, add nullable `origin`/`mutant`/`violated_invariant`/`defense` + `counterexample`/`crash_window`/`stale_stamp` categories | Accepted | Backwards-compatible for existing consumers while delivering rich provenance |
| `@boundary` trace redaction | Internal `ProvenancedCounterexample` + `explore_model_with_provenance` reusing `format_scenario_step` + `is_visible` gating on metadata | Accepted | Finding #1: eliminates string-heuristic leak vectors |
| Vacuity-mutant BFS scope & budget | Single-pass `target_inv_fqn: None`, `max_post_violation_states: 0`, `max_states <= 10_000`, `<= 4`/flow; enabled on `Scenarios`/`Checklist`/`WorkPackage`/`Blueprint`, skipped on `Ddl` | Accepted | User lock (Path A) + Finding #5: `S1..Sn` parity + fast `Ddl` + ~3× fewer BFS runs |
| `what-if --save-proposal` | CLI-only; `VariantOutcome.effective_ops`; passes `default_ns`; supports `"base"`, `--variant`, and `<V>+R1` promoted repairs; skips on `budget_error`/`stale_base`/`load_error`; exits `0` iff save succeeds; single valid JSON with updated `hdr.tok_used` | Accepted | User lock (Path A) + Findings #2 & #7: zero `E_EVIDENCE_MISMATCH` or dual-JSON bugs |

---

## 3. Out of Scope

- **Git-ref diffing (`git:<ref>`)**: Deferred post-M6.
- **Faro Studio React catalog-diff UI panel**: Deferred to a dedicated Studio UI milestone (`POST /api/diff` delivers the tested backend contract now).
- **Phase-2 code-drift conformance & test bindings (`bind > 0`, Roslyn C# / Rust extractor)**: Owned by `M7`.
- **User-defined `.farolib` macros**: Owned by `v0.3+`.
- **Auto-approving proposals from `what-if --save-proposal`**: Permanently out of scope — human governance requires `Pending` status + explicit `faro proposal approve`.

---

## 4. File Tree (`A` / `M` / `D`)

Every non-test `.rs` file stays well below the `1,000` non-test LOC ceiling.

### Repository 1: `/Users/pawelr/work/faro-studio/code/faro-lang`

| Path | Op | Purpose & LOC budget |
|---|---|---|
| `docs/roadmap/milestones/m6.md` | `A` | M6 milestone tracker & slice checklist |
| `docs/plans/m6-diff-scenarios-save-proposal.plan.md` | `A` | This locked implementation plan |
| `docs/plans/m6-diff-scenarios-save-proposal.review.md` | `A` | Verbatim `plan-critic` report |
| `crates/faro_engine/src/query/diff/mod.rs` | `A` | Public zero-dep bridge types (`DiffRequest`, `CatalogDiffReport`, `CatalogDiffResult`, `diff_catalogs`) (~260 LOC) |
| `crates/faro_engine/src/query/diff/compare.rs` | `A` | Structural (incl. `diagnostic_sources`), verdict, relaxation, trust-anchor (incl. static `design_only_invariants`), and regression delta engine (~400 LOC) |
| `crates/faro_engine/src/query/diff/render.rs` | `A` | Deterministic token-budgeted `Line` & `Json` renderers (`E_BUDGET` + progressive truncation) (~340 LOC) |
| `crates/faro_engine/src/query/mod.rs` | `M` | Export `pub mod diff;` |
| `crates/faro_engine/src/query/pool/mod.rs` | `M` | Add `WorkbenchPool::resolve_catalog_pair` & `resolve_catalog_pair_with_cwd` (~710 LOC total) |
| `crates/faro_engine/src/query/what_if/mod.rs` | `M` | Add `pub effective_ops: Vec<String>` to `VariantOutcome`; re-export `build_findings_with_maps` |
| `crates/faro_engine/src/query/what_if/eval.rs` | `M` | Populate `effective_ops` in `evaluate_variant_core`, `error_variant_outcome`, `internal_panic_outcome` |
| `crates/faro_engine/src/query/what_if/repairs.rs` | `M` | Populate `effective_ops` (`shared + parent_ops + repair.ops`) on promoted `<V>+R1` outcomes |
| `crates/faro_engine/src/query/what_if/render_json.rs` | `M` | Add `append_saved_proposal_json` updating `hdr.tok_used` and keeping single-object valid JSON |
| `crates/faro_engine/src/query/propose/save_what_if.rs` | `A` | `SaveWhatIfRequest`, `SavedWhatIfProposal`, `save_what_if_proposal` delegating to `run_propose` (~190 LOC) |
| `crates/faro_engine/src/query/propose/mod.rs` | `M` | Wire `mod save_what_if;` and re-export save types/fn |
| `crates/faro_engine/src/check/e3/vacuity.rs` | `M` | Change `fn generate_mutants` to `pub(crate) fn generate_mutants` |
| `crates/faro_engine/src/check/e3/explore/mod.rs` | `M` | Add `ProvenancedCounterexample`, `explore_model_with_provenance`, `mod trace_scenarios;`, re-export `ScenarioOrigin` (~760 LOC total) |
| `crates/faro_engine/src/check/e3/explore/trace_scenarios.rs` | `A` | Provenanced visibility-redacted `Counterexample`, `ConcurrencyRace`, `CrashWindow`, and `StaleStamp` synthesizer from live CEXes & single-pass vacuity mutants (~380 LOC) |
| `crates/faro_engine/src/check/e3/explore/scenarios.rs` | `M` | Add `ScenarioOrigin`, new `ScenarioCategory` variants, additive fields on `FlowScenario`, harden `format_scenario_step`, relax CEX cap to `< 4`, call `trace_scenarios` (~690 LOC total) |
| `crates/faro_engine/src/query/packet/mod.rs` | `M` | Add additive `origin`, `mutant`, `violated_invariant`, `defense` on `PacketScenario` |
| `crates/faro_engine/src/query/packet/subject.rs` | `M` | Pass `include_mutant_traces: req.packet_format != PacketFormat::Ddl` to `build_scenarios` |
| `crates/faro_engine/src/query/packet/scenarios.rs` | `M` | Propagate additive fields; prioritize trace-driven categories before `MAX_SCENARIOS_PER_PACKET = 32` |
| `crates/faro_engine/src/query/packet/render.rs` | `M` | Serialize additive `origin`/`mutant`/`violated_invariant`/`defense` in `scenarios_pack_to_json` (`schema_version: 1`) |
| `crates/faro_engine/src/query/packet/checklist.rs` | `M` | Prefer `"crash_window"` for `Txn`, `"concurrency_race"` for `Lock`, `"stale_stamp"` → `"concurrency_race"` for `Idem` |
| `crates/faro_engine/src/query/guide/content.rs` | `M` | Fix stale `faro_render` → `faro_catalogs`, document `faro_diff`, `faro diff`, trace-driven `scenarios`, and `what-if --save-proposal` |
| `crates/faro_cli/src/cmd_diff.rs` | `A` | Thin CLI handler `run_diff_cmd` for `faro diff <catalog_a> <catalog_b> [flags]` (~190 LOC) |
| `crates/faro_cli/src/cmd_query.rs` | `M` | Add `--save-proposal`, `--title`, `--rationale`, `--question`, `--save-variant`, `--max-states` to `run_what_if_cmd` (~790 non-test LOC) |
| `crates/faro_cli/src/lib.rs` | `M` | Register `mod cmd_diff;`, `"diff"` dispatch, help text, update `6 -> 7` MCP assertions, and add CLI tests |
| `crates/faro_cli/src/mcp/schema.rs` | `M` | Add 7th MCP tool `faro_diff` JSON Schema |
| `crates/faro_cli/src/mcp/parse.rs` | `M` | Add `DiffArgs` + `parse_diff_request` (rejecting `max_states == 0`) (~690 LOC total) |
| `crates/faro_cli/src/mcp/mod.rs` | `M` | Dispatch `"faro_diff"` via `resolve_catalog_pair` / single-session guard (`isError = res.budget_error`) |
| `crates/faro_engine/tests/v02_diff.rs` | `A` | Engine integration tests for `query::diff`, `save_what_if_proposal` (incl. promoted repair & `--ns`), and trace-driven `packet scenarios` on `iam-showcase` & `acme-platform` |
| `crates/faro_engine/tests/prove_and_mutants.rs` | `M` | Update `faro-self` flow count assertion (`8 -> 9`) |
| `crates/faro_cli/tests/mcp_guide_and_multi_root.rs` | `M` | Update `tools.len()` assertion (`6 -> 7`) + add `faro_diff` multi-root confinement tests |
| `tools/ci/verify_gates.py` | `M` | Add canonical `diff` entry to `emit_determinism_manifest` |
| `examples/faro-self/.faro/faro/query.faro` | `M` | Add `CatalogDiffSummary` struct & `diffCatalogs` port |
| `examples/faro-self/.faro/faro/host.faro` | `M` | Add `mcp_server.handleDiff` port & `mcp_diff_flow` flow |
| `learn/src/content/docs/reference/cli.md` | `M` | Document `faro diff` (16 operational commands) and `what-if --save-proposal` |
| `learn/src/content/docs/reference/mcp-tools.md` | `M` | Document `faro_diff` (7th MCP tool) |
| `learn/src/content/docs/overview/architecture.md` | `M` | Update tool counts (`6 -> 7` MCP tools) |
| `learn/src/content/docs/tutorials/agent-workflow.mdx` | `M` | Update MCP tool list & `what-if --save-proposal` mention |
| `docs/roadmap/roadmap.md` | `M` | Mark `M6` status on completion |
| `docs/roadmap/progress.md` | `M` | Update live snapshot & session log on completion |

### Repository 2: `/Users/pawelr/work/faro-studio/code/faro-studio`

| Path | Op | Purpose & LOC budget |
|---|---|---|
| `crates/faro_studio_core/src/model/diff.rs` | `A` | `serde` DTOs for catalog diff (~220 LOC) |
| `crates/faro_studio_core/src/model/mod.rs` | `M` | Export `pub mod diff;` and re-export DTOs |
| `crates/faro_studio_core/src/diff.rs` | `A` | `StudioWorkspace::diff_catalogs` using `resolve_allowed_catalog_dir` (`E_PATH_DENIED`) and delegating to `faro_engine::query::diff::diff_catalogs` (~210 LOC) |
| `crates/faro_studio_core/src/lib.rs` | `M` | Declare `mod diff;` and extract `pub(crate) fn resolve_allowed_catalog_dir` from `select_catalog` (~865 LOC total) |
| `crates/faro_studio_server/src/routes_diff.rs` | `M` | Add `POST /api/diff` handler `diff_catalogs` |
| `crates/faro_studio_server/src/lib.rs` | `M` | Register `.route("/api/diff", post(routes_diff::diff_catalogs))` |
| `crates/faro_studio_core/tests/core_projection.rs` | `M` | Add `StudioWorkspace::diff_catalogs` positive & `E_PATH_DENIED` tests |
| `crates/faro_studio_server/tests/workbench_api.rs` | `M` | Add `POST /api/diff` HTTP `200` & `403` `E_PATH_DENIED` API tests |

---

## 5. Reuse Map

| New Capability | Existing Same-Layer Code Reused |
|---|---|
| Structural AST item diffing (`M6a`) | `faro_engine::query::propose::diff::collect_structural_items` |
| Unified `.faro` text diffs (`M6a`) | `faro_engine::query::propose::render::render_unified_diff` + `Catalog::files` (`source`) ∪ `Catalog::diagnostic_sources` |
| Verification execution & finding/cycle deltas (`M6a`) | `faro_engine::query::what_if::eval::{run_verification, build_findings_with_maps}` + `what_if::render::{diag_multiset, extract_cycle_set}` |
| Declared & wired relaxation extraction (`M6a`) | `faro_engine::query::what_if::assumptions::collect_all_assumptions` + `query::sensitivity::collect_wired_assumption_sites` |
| Trust-anchor extraction (`M6a`) | `faro_engine::check::e3::model::{catalog_trusted_contracts_and_unknowns, compile_catalog_models}` + `TopEntryKind::ExternFn` |
| Multi-root MCP path confinement (`M6a`) | `faro_engine::query::pool::WorkbenchPool::resolve_session_with_cwd` |
| Studio root containment (`M6a`) | Extracted `StudioWorkspace::resolve_allowed_catalog_dir` (from `select_catalog`, HTTP `403` `E_PATH_DENIED`) |
| Semantic vacuity mutants & provenanced traces (`M6b`) | `faro_engine::check::e3::vacuity::generate_mutants` + `check::e3::explore::scenarios::format_scenario_step` |
| Governed proposal persistence (`M6b`) | `faro_engine::query::propose::run_propose` + `compute_evidence_id` + `ProposalEvidence` + `ProposalLockGuard` |

---

## 6. Phased Implementation Steps

### Phase 1 (`M6a`): `faro_engine::query::diff` Engine Bridge
1. Create `crates/faro_engine/src/query/diff/{mod,compare,render}.rs` with `///` docs on every public type/fn, re-export `build_findings_with_maps` from `what_if/mod.rs`, and export `pub mod diff;` from `query/mod.rs`.
2. Add `WorkbenchPool::resolve_catalog_pair` and `resolve_catalog_pair_with_cwd` in `crates/faro_engine/src/query/pool/mod.rs`.

### Phase 2 (`M6a`): `faro diff` CLI, `faro_diff` MCP Tool & `faro-studio` Bridge
3. Create `crates/faro_cli/src/cmd_diff.rs` (rejecting `--max-states 0`) and wire `"diff"` + help in `crates/faro_cli/src/lib.rs`.
4. Wire 7th MCP tool `faro_diff` in `crates/faro_cli/src/mcp/{schema,parse,mod}.rs` (`isError = res.budget_error`, `E_OUTSIDE_ROOTS` / `E_ROOTS_PENDING` fail-closed), fix `guide/content.rs`, and update existing `6 -> 7` MCP tool count tests.
5. In `../faro-studio`: extract `resolve_allowed_catalog_dir` (`E_PATH_DENIED`), add `model/diff.rs` + `diff.rs`, wire `POST /api/diff` in `routes_diff.rs` + `lib.rs`, and add core + HTTP tests.

### Phase 3 (`M6b`): Trace-Driven `faro packet scenarios`
6. Expose `pub(crate) fn generate_mutants` in `check/e3/vacuity.rs`; add `ProvenancedCounterexample` and `explore_model_with_provenance` in `check/e3/explore/mod.rs`.
7. Create `check/e3/explore/trace_scenarios.rs` synthesizing visibility-redacted `Counterexample`, `CrashWindow`, `StaleStamp`, and `ConcurrencyRace` scenarios from live CEXes (`< 4`) and single-pass vacuity mutants (`target_inv_fqn: None`, `max_post_violation_states: 0`, `max_states <= 10_000`, `<= 4`/flow), with mutant labels in titles and `is_visible(fqn)` redaction on steps + metadata.
8. Propagate additive fields through `query/packet/{mod,subject,scenarios,render,checklist}.rs` (`schema_version: 1`, `include_mutant_traces: req.packet_format != PacketFormat::Ddl`).

### Phase 4 (`M6b`): `faro what-if --save-proposal`
9. Add `pub effective_ops: Vec<String>` to `VariantOutcome` (`what_if/{mod,eval,repairs}.rs`) and `append_saved_proposal_json` (`what_if/render_json.rs`).
10. Create `crates/faro_engine/src/query/propose/save_what_if.rs` (`save_what_if_proposal` passing `default_ns`, supporting `"base"`, `--variant`, and `<V>+R1` promoted repairs, delegating to `run_propose`) and wire CLI flags + exit-code/JSON rules in `crates/faro_cli/src/cmd_query.rs`.

### Phase 5: Self-Model, Learn Docs, Tests, Gates & Review
11. Update `examples/faro-self/.faro/faro/{query,host}.faro` (+ `prove_and_mutants.rs` `8 -> 9`), `tools/ci/verify_gates.py`, and `learn/` docs (`cli.md`, `mcp-tools.md`, `architecture.md`, `agent-workflow.mdx`).
12. Add `crates/faro_engine/tests/v02_diff.rs` and CLI/MCP tests, pass `make verify-gates`, `make docs`, `make bench`, `make -C ../faro-studio ci-all`, and clear `fresh-context-review` across both repos.

---

## 7. Must-Fail Matrix (Blocking Tests — 8 Rows)

| # | Test Case | Expected Behavior |
|---|---|---|
| 1 | `diff_detects_structural_verdict_relaxation_and_trust_anchor_deltas` | Comparing `iam-showcase` against a regressed copy (dropped `transaction(iam_db)` + newly wired relaxation + added `extern fn`) reports exact `added`/`modified` items, `BOUNDED_OK -> VIOLATED`, `added_wired_sites`, `added_extern_fns`, `has_regression == true`, and CLI `--fail-on-regression` exits `1` (without flag exits `0`); also verifies `design_only_invariants` under `depth == Impact`. |
| 2 | `diff_handles_added_deleted_parse_broken_files_and_unified_diffs` | Two multi-file catalogs with a file only in `A`, a file only in `B`, a modified file, and a parse-error file in `B` report exact `added_files`/`removed_files`/`modified_files` (broken file NOT falsely in `removed_files`), raw unified diffs, byte-identical JSON across runs, and `E_BUDGET` when `max_tokens < min_tok`. |
| 3 | `mcp_faro_diff_enforces_root_confinement_and_is_error_semantics` | `faro_diff` returns `isError: true` + `E_OUTSIDE_ROOTS` when either path escapes roots, `E_ROOTS_PENDING` while awaiting `roots/list`, and `isError: false` on a valid diff even when `has_regression == true`. |
| 4 | `studio_api_diff_enforces_allowed_roots_and_returns_dto` | `POST /api/diff` in `faro-studio` returns HTTP `200` with full `CatalogDiffDto` for two allowed catalogs and HTTP `403` (`E_PATH_DENIED`) when either path escapes `allowed_roots`. |
| 5 | `packet_scenarios_iam_showcase_emits_stale_stamp_and_crash_window_traces` | `faro packet examples/iam-showcase --target App::Security::Iam::rotate_password_flow --kind scenarios` emits `schema_version: 1` JSON containing concrete `stale_stamp` (`drop_version_check(update_password_guarded)`) and `crash_window` (`drop_tx_scope(tx_commit_rotation)`) scenarios with `origin == "vacuity_mutant"`, `violated_invariant`, `defense`, and non-empty trace `steps`. |
| 6 | `packet_scenarios_acme_platform_and_boundary_redaction` | `faro packet examples/acme-platform --target App::Security::Authentication::OAuth::refresh_session_flow --kind scenarios` emits concrete `concurrency_race` (`drop_lock_scope`), AND `@boundary` scoped scenario extraction redacts all internal step/port/machine/invariant/mutant names to `<internal>` in both live CEX and vacuity-mutant traces. |
| 7 | `what_if_save_proposal_persists_clean_promoted_ns_and_rejects_unproved` | `faro what-if --save-proposal --title "..."` persists a `Pending` `P-0001.json` + `P-0001.html` (approvable via `faro proposal approve`) for implicit `"base"`, `--ns`, multi-variant (exiting `0` even if sibling variant is `VIOLATED`), and `--check-repairs` promoted `<V>+R1` variants; emits single valid JSON with accurate `hdr.tok_used`; refuses without writing `.faro/proposals/` when `VIOLATED`, `--depth impact`, or `--lift` is set. |
| 8 | `cross_repo_gates_and_self_model_vacuity` | `make verify-gates` (`>= 90%` cov, `4/4` catalogs `100%` vacuity incl. updated 9-flow `faro-self`, live `z3`), `make docs` (`4/4` snippets + Starlight build), `make bench` (`< 200 ms` warm), and `make -C ../faro-studio ci-all` (`>= 90%` Rust cov, Vitest, Vite build) all pass with zero warnings. |

**Non-blocking nice-to-have tests:**
- `faro diff` identical-catalog fast path (`normative_changes == 0`, `has_regression == false`, empty deltas).
- Live `Counterexample` scenario emission on a buggy catalog (`learn/snippets/iam-race-buggy`).

---

## 8. Edge Cases & Soundness Risks

| Risk | Mitigation |
|---|---|
| **Non-determinism in diff or scenario ordering** | `BTreeMap`/`BTreeSet` everywhere; canonical sorting before `S1..Sn` numbering; zero wall-clock budgets; `diff` added to `verify_gates.py` determinism manifest. |
| **Internal symbol leaks in `@boundary` mutant/CEX traces** | Internal `ProvenancedCounterexample` preserves `StepProvenance`; `format_scenario_step` + `is_visible` gating redact steps, `mutant`, `defense`, `title`, and `violated_invariant`. |
| **Silent `UNKNOWN` downgrade in `faro diff` regression check** | Any new overall or per-flow `UNKNOWN(...)` verdict sets `has_regression = true` with an explicit `regression_reasons` entry. |
| **Parse-broken files misclassified as deleted in `faro diff`** | Union `catalog.files` and `catalog.diagnostic_sources` by `rel_path` when classifying file diffs and generating unified diffs. |
| **`what-if --save-proposal` failing on promoted repairs / `--ns` / JSON token header** | Store `effective_ops` on `VariantOutcome`, propagate `default_ns`, skip save on `budget_error`/`stale_base`/`load_error`, and update `hdr.tok_used` in `append_saved_proposal_json`. |
| **Vacuity-mutant scenario latency on large catalogs** | Skip mutant BFS on `PacketFormat::Ddl`; single-pass `target_inv_fqn: None` + `max_post_violation_states: 0` + `max_states <= 10_000` + `<= 4` mutant scenarios/flow. |
| **File size ceiling (`<= 1,000` non-test LOC)** | New cohesive modules keep every non-test `.rs` file well under `870` LOC in both repos. |

---

## 9. Step 7b Contract Consistency Checklist (GO Gate)

| Slot | Lock |
|---|---|
| **Grammar / AST / IR** | `Accepted` — Zero changes to `crates/faro_syntax` grammar, AST, or `faro fmt`; Core Kernel untouched. |
| **Determinism & bounds** | `Accepted` — `BTreeMap`/`BTreeSet` everywhere; counter-based caps (`max_states <= 10_000` per mutant, `<= 4` mutant scenarios/flow, `MAX_SCENARIOS_PER_PACKET = 32`, `MIN_DIFF_LINE_TOKENS = 80`, `MIN_DIFF_JSON_TOKENS = 160`); honest `UNKNOWN(reason)` regression flagging. |
| **Diagnostics & provenance** | `Accepted` — Exact error codes locked (`E_BUDGET`, `E_OUTSIDE_ROOTS`, `E_ROOTS_PENDING`, `E_PATH_DENIED`, `E_SAVE_REQUIRES_PROVE`, `E_SAVE_UNSUPPORTED_ASSUME_OVERRIDE`, `E_WHAT_IF_NOT_PROVED`, `E_UNKNOWN_VARIANT`, `E_NO_CHANGES`); `StepProvenance` preserved through `explore_model_with_provenance`. |
| **CLI & MCP contract** | `Accepted` — `faro diff <a_dir> <b_dir>` flags & exit codes locked; 7th MCP tool `faro_diff` schema & `isError = res.budget_error` locked; `faro what-if --save-proposal` CLI-only flags, single-JSON output, and exit code locked. |
| **Self-model & examples** | `Accepted` — `examples/faro-self/.faro/faro/{query,host}.faro` updated (`8 -> 9` flows, `100%` vacuity); `examples/iam-showcase` and `examples/acme-platform` verified for trace-driven `scenarios`. |
| **Performance gate** | `Accepted` — `make bench` stays `< 200 ms` warm across all `4` catalogs; `Ddl` skips mutant BFS; single-pass mutants bound `packet scenarios` latency. |

**Result: GO — ready to implement.**
