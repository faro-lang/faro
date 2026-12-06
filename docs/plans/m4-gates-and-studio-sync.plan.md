# M4 Implementation Plan — `iam-showcase`, Reference Parser, `verify-gates` & Sibling `faro-studio` `v0.2` Sync

> **Status:** **GO — ready to implement** (Path A locked; all 9 `plan-critic` findings folded in; Step 7b consistency pass green)
> **Target Milestone:** `M4` (`M4a` → `M4b`) in [`docs/roadmap/roadmap.md`](../roadmap/roadmap.md#L171-L188)
> **Milestone Tracker:** [`docs/roadmap/milestones/m4.md`](../roadmap/milestones/m4.md)
> **Critique Record:** [`docs/plans/m4-gates-and-studio-sync.review.md`](./m4-gates-and-studio-sync.review.md)
> **Grounding Specs:** [`docs/lang/03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) (§5 EBNF, §6 op-lines, §8.5 IAM Password Rotation), [`AGENTS.md`](../../AGENTS.md), and [`../faro-studio/AGENTS.md`](../../../faro-studio/AGENTS.md)

---

## 1. Example Usage

### 1.1 `M4a` — `faro-lang` 4-Catalog Verification Gates & Determinism

```bash
# 1. Verify the new multi-step SQL transactional catalog with live z3 and full vacuity
./target/debug/faro prove --vacuity --format json examples/iam-showcase
# Observable result (exit 0):
# { "ok": true, "errors": 0, "warnings": 0, "smt_solver": "z3",
#   "vacuity": { "killed": N, "total": N }, ... } (N >= 3)
# All flows PROVED under realistic out-of-the-box PostgreSQL defaults
# (`read_committed`, `unknown_on_err`, active `crash_between_steps`, `max_actors: 2`),
# with SQL vacuity mutants (`drop_tx_scope`, `drop_version_check`) killing every invariant.

# 2. Run the full strict EBNF reference parser oracle + 4-catalog verify-gates + live z3 probe
make verify-gates
# Observable result (exit 0):
# - make ci green (>= 90% coverage, 0 warnings)
# - faro fmt --check clean across all 4 examples/ catalogs (0 changed)
# - python3 tools/faro_ref/faro_strict_parse.py . -> 0 errors on 03-faro-v0.2-syntax-spec.md
#   (all fenced faro blocks + §6 op-lines, allow_excerpt=True)
# - find examples -name '*.faro' | xargs faro_strict_parse.py --files -> 0 errors (require_namespace=True)
# - tools/ci/verify_gates.py --check-examples --require-z3 ->
#   OK examples/acme-platform, OK examples/faro-self, OK examples/iam-showcase,
#   OK examples/webhook-showcase, OK live-z3 negative probe

# 3. Cross-OS byte-identical determinism check (macOS vs. Linux Docker + z3)
make verify-determinism
# Observable result (exit 0):
# OK cross-machine byte-determinism verified (N identical SHA-256 entries across all 4 catalogs
# including both acme-platform/.faro/out and iam-showcase/.faro/out DDL artifacts)
```

### 1.2 `M4b` — Sibling `../faro-studio` `v0.2` Workbench & `ci-all` Gate

```bash
# Run full Rust (fmt-check, clippy -D warnings, >=90% llvm-cov) + TypeScript typecheck +
# Vitest + Vite production build in sibling ../faro-studio (on branch `v0.2`):
make -C ../faro-studio ci-all
# Observable result (exit 0):
# - faro_studio_core + faro_studio_server compile cleanly against ../faro-lang v0.2
# - Trial 1 authoring specs (flow1, flow2, flow3) load as valid v0.2 catalogs with zero
#   E0/E1/E2 errors and zero E_PORT_NON_TOTAL noise, faithfully reporting VIOLATED with
#   ground-truth TraceSnapshot + plain-English explanations
# - examples/iam-showcase loads cleanly with scoped `block_groups` (transaction/lock),
#   `relaxations` ledger, `writable_by_components` schema badges, and `active_blocks` /
#   `row_lock:` / SQL conflict & rollback CEX step inspection
# - `pnpm --dir ui run typecheck`, `test`, and `build` exit 0
```

---

## 2. Decisions (Locked) & Closed Decisions

**Locked Path: Path A** (all user confirmations `A1`–`A3` + post-critique locks `P1`–`P3` + `plan-critic` Findings `#1`–`#9`):

1. **`examples/iam-showcase/` & `03-faro-v0.2-syntax-spec.md` §8.5 (`R1`, Path A + default `unknown_on_err`):**
   - `examples/iam-showcase/` (`faro.toml` + `.faro/app/security/iam.faro`) models `App::Security::Iam` under realistic out-of-the-box PostgreSQL defaults (**no `known_rollback` relaxation** — default `isolation: read_committed` and default `commit_outcome: unknown_on_err`), active `crash_between_steps`, and `max_actors: 2`:
     - `datastore iam_db: relational` containing nested schemas `users` (`[writable_by_components: [user_accounts]]`), `sessions` (`[writable_by_components: [session_store]]`), and `mail_outbox` (`[writable_by_components: [mail_outbox_store]]`), using `[pk] Uuid`, `Fk<iam_db.users(user_id)>`, and `security_stamp: Int(0..4) = 0`.
     - `obligation NotifyPasswordChangeObligation` (`scope: flow` default) — created by `user_accounts.update_password_guarded` and **discharged inside `tx_commit_rotation`** by `mail_outbox_store.enqueue_notice`.
     - State machines with total transitions over reachable states (zero `E_PORT_NON_TOTAL`):
       - `user_accounts.UserSecurityLifecycle` (`'Active'`, `'Rotated'`, `counter stamp: Int(0..4) = 0`): `read_security_stamp` reads `stamp` (`when UserSecurityLifecycle.state == 'Active'`, `'AccountRotated'` on `'Rotated'`, `ensures: result == user_accounts.UserSecurityLifecycle.stamp`); `update_password_guarded` transitions `['Active', 'Rotated'] -> 'Rotated' { stamp += 1 }` when `stamp == input.expected_stamp` (creating `NotifyPasswordChangeObligation`), and `['Active', 'Rotated'] -> self` on `logic_err('StaleSecurityStamp')` when `stamp != input.expected_stamp`.
       - `session_store.SessionLifecycle` (`'Active'`, `'Revoked'`): `revoke_user_sessions` transitions `['Active', 'Revoked'] -> 'Revoked'`.
       - `mail_outbox_store.OutboxLifecycle` (`'Empty'`, `'Queued'`, `'Sent'`): `enqueue_notice` transitions `['Empty', 'Queued', 'Sent'] -> 'Queued'` (discharging `NotifyPasswordChangeObligation`); `mark_sent` transitions `'Queued' -> 'Sent'` (idempotent, `'AlreadySent'` on `'Sent'`, `'NoPendingNotice'` on `'Empty'`).
     - Flows:
       - `rotate_password_flow` (`max_actors: 2`, active `crash_between_steps`): `s1_read_stamp` (`let seen_stamp = ...`) → `s2_hash` (Argon2 outside tx) → `tx_commit_rotation: transaction(iam_db) { s3_update_pwd, s4_revoke_sessions, s5_enqueue_outbox }` (`retry(on: ['DbUnavailable'], max_attempts: 2)`, `catch { 'StaleSecurityStamp' | 'DbUnavailable' => rethrow }`) → `return ok()`. On commit-boundary `[applied]` ambiguity (`unknown_on_err`), retry attempt 2 re-enters with stale `seen_stamp == 0`, hits `'StaleSecurityStamp'`, rolls back cleanly, and rethrows with zero leaked obligations!
       - `drain_mail_outbox_flow`: drains `'Queued' -> 'Sent'` via idempotent external SMTP `mailer.send_password_changed_email` + `mail_outbox_store.mark_sent`.
     - Enforced invariants (`0` `W_VACUOUS_INVARIANT`, `100%` vacuity kills):
       - `rotation_atomically_revokes_and_queues`: `(user_accounts.UserSecurityLifecycle.state == 'Rotated' implies (session_store.SessionLifecycle.state == 'Revoked' && mail_outbox_store.OutboxLifecycle.state in ['Queued', 'Sent'])) && (session_store.SessionLifecycle.state == 'Revoked' implies user_accounts.UserSecurityLifecycle.state == 'Rotated')` (killed by `drop_tx_scope`!).
       - `at_most_one_rotation_per_stamp`: `user_accounts.UserSecurityLifecycle.stamp <= 1` (or `bounded_counter(user_accounts.UserSecurityLifecycle.stamp, 0..1)` — killed by `drop_version_check` under 2 concurrent actors at `read_committed`!).
       - `no_leaked_notification`: `[check: on_flow_exit]` `no_active_obligations([NotifyPasswordChangeObligation])` (killed by `skip_step` on `s5_enqueue_outbox`).
   - `docs/lang/03-faro-v0.2-syntax-spec.md`: sync §8.5 to this exact verified `App::Security::Iam` specification, replace §6 line 402 `(...)` with `order_id: input.order_id`, and update **both** dead `./prototypes/settlement.faro` links (line 5 and line 492) to `../../examples/webhook-showcase/.faro/app/payments/settlement.faro`.
2. **`tools/faro_ref/faro_strict_parse.py` `v0.2` EBNF Oracle (`R2`, Finding #5):**
   - Exact `41` reserved keywords from `crates/faro_syntax/src/syntax/token.rs`; `DOC` token for exact `///` (distinct from `//` and `////+`); single-token `AT` (`@ident`); `Word` keyword-free positions; full §5 LL(2) + Pratt grammar and §6 `v0.2` op-lines (`add`/`set`/`del`, prefix `[...]`, `add transaction`, `add lock_scope`).
   - Strict mode split:
     - `--files <paths...>` uses `require_namespace=True`: parses full `File` grammar (`("faro" ...)? DOC* "namespace" Path TopEntry* EOF`), properly peeking past leading `DOC` tokens before `"namespace"` and rejecting missing `namespace` headers.
     - Default doc scan (`python3 tools/faro_ref/faro_strict_parse.py [repo_root]`) targets `docs/lang/03-faro-v0.2-syntax-spec.md`: blocks under `## 6.` parse every non-blank, non-`//` line with `parse_opline`; all other fenced `faro` blocks parse with `allow_excerpt=True` (detecting `File` via optional `faro` + optional `DOC*` + `namespace`, otherwise `TopEntry*` for §3.3, §3.4, and §8.4 excerpts).
3. **`tools/ci/verify_gates.py`, `Makefile` & Prototype Cleanup (`R3`, Finding #4):**
   - Add `"examples/iam-showcase"` to `EXAMPLES` in `verify_gates.py` and `examples/iam-showcase/.faro` to `Makefile`'s `verify-gates` `faro fmt --check` command.
   - Update `run_live_z3_negative_probe` in `verify_gates.py` to `faro 0.2` syntax (`faro = "0.2"`, `returns { ok: { a: Int(0..10), b: Int(0..10) } }`, `ensures: result.a + result.b == input.x && result.a - result.b == 1`).
   - Keep `App::Commerce::Checkout::checkout_service.submitOrder` in `emit_determinism_manifest`, add `prove:iam-showcase` and `packet:iam-ddl`, and iterate over **both** `("acme-platform", "examples/acme-platform", 3)` and `("iam-showcase", "examples/iam-showcase", 1)` when checking `.faro/out/` artifacts (hashing under `artifact:<catalog>/<name>` with `assert_no_temp_leak` on every file).
   - Delete `docs/lang/prototypes/settlement.faro` and re-point all 5 `include_str!` test paths (`faro_syntax/tests/v02_{lexer_and_ast,parser,opline_and_fmt}.rs` and `faro_engine/tests/v02_{expand_e0_e1,e2_e3}.rs`) to `../../../examples/webhook-showcase/.faro/app/payments/settlement.faro`.
4. **Sibling `../faro-studio` Branch `v0.2`, `model/` Pre-Split & Clean `v0.2` DTO Cutover (`R4`, Finding #7 + P3):**
   - Create and check out branch `v0.2` in `../faro-studio`.
   - Pre-split `crates/faro_studio_core/src/model.rs` (`981` LOC) into `model/{mod.rs, snapshot.rs, trace.rs, proposal.rs}` (every file `≤ 400` LOC, re-exported cleanly at `faro_studio_core::model::*`, every public struct/field documented with `///`, `BTreeMap` everywhere, zero `#[allow(dead_code)]`).
   - Exact `v0.2` DTO contracts:
     - `VerdictBannerDto`: `relaxations: Vec<RelaxationLedgerDto>` (replacing `assumptions`; drop `design_only_invariants`).
     - `TopologyDto`: `SchemaNodeDto { fqn, namespace, datastore_fqn, name, diff }` (drop `partition`/`is_global`); edge kind `"writes"` (replacing `"modifies"`).
     - `ContractsDto`: `SchemaFkDto { columns, target_schema_fqn, target_columns, deferrable, optional }`; `SchemaContractDto { fqn, datastore_fqn, writable_by_components, description, pk_cols, unique_sets, fks: Vec<SchemaFkDto>, columns, diff }`; `ColumnDto { name, type_text, is_optional, is_pk, is_auto_increment, is_uk, fk_target, fk_target_schema, diff }`; `PortContractDto { ..., logic_err, env_err, effects, writes, atomic, idempotent, requires, ok_when, ensures, relaxed_by, obligations, diff }`; `InvariantContractDto` drops `scope`.
     - `FlowDto`: `block_groups: Vec<FlowBlockGroupDto>` (`{ id, kind, target_fqn, step_ids, spans_external_io }`, replacing `hold_locks` and dropping `mode`); `FlowStepDto` drops `locks_acquired`; `ObligationLifelineDto` drops `cleanup_via`.
     - `TraceSnapshotDto`: adds `active_blocks: BTreeMap<usize, Vec<String>>` (placed inside `TraceSnapshotDto` only, matching `held_locks`, per `P3`).
     - `CexStepDto`: drops `owner_ns` (since `flow` is qualified FQN in `v0.2`); `step_anchor: Option<String>` derived deterministically.
   - `crates/faro_studio_core/src/lib.rs` requires **zero edits** (`WhatIfRequest`, `ProposeRequest`, `RenderRequest`, and `format_file` signatures in `faro_engine` are already identical!).
5. **Exact AST `Span` Source Locations & Zero Line-Scanning (`R5`):**
   - In `crates/faro_studio_core/src/convert.rs`, delete `unquote_description`, `find_line_within`, and `find_member_end_line`.
   - Use `faro_syntax` v0.2's already-unescaped `description` / `RelaxationLedgerEntry.text` strings directly and compute 1-based `SourceLocationDto` ranges directly from AST `Span`s: `DatastoreDecl` → `{ns}::{ds}` + nested `SchemaDecl` → `{ns}::{ds}.{schema}`; `ComponentDecl` → `{ns}::{comp}` + `CompMember` (`Port` → `{comp_fqn}.{port}`, `Machine` → `{comp_fqn}.{machine}`); top-level `MachineDecl` → `{ns}::{machine}`; `FlowDecl` → `{ns}::{flow}` + recursive walk of `steps` & `compensate` (`StepDecl` → `{flow_fqn}.{step}`, labeled `ScopedBlock` → `{flow_fqn}.{label}`).
   - `public_facade_namespaces` matches `Visibility::Pub | Visibility::PubParent | Visibility::PubIn(_)` (all non-internal public facades).
6. **`M3` SQL / `v0.2` Explainer Enrichment (`R6`, Finding #7):**
   - In `crates/faro_studio_core/src/explain.rs`:
     - Copy `snap.active_blocks` into `TraceSnapshotDto`.
     - `derive_step_anchor(step: &CexStepView) -> Option<String>`: returns `Some(format!("{}.{}", step.flow, step.step))` iff `step.flow.contains("::") && step.flow != "env" && step.flow != "<internal>" && !matches!(step.step.as_str(), "deadlock" | "crash" | "dispatch" | "redeliver_timeout" | "duplicate_deliver" | "quiescence" | "exit" | "<internal>")` (and update `has_step_anchor` to delegate to `derive_step_anchor(step).is_some()`).
     - Classify `v0.2` + `M3` SQL action strings: `'SerializationConflict'` → `"sql_conflict"`, `rolled back` / `rollback` → `"rollback"`, `-> env_err ` / `commit \`...\` -> env_err` (`[applied]` → `"env_applied"`, else `"env_not_applied"`), `-> logic_err ` → `"fail"`, `timer ` → `"auto_env"`, `actor crashed` → `"crash"`, `deadlock` → `"deadlock"`.
     - Add plain-English explanations & remediation hints for `E_REQUIRES_VIOLATED`, `E_PORT_NON_TOTAL`, and `row_lock:` deadlock edges; refresh legacy prose (`hold_locks` → `lock(...)` / `transaction(...)`, `on_fail` → `catch`, `terminal_allowed_on_err` → `allow_open_on_err`).
7. **Trial 1 Authoring Specs & Studio Integration Tests Migration (`R7`, Findings #6 & #9):**
   - Migrate all 3 Trial 1 specs in `../faro-studio/tools/v01_eval/authoring/specs/` to `v0.2` (`faro = "0.2"`, formatted with `faro fmt`):
     - Convert read-only check ports in `flow1` (`checkWarmFastPath`, `checkNotBusy`, `checkIndexed`, `checkNoPending`) to `@tx_ro`.
     - Add covering `self` transitions for existing `logic_err` tags on partial `@tx_rw` ports in `flow1`/`flow2`/`flow3` (`'AlreadyExists'`, `'NotWarm'`, `'QueueEmpty'`, `'InsertRejected'`, `'DuplicateEntry'`, etc.) so `M3b` `E_PORT_NON_TOTAL` does not pollute the real Trial 1 bugs.
     - Assert in `core_projection.rs` that all 3 specs have `0` static errors, `0` `E_PORT_NON_TOTAL` counterexamples, and preserve their faithful `VIOLATED` traces (`flow1` `WarmActorObligation` leak + transient `@tx_rw` step locks; `flow2` & `flow3` `VIOLATED`).
   - Update `core_projection.rs` & `workbench_api.rs`: remove `unquote_description` test/import, update `CexStepView` struct literals (`active_blocks`, `held_locks`, drop `owner_ns`/`svg_step_id`), migrate `workbench_api.rs:108` to `add lock_scope refund_flow.lk_bad(order_row) { r2_begin_refund, r3_refund_payment, r4_release_stock, r5_complete_refund }`, qualify `settlement_db.settlement_entries`, assert `iam-showcase` in workspace discovery, and add `iam_showcase_block_groups_and_m3_sql_explainer` test.
8. **Complete Studio UI (`ui/src/`) `v0.2` Visual Sync (`R8`, Finding #3 + Missed items):**
   - Update all affected TS/React files: `api/types.ts`, `components/VerdictBanner.tsx`, `views/ArchCanvas/{ArchCanvasView.tsx, InspectorDrawer.tsx, nodes/SchemaNode.tsx}`, `ide/components/{FlowsPanel.tsx, FlowInspectorPanel.tsx, PortFloatingModal.tsx, FlowCexStepperTab.tsx, C4GraphTabView.tsx}`, `ide/c4Graph.ts`, `views/CexStepper/{WorldStateInspector.tsx, ActorSwimlanes.tsx, CexStepperView.tsx}`, `views/ProposalDiff/WhatIfSandbox.tsx`, `styles/workbench.css`, and `ide/__tests__/c4Graph.test.ts`.
   - Fix all concrete runtime bugs identified in critique:
     - `FlowsPanel.tsx:142` drop removed `flow.mode` badge.
     - `FlowInspectorPanel.tsx:98` match `e.from === step.step_id || e.from === step.name`, L375 lookup `sourceLocations[st.step_id] ?? flowLoc`, L420 drawer label `st.step_id`.
     - `c4Graph.ts:382` treat `"dispatch"` as source dispatch edge (`k !== 'dispatch' && ...`); `c4Graph.ts:404` skip `"shared"` synthetic component prefix for top-level machines.
     - `FlowCexStepperTab.tsx`, `C4GraphTabView.tsx:393-411`, `WorldStateInspector.tsx`, `ActorSwimlanes.tsx`: render `snap.active_blocks`, distinguish implicit `row_lock:` locks, and style `outcome-sql_conflict` & `outcome-rollback`.
     - `WhatIfSandbox.tsx:30` filter `//` comments (and `#`), L147 `v0.2` placeholder, L231 match `f.severity === 'block' || f.severity === 'error'`.

### Closed Decisions Table

| Decision | Choice | Status | Why / New Facts |
| :--- | :--- | :--- | :--- |
| `iam-showcase` & §8.5 outbox design (`R1`) | Path A: `OutboxLifecycle` (`'Empty' -> 'Queued' -> 'Sent'`) discharging `NotifyPasswordChangeObligation` inside `tx_commit_rotation` + `UserSecurityLifecycle` (`'Active' -> 'Rotated'`) | Accepted | Avoids `E_OBLIGATION_LEAK` on `return ok()` (`invariants.rs:219-224`), guarantees `drop_tx_scope` & `drop_version_check` vacuity kills, and keeps §8.5 concise. |
| `iam_db` `commit_outcome` (`R1`) | Default `unknown_on_err` (zero `known_rollback` relaxation) | Accepted | Proves real-world PostgreSQL defaults: on `[applied]` commit-boundary error, retry hits `'StaleSecurityStamp'` and rolls back with zero leaked obligations. |
| `faro_strict_parse.py` modes (`R2`) | Strict `File` (`require_namespace=True`, peeking past leading `DOC`) for `--files`; `allow_excerpt=True` + §6 op-lines on `03-faro-v0.2-syntax-spec.md` | Accepted | Handles leading `///` before `namespace` on disk files while validating §3.3/§3.4/§8.4 doc excerpts without weakening `--files`. |
| `verify_gates.py` artifacts & targets (`R3`) | 4 catalogs (`acme-platform`, `faro-self`, `iam-showcase`, `webhook-showcase`), `v0.2` live `z3` probe, `submitOrder` intact, `.faro/out` hashed & leak-checked for both `acme-platform` and `iam-showcase` | Accepted | Closes Finding #4 (`iam-showcase/.faro/out` unhashed) and preserves verified `checkout.faro:294` `submitOrder`. |
| `prototypes/settlement.faro` deletion (`R3`) | Delete prototype; re-point 5 `include_str!` tests + fix both `03-spec` links (L5 & L492) | Accepted | Byte-identical to `examples/webhook-showcase/.faro/app/payments/settlement.faro`; zero dangling links. |
| `faro-studio` branch & `model/` pre-split (`R4`) | Branch `v0.2` in `../faro-studio`; clean `v0.2` DTO cutover; split `model.rs` (`981` LOC) into `model/{mod,snapshot,trace,proposal}.rs`; `lib.rs` unchanged | Accepted | Every non-test `.rs` file stays `≤ 860` LOC; verified `lib.rs` compiles against `faro_engine` v0.2 unchanged. |
| `active_blocks` placement (`R4`) | Inside `TraceSnapshotDto` only (no duplicate top-level field on `CexStepDto`) | Accepted | Matches `TraceSnapshotDto.held_locks` and keeps JSON payloads lean. |
| `convert.rs` spans & `explain.rs` anchor (`R5`/`R6`) | Exact AST `Span`s (`{flow_fqn}.{step}`), delete `unquote_description` & line-scanning; exclude `redeliver_timeout`/`duplicate_deliver` in `derive_step_anchor` | Accepted | Zero string-heuristic fragility; exact match to `FlowStepView.step_id` and `sources_redeliver.rs`. |
| Trial 1 specs `M3b` totality (`R7`) | Convert read-only checks to `@tx_ro` + add `self` transitions for existing `logic_err` tags; assert zero `E_PORT_NON_TOTAL` | Accepted | Prevents `M3b` from masking the real Trial 1 bugs in `flow1`–`flow3`. |
| Complete UI sync (`R8`) | Include `FlowsPanel.tsx`, `FlowCexStepperTab.tsx`, `C4GraphTabView.tsx`, `c4Graph.ts`, `FlowInspectorPanel.tsx:98,375,420`, `WhatIfSandbox.tsx:30,147,231` | Accepted | Closes every TypeScript error and silent runtime edge-lookup regression found by `plan-critic`. |

---

## 3. Out of Scope (Owned by Later Milestones)

- **`M5a`:** Migrating `faro-lang/tools/v01_eval/` offline replay suite (`make verify-eval`) and running `cargo bench` latency suite.
- **`M5b`:** Updating shared TextMate grammars (`editors/grammars/`), migrating Starlight `learn/` portal (`make docs`), JetBrains Rider plugin (`make jetbrains-plugin`), `.github/workflows/docs.yml`, bumping version to `0.2.0`, and merging `v0.2` → `main` in both repos.
- **`M6`–`M7`:** Standalone `faro diff`, trace-driven `scenarios`, `what-if --save-proposal`, and Phase-2 C#/Rust conformance.
- **Unchanged in `M4b`:** `faro_studio_core/src/{lib.rs, review_kit.rs}` and `faro_studio_server/src/{lib.rs, main.rs, routes.rs, routes_diff.rs, routes_review.rs, security.rs, assets.rs}` (already decoupled from `.faro` syntax and compatible with `faro_engine` v0.2).

---

## 4. File Tree (`A` / `M` / `D`)

### Repository 1: `/Users/pawelr/work/faro-studio/code/faro-lang` (branch `v0.2`)

| Op | Path | Purpose / LOC Plan |
| :---: | :--- | :--- |
| `A` | `examples/iam-showcase/faro.toml` | `v0.2` manifest (`faro = "0.2"`, `std = "0.2"`) |
| `A` | `examples/iam-showcase/.faro/app/security/iam.faro` | Canonical `App::Security::Iam` multi-step SQL `transaction(iam_db)` + `read_committed` + `unknown_on_err` + `security_stamp` + `OutboxLifecycle` (`PROVED`, 100% vacuity, `0` warnings) |
| `M` | `docs/lang/03-faro-v0.2-syntax-spec.md` | Sync §8.5 to verified `iam.faro`, replace §6 L402 `(...)`, update dead `./prototypes/settlement.faro` links at L5 & L492 |
| `M` | `tools/faro_ref/faro_strict_parse.py` | Full `v0.2` LL(2) + Pratt EBNF + op-line oracle (`41` keywords, `require_namespace=True` for `--files`, `allow_excerpt=True` + §6 op-lines on `03-faro-v0.2-syntax-spec.md`) |
| `M` | `tools/ci/verify_gates.py` | Add `examples/iam-showcase`, update `run_live_z3_negative_probe` to `v0.2`, add `iam-showcase` prove/DDL commands + `.faro/out` hashing & temp-leak checks for both `acme-platform` and `iam-showcase` |
| `M` | `Makefile` | Add `examples/iam-showcase/.faro` to `verify-gates` `faro fmt --check` & update comment (`4-catalog`) |
| `D` | `docs/lang/prototypes/settlement.faro` | Retired staged prototype |
| `M` | `crates/faro_syntax/tests/v02_lexer_and_ast.rs` | Re-point `include_str!` to `examples/webhook-showcase/.faro/app/payments/settlement.faro` |
| `M` | `crates/faro_syntax/tests/v02_parser.rs` | Re-point `include_str!` to `examples/webhook-showcase/.faro/app/payments/settlement.faro` |
| `M` | `crates/faro_syntax/tests/v02_opline_and_fmt.rs` | Re-point `include_str!` to `examples/webhook-showcase/.faro/app/payments/settlement.faro` |
| `M` | `crates/faro_engine/tests/v02_expand_e0_e1.rs` | Re-point `include_str!` to `examples/webhook-showcase/.faro/app/payments/settlement.faro` |
| `M` | `crates/faro_engine/tests/v02_e2_e3.rs` | Re-point `include_str!` to `examples/webhook-showcase/.faro/app/payments/settlement.faro` |
| `M` | `docs/roadmap/milestones/m4.md` | Check off `M4a` & `M4b` items as completed |
| `M` | `docs/roadmap/progress.md` | Refresh snapshot, session log, and next-step handoff after `M4` completion |

### Repository 2: `/Users/pawelr/work/faro-studio/code/faro-studio` (new branch `v0.2`)

| Op | Path | Purpose / LOC Plan |
| :---: | :--- | :--- |
| `D` | `crates/faro_studio_core/src/model.rs` | Pre-split `981`-LOC file into `model/` directory |
| `A` | `crates/faro_studio_core/src/model/mod.rs` | Re-exports + `StudioError`, `SnapshotOptions`, `CatalogSummaryDto`, `SourceLocationDto`, `ReviewKitDto` (~180 LOC) |
| `A` | `crates/faro_studio_core/src/model/snapshot.rs` | `WorkbenchSnapshot`, `VerdictBannerDto` (`relaxations`), `TopologyDto`, `ContractsDto` (`SchemaFkDto`, `writable_by_components`, `logic_err`/`env_err`/`writes`/`ensures`/`relaxed_by`), `FlowDto` (`FlowBlockGroupDto`), `MachineDto` (~400 LOC) |
| `A` | `crates/faro_studio_core/src/model/trace.rs` | `CexTraceDto`, `CexStepDto`, `TraceSnapshotDto` (`active_blocks`), `DeadlockEdgeDto`, `StepDeltaDto` (~140 LOC) |
| `A` | `crates/faro_studio_core/src/model/proposal.rs` | `WhatIfPreview*`, `Proposal*` DTOs (~240 LOC) |
| `M` | `crates/faro_studio_core/src/convert.rs` | Exact `v0.2` AST `Span`s (`SchemaDecl`, `CompMember`, `StepDecl`, `ScopedBlock`), remove `unquote_description` & line-scanning, project `v0.2` `RenderDocument` fields (~600 LOC) |
| `M` | `crates/faro_studio_core/src/explain.rs` | Project `active_blocks` into `TraceSnapshotDto`, `derive_step_anchor` (excluding synthetic steps incl. `redeliver_timeout`/`duplicate_deliver`), classify `v0.2` + `M3` SQL actions, add `E_REQUIRES_VIOLATED`/`E_PORT_NON_TOTAL`/`row_lock:` explainers (~420 LOC) |
| `M` | `crates/faro_studio_core/tests/core_projection.rs` | Migrate inline fixtures/op-lines to `v0.2`, remove `unquote_description` check, update `CexStepView` literals, assert zero `E_PORT_NON_TOTAL` on Trial 1 specs, add `iam-showcase` discovery & `block_groups`/`M3` explainer tests |
| `M` | `crates/faro_studio_server/tests/workbench_api.rs` | Migrate `seed_acme_proposals` (`add lock_scope refund_flow.lk_bad(...)`, `add column commerce_db.orders.*`), inline fixtures, and `settlement_db.settlement_entries` op-lines to `v0.2` |
| `M` | `tools/v01_eval/authoring/specs/flow1_v1_session_reaper/{faro.toml,.faro/app/session/reaper.faro}` | Migrate Trial 1 Flow 1 to `v0.2` (`@tx_ro` read checks + total `logic_err` transitions; preserves `VIOLATED` `WarmActorObligation` leak + `@tx_rw` locks) |
| `M` | `tools/v01_eval/authoring/specs/flow2_oss_csharp_wolverine_outbox/{faro.toml,.faro/app/outbox.faro}` | Migrate Trial 1 Flow 2 to `v0.2` (total `logic_err` transitions; preserves `VIOLATED` outbox dual-residency/leak) |
| `M` | `tools/v01_eval/authoring/specs/flow3_oss_rust_hyperswitch_payouts/{faro.toml,.faro/app/payouts.faro}` | Migrate Trial 1 Flow 3 to `v0.2` (total `logic_err` transitions; preserves `VIOLATED` double-disbursement/leak) |
| `M` | `ui/src/api/types.ts` | Clean `v0.2` TypeScript DTOs (`SchemaFkDto`, `FlowBlockGroupDto`, `RelaxationLedgerDto`, `TraceSnapshotDto.active_blocks`) |
| `M` | `ui/src/components/VerdictBanner.tsx` | Render `banner.relaxations` (replacing `assumptions` & `design_only_invariants`) |
| `M` | `ui/src/views/ArchCanvas/{ArchCanvasView.tsx,InspectorDrawer.tsx,nodes/SchemaNode.tsx}` | Render `writable_by_components`, `datastore_fqn`, `is_auto_increment`, `fks`, `logic_err`/`env_err`/`writes`/`relaxed_by`, `block_groups` |
| `M` | `ui/src/ide/c4Graph.ts` | Recognize `"dispatch"` source edges (L382) and top-level `"shared"` machines (L404) |
| `M` | `ui/src/ide/components/FlowsPanel.tsx` | Remove retired `flow.mode` badge (L142) |
| `M` | `ui/src/ide/components/FlowInspectorPanel.tsx` | Render `block_groups` (`transaction`/`lock`), fix outgoing edge filter `e.from === step.step_id \|\| e.from === step.name` (L98), update `sourceLocations[st.step_id]` (L375) & tab label `st.step_id` (L420) |
| `M` | `ui/src/ide/components/PortFloatingModal.tsx` | Render `logic_err`, `env_err`, `writes`, `ensures`, `relaxed_by` |
| `M` | `ui/src/ide/components/FlowCexStepperTab.tsx` | Render `snap.active_blocks`, distinguish `row_lock:` locks, style `sql_conflict`/`rollback` |
| `M` | `ui/src/ide/components/C4GraphTabView.tsx` | Surface `active_blocks` and distinguish `row_lock:` locks in live CEX overlay strip (L393–411) |
| `M` | `ui/src/views/CexStepper/{WorldStateInspector.tsx,ActorSwimlanes.tsx,CexStepperView.tsx}` | Display `snap.active_blocks`, distinguish `row_lock:` locks, style `sql_conflict`/`rollback` chips, update `relaxations` copy |
| `M` | `ui/src/views/ProposalDiff/WhatIfSandbox.tsx` | Filter `//` comments (L30), update `v0.2` placeholder (L147), match `'block'` severity (L231) |
| `M` | `ui/src/styles/workbench.css` | Add chip/badge classes for `outcome-sql_conflict`, `outcome-rollback`, and `transaction` block groups |
| `M` | `ui/src/ide/__tests__/c4Graph.test.ts` | Update mock `WorkbenchSnapshot` fixture to `v0.2` DTOs + test `"dispatch"` edge, `"shared"` machine, `block_groups`, and `active_blocks` |

---

## 5. Reuse Map

- **`faro_syntax` (`crates/faro_syntax/src/syntax/{token.rs, parser/*, opline.rs}`):** Authoritative grammar source for `tools/faro_ref/faro_strict_parse.py` (`41` `RESERVED_KEYWORDS`, left-factoring, op-lines).
- **`crates/faro_engine/tests/m3_sql_e3.rs`:** Proven `M3c` `transaction(iam_db)` + `OutboxLifecycle` + bounded `stamp` proof pattern reused directly for `examples/iam-showcase/.faro/app/security/iam.faro`.
- **`faro_engine::query::render::model` & `faro_engine::check::e3::TraceSnapshot`:** Already exposes `RenderDocument`, `FlowBlockGroup`, `RelaxationLedgerEntry`, `SchemaView`, `SchemaFkView`, `PortContractView`, `TraceSnapshot.active_blocks`, and `row_lock:<schema>` entries — consumed thinly by `faro_studio_core` with zero engine duplication.
- **`faro_syntax::syntax::ast::{DatastoreDecl, SchemaDecl, ComponentDecl, CompMember, FlowDecl, FlowStepItem, ScopedBlock, StepDecl}`:** Existing exact `Span` fields replace `find_line_within` and `find_member_end_line` in `faro_studio_core/src/convert.rs`.
- **`faro_studio_core/src/{lib.rs, review_kit.rs}` & `faro_studio_server/src/*`:** Reused unchanged without edits.

---

## 6. Phased Implementation Steps

### Phase 1 (`M4a`): `examples/iam-showcase/` & `03-faro-v0.2-syntax-spec.md` Sync
1. Author `examples/iam-showcase/faro.toml` and `examples/iam-showcase/.faro/app/security/iam.faro` per locked `R1` (Path A + default `read_committed` + default `unknown_on_err` + active `crash_between_steps` + `UserSecurityLifecycle` `'Active' -> 'Rotated'` + `OutboxLifecycle` `'Empty' -> 'Queued' -> 'Sent'` + `rotate_password_flow` + `drain_mail_outbox_flow`).
2. Format with `./target/debug/faro fmt examples/iam-showcase/.faro` and verify `faro prove --vacuity --format json examples/iam-showcase` returns `ok: true`, `errors: 0`, `warnings: 0`, `smt_solver: "z3"`, and `killed == total` (`≥ 3`, verifying both `drop_tx_scope` and `drop_version_check` fire).
3. Update `docs/lang/03-faro-v0.2-syntax-spec.md` §8.5 (verbatim match to `iam.faro`), §6 L402 (`order_id: input.order_id`), and L5 + L492 (`../../examples/webhook-showcase/.faro/app/payments/settlement.faro`).

### Phase 2 (`M4a`): `faro_strict_parse.py`, `verify_gates.py`, `Makefile` & Prototype Cleanup
1. Rewrite `tools/faro_ref/faro_strict_parse.py` per locked `R2` (`41` keywords, `DOC` vs. `//`/`////+`, `require_namespace=True` for `--files`, `allow_excerpt=True` + §6 op-lines on `03-faro-v0.2-syntax-spec.md`).
2. Update `tools/ci/verify_gates.py` per locked `R3` (4 catalogs, `v0.2` live `z3` probe, `prove:iam-showcase` + `packet:iam-ddl`, `.faro/out/` artifact hashing & `assert_no_temp_leak` for both `acme-platform` [>= 3] and `iam-showcase` [>= 1]).
3. Update `Makefile` `verify-gates` `faro fmt --check` to include `examples/iam-showcase/.faro`.
4. Delete `docs/lang/prototypes/settlement.faro` and re-point the 5 `include_str!` test paths.
5. Run `make verify-gates` and `make verify-determinism`.

### Phase 3 (`M4b`): Sibling `../faro-studio` Rust Crates (`faro_studio_core`)
1. Create and switch to branch `v0.2` in `/Users/pawelr/work/faro-studio/code/faro-studio`.
2. Pre-split `crates/faro_studio_core/src/model.rs` into `model/{mod.rs, snapshot.rs, trace.rs, proposal.rs}` per locked `R4` (with `///` docs on every public type/field and `BTreeMap` everywhere).
3. Update `crates/faro_studio_core/src/convert.rs` per locked `R5` (exact AST `Span`s, delete `unquote_description`/`find_line_within`/`find_member_end_line`, clean `v0.2` DTO mapping).
4. Update `crates/faro_studio_core/src/explain.rs` per locked `R6` (`TraceSnapshotDto.active_blocks`, `derive_step_anchor`, `v0.2`/`M3` action classification, `E_REQUIRES_VIOLATED`/`E_PORT_NON_TOTAL`/`row_lock:` explainers).
5. Verify `cargo check --workspace --all-targets` compiles `faro_studio_core` and `faro_studio_server` cleanly without touching `lib.rs` or `faro_studio_server/src/*`.

### Phase 4 (`M4b`): Trial 1 Specs, Studio Integration Tests & UI `v0.2` Sync
1. Migrate all 3 Trial 1 specs under `../faro-studio/tools/v01_eval/authoring/specs/` to `v0.2` per locked `R7` (`@tx_ro` read checks, covering `logic_err` `self` transitions, formatted with `faro fmt`).
2. Update `core_projection.rs` and `workbench_api.rs` per locked `R7` (including zero `E_PORT_NON_TOTAL` assertion on Trial 1 specs, `iam-showcase` discovery + `block_groups`/`M3` explainer tests, and `add lock_scope refund_flow.lk_bad(...)`).
3. Update all listed `ui/src/` files per locked `R8`, then run `make -C ../faro-studio ci-all` (`fmt-check`, Clippy `-D warnings`, `≥ 90%` line coverage, `pnpm typecheck`, `pnpm test`, `pnpm build`).

### Phase 5: Verification, Independent Review & Roadmap Sync
1. Re-run `make verify-gates` (and `make verify-determinism`) in `faro-lang` and `make -C ../faro-studio ci-all` in `../faro-studio`.
2. Run `fresh-context-review` (or `fresh-context-review-loop`) across the `M4` changes, fix any valid findings with regression tests, and re-run gates.
3. Update `docs/roadmap/milestones/m4.md` and `docs/roadmap/progress.md`.

---

## 7. Must-Fail Matrix (8 Blocking Tests)

| # | Test / Gate | Target | Expected Blocking Outcome |
| :-: | :--- | :--- | :--- |
| 1 | `faro prove --vacuity --format json examples/iam-showcase` | `faro-lang` (`M4a`) | Exit `0`, `ok: true`, `errors: 0`, `warnings: 0`, `smt_solver: "z3"`, `killed == total` (`≥ 3`, exercising `drop_tx_scope` & `drop_version_check` under default `read_committed` + `unknown_on_err` + `crash_between_steps`). |
| 2 | `python3 tools/faro_ref/faro_strict_parse.py .` + `--files examples/**/*.faro` | `faro-lang` (`M4a`) | Exit `0` with `0` lex/parse/op-line errors on `03-faro-v0.2-syntax-spec.md` (`allow_excerpt=True` + §6) and all 4 disk catalogs (`require_namespace=True`, incl. leading `///`). |
| 3 | `make verify-gates` | `faro-lang` (`M4a`) | Exit `0`, `≥ 90%` coverage, `0` warnings, `faro fmt --check` clean on all 4 catalogs, live `z3` probe catches `E_CONTRACT_MISMATCH` (`SMT counterexample found`), zero references to deleted `prototypes/settlement.faro`. |
| 4 | `make verify-determinism` (or `emit_determinism_manifest` parity) | `faro-lang` (`M4a`) | Zero temp-path leakage across all 4 catalogs + both `acme-platform/.faro/out` (`≥ 3`) and `iam-showcase/.faro/out` (`≥ 1`) artifacts hashed with identical cross-OS SHA-256 manifests. |
| 5 | `cex_stepper_trial1_flow1_snapshot` (`core_projection.rs`) | `faro-studio` (`M4b`) | All 3 migrated `v0.2` Trial 1 specs load with `0` static errors and `0` `E_PORT_NON_TOTAL` violations, reporting `VIOLATED` with ground-truth `TraceSnapshot`, transient `@tx_rw` locks, `WarmActorObligation` leak, and plain-English explanations. |
| 6 | `iam_showcase_block_groups_and_m3_sql_explainer` (`core_projection.rs`) | `faro-studio` (`M4b`) | `examples/iam-showcase` projects `FlowBlockGroupDto` (`kind == "transaction"`), `relaxations`, `writable_by_components`, exact AST-span `source_locations` (`{flow_fqn}.{step}`), and `explain_cex` classifies `sql_conflict` / `rollback` / `E_REQUIRES_VIOLATED` / `E_PORT_NON_TOTAL` / `row_lock:`. |
| 7 | `proposal_approve_allow_unknown_refuses_violated_and_stale_409` (`workbench_api.rs`) | `faro-studio` (`M4b`) | `v0.2` op-lines (`add lock_scope refund_flow.lk_bad(...)`, `add column commerce_db.orders.*`) pass full HTTP CAS flow (`VIOLATED` → `422` even with `allow_unknown: true`, `UNKNOWN` → `200` only with `allow_unknown: true`, stale → `409 E_STALE_BASE`). |
| 8 | `make -C ../faro-studio ci-all` | `faro-studio` (`M4b`) | Exit `0`: Rust `fmt-check`, Clippy (`-D warnings`), `≥ 90%` line coverage, `pnpm typecheck`, `pnpm test` (Vitest incl. `c4Graph.test.ts` `"dispatch"`/`"shared"`/`block_groups`/`active_blocks`), and `pnpm build`. |

### Non-Blocking Nice-to-Have
- Optional `--self-test` flag in `tools/faro_ref/faro_strict_parse.py` asserting rejection of legacy `v0.1` syntax (`description "..."`, `hold_locks`).
- Manual browser smoke check of `make -C ../faro-studio dev-server` serving `examples/iam-showcase`.

---

## 8. Edge Cases & Soundness Risks

| Risk / Edge Case | Why It Matters | Mitigation |
| :--- | :--- | :--- |
| **`iam-showcase` commit-boundary `unknown_on_err` retry** | Under default `unknown_on_err`, `[applied]` commit-boundary error retries `tx_commit_rotation` with stale `seen_stamp == 0`. | Verify `update_password_guarded` cleanly returns `'StaleSecurityStamp'` on attempt 2 (rolling back attempt 2 with zero leaked obligations since attempt 1 already discharged `NotifyPasswordChangeObligation` into `OutboxLifecycle = 'Queued'`). |
| **Determinism & temp-path leakage across 4 catalogs** | Unhashed `.faro/out` artifacts or `HashMap` ordering break cross-OS SHA-256 parity. | Hash & leak-check both `acme-platform/.faro/out` and `iam-showcase/.faro/out` in `verify_gates.py`; `BTreeMap`/`BTreeSet` everywhere in `faro_studio_core`. |
| **Trial 1 spec migration vs. `M3b` `E_PORT_NON_TOTAL`** | Naive `@tx_rw` translation would trigger spurious `E_PORT_NON_TOTAL` errors that mask the real Trial 1 bugs. | Use `@tx_ro` for read-only check ports, add covering `self` transitions for existing `logic_err` tags, and assert zero `E_PORT_NON_TOTAL` counterexamples in `core_projection.rs`. |
| **IDE edge/source lookup drift (`step_id` vs. `step.name` / `::`)** | `v0.2` uses `<flow_fqn>.<step_name>` for `FlowStepView.step_id` and `FlowEdgeView.from`. | Align `convert.rs`, `explain.rs` (`derive_step_anchor`), `FlowInspectorPanel.tsx:98,375,420`, and `c4Graph.ts:382,404` on the exact `v0.2` format. |
| **File size ceiling (`≤ 1,000` non-test LOC) & `≥ 90%` coverage** | `model.rs` sits at `981` LOC today. | Pre-split `model.rs` into 4 cohesive submodules (`≤ 400` LOC each) and delete dead `convert.rs` helpers (`unquote_description`, line-scanners). |
| **Honest `UNKNOWN` preservation in Studio** | Studio must never hide `UNKNOWN(reason)` verdicts. | Keep `VerdictBannerDto.unknowns`, `ApproveOptions::allow_unknown`, and `honest_unknown_verdict_and_vacuity_banner` intact. |

---

## 9. Step 7b Consistency Pass & Contract Checklist

| Slot | Lock (`Accepted` / `Provisional`) | Verification |
| :--- | :--- | :--- |
| **Grammar / AST / IR** | `Accepted` — Zero `.faro` grammar/AST changes; `faro_strict_parse.py` mirrors locked `v0.2` `41`-keyword EBNF (`token.rs` + `03-spec` §5–§6); `faro_studio_core` consumes `faro_syntax` AST `Span`s & `faro_engine::query::render::model` directly with zero engine duplication. | Locked in `R2`, `R4`, `R5`, `R9`. |
| **Determinism & bounds** | `Accepted` — `BTreeMap`/`BTreeSet` everywhere in `faro_studio_core::model/*`, `convert.rs`, `explain.rs`; `verify_gates.py` hashes sorted SHA-256 entries across all 4 catalogs + both `.faro/out` dirs with `assert_no_temp_leak`; `UNKNOWN(reason)` preserved verbatim. | Locked in `R3`, `R4`, §8. |
| **Diagnostics & provenance** | `Accepted` — Live `z3` probe asserts `E_CONTRACT_MISMATCH` (`SMT counterexample found`); `explain.rs` covers `E_OBLIGATION_LEAK`, `E_INVARIANT_VIOLATED`, `E_LOCK_ORDER_CYCLE`, `E_SELF_DEADLOCK`, `E_COUNTER_OVERFLOW`, `E_DETERMINISTIC_ESCALATION`, `E_REQUIRES_VIOLATED`, `E_PORT_NON_TOTAL`, and `row_lock:`; `core_projection.rs` asserts zero `E_PORT_NON_TOTAL` on Trial 1 specs. | Locked in `R3`, `R6`, `R7`. |
| **CLI & MCP contract** | `Accepted` — Zero breaking CLI/MCP flag changes in `faro_cli`; Studio HTTP routes unchanged (`/api/workspace`, `/api/what-if`, `/api/proposals*`, `/api/review*`) with clean `v0.2` JSON DTO parity between `faro_studio_core/src/model/*` and `ui/src/api/types.ts`. | Locked in `R4`, `R8`. |
| **Self-model & examples** | `Accepted` — Adds 4th canonical catalog `examples/iam-showcase/` (`PROVED`, `0` warnings, `100%` vacuity kills), syncs `03-spec` §8.5/§6/L5/L492, deletes `docs/lang/prototypes/settlement.faro`, migrates 3 Studio Trial 1 specs to `v0.2`, keeps `examples/acme-platform`, `examples/faro-self`, and `examples/webhook-showcase` green. | Locked in `R1`, `R3`, `R7`. |
| **Performance gate** | `Accepted` — `examples/iam-showcase` `faro prove --vacuity` stays `< 200 ms` warm (matching `m3_sql_e3.rs` `< 30 ms` warm); `make verify-gates` and `make -C ../faro-studio ci-all` run cleanly without regressions. | Locked in `R1`, Must-Fail #1/#3/#8. |

**Consistency Pass Result:** **GO — ready to implement.** Every slot is `Accepted`, every `plan-critic` finding (`#1`–`#9`) is resolved concretely, and zero open design decisions remain.

---

## 10. Success Criteria

- [ ] `make verify-gates` passes cleanly in `faro-lang` (`make ci` `≥ 90%` coverage, `0` warnings, `faro fmt --check` clean on all 4 catalogs, `faro_strict_parse.py` `0` errors on `03-faro-v0.2-syntax-spec.md` + all 4 catalogs, `verify_gates.py --check-examples --require-z3` `100%` vacuity kills + live `z3` probe).
- [ ] `make verify-determinism` passes cleanly across all 4 catalogs (including both `acme-platform/.faro/out` and `iam-showcase/.faro/out` artifacts).
- [ ] `docs/lang/prototypes/settlement.faro` deleted with zero stale `include_str!` or doc links.
- [ ] `make -C ../faro-studio ci-all` passes cleanly on `../faro-studio` branch `v0.2` (`fmt-check`, Clippy `-D warnings`, `≥ 90%` line coverage, `pnpm typecheck`, Vitest, production `ui/dist/` build).
- [ ] Zero `unsafe`, zero `#[allow(dead_code)]`, every non-test `.rs` file `≤ 1,000` LOC in both repositories.
- [ ] Independent `fresh-context-review` (or `fresh-context-review-loop`) clears (`Critical: 0, High: 0`), and `docs/roadmap/milestones/m4.md` + `docs/roadmap/progress.md` are updated.
