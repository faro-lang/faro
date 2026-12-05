# M2 Plan: `faro_engine` Core `v0.2` Rewrite, 3 Canonical Catalogs, Query/LSP/CLI Cutover & `v0.1` Deletion

> **Status:** **GO — ready to implement** (v1.0, 2026-12-05 — locked after adversarial `plan-critic` audit [`m2-engine-v02.review.md`](m2-engine-v02.review.md), user path selection, and Step 7b contract consistency pass)  
> **Target Milestone:** `M2` (`M2a` → `M2b` → `M2c` → `M2d`) on branch `v0.2`  
> **Milestone Tracker:** [`docs/roadmap/milestones/m2.md`](../roadmap/milestones/m2.md)  
> **Specs & Guardrails:** [`AGENTS.md`](../../AGENTS.md), [`docs/lang/03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md), [`docs/lang/prototypes/settlement.faro`](../lang/prototypes/settlement.faro), [`docs/roadmap/roadmap.md`](../roadmap/roadmap.md), [`docs/roadmap/milestones/m1.md`](../roadmap/milestones/m1.md), [`docs/roadmap/known-issues-later.md`](../roadmap/known-issues-later.md)

---

## 1. Example Usage

### 1.1 Slice `M2a` API Verification (Side-by-Side `faro_engine::v02`)

```rust
use faro_engine::v02::{catalog::Catalog, check_static_e0_e1};

let cat = Catalog::from_sources(
    "webhook-showcase",
    &[
        ("app/payments/webhooks.faro", WEBHOOKS_V02_SRC),
        ("app/payments/settlement.faro", include_str!("../../../docs/lang/prototypes/settlement.faro")),
    ],
);
let report = check_static_e0_e1(&cat);
assert!(report.is_ok(), "diagnostics: {:?}", report.diagnostics);
assert!(report.expanded.origins.contains_key("App::Payments::Webhooks::PspSettlementWebhook"));
assert_eq!(
    report.resolved.schemas["App::Payments::Settlement"]["settlement_db.dedup_claims"].datastore_fqn,
    "App::Payments::Settlement::settlement_db"
);
```

### 1.2 End-of-`M2` CLI & MCP Verification (Post-`M2d` Atomic Cutover)

```bash
faro check examples/webhook-showcase
# OK: 0 errors, 0 warnings (semantic_digest=sha256:...)

faro prove --vacuity examples/webhook-showcase
# PROVED App::Payments::Settlement::handle_settlement (states=..., vacuity=2/2 killed, W_VACUOUS_INVARIANT=0)

faro prove --vacuity examples/acme-platform
faro prove --vacuity examples/faro-self
# PROVED all flows, 0 errors, 0 W_VACUOUS_INVARIANT

faro packet --format ddl --subject App::Payments::Settlement examples/webhook-showcase
# CREATE TABLE settlement_entries (
#   entry_id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
#   ...
# );

faro what-if examples/webhook-showcase \
  --ns App::Payments::Settlement \
  --op "del handle_settlement.s2_claim_dedup"
# VIOLATED at_most_one_settlement (counterexample trace: 2 concurrent deliveries -> writes == 2)
```

---

## 2. Decisions (Locked)

We adopt **Path B (Hybrid)** — combining all architectural, reuse, soundness, and staging hardening from `plan-critic` with preserving `TrustedContract` + `relax_derived_perm` in `M2b` and deferring `E_PORT_NON_TOTAL` to `M3b` alongside guarded SQL writes:

1. **Neutral AST-independent shared modules extracted upfront in `M2a`:** Move `manifest`, `discover_core`, `graph_cycles`, `interval`, `smt_solver`, and `render_shared/{layout, html_assets}` into neutral modules that both `v0.1` and `v02` import during `M2a`–`M2c` and that survive `M2d` deletion untouched (`CachedDiskEntry` stays version-specific because it holds parsed `File`).
2. **Side-by-side `pub mod v02` staging (`M2a`–`M2c`) with zero `#[allow(dead_code)]`:** Mirror `M1` `R1` — keep cross-slice `v02` types, fields, and functions `pub` (with `///` docs and `# Errors` on `Result` fns) during `M2a`–`M2c`, place `v02/catalog/overlay.rs` in `M2c` (where `v02::ide` first uses it), and gate every slice on **`≥ 92%` line coverage of `src/v02/*`** plus green `make ci` (`≥ 90%` workspace coverage).
3. **Strict encapsulation for nested `schema`, opaque handle exemption for `Id<...>`, & `E_PRIVATE_IN_PUBLIC_SIGNATURE` scope:** Effective schema visibility is `narrower_vis(datastore.vis, schema.vis)` (`E_SCHEMA_EXCEEDS_DATASTORE_VIS` if wider than enclosing datastore); fix BOTH §3.4 and §8.4 in `03-faro-v0.2-syntax-spec.md` (`pub datastore commerce_db` + `inventory_holds.order_id: Id<commerce_db.orders>` breaking the mutual non-null FK cycle). `E_PRIVATE_IN_PUBLIC_SIGNATURE` applies to `pub port`, `pub struct`, `pub type`, and `pub extern fn` signatures (matching `v0.1` `ports.rs`): opaque `Id<db.schema>` is permitted even when `db`/`schema` are `internal` (keeping `settlement.faro:23` unchanged), while `Row<internal>` / `Pick<internal>` / `Fk<internal>` in those signatures remain rejected; intra-datastore `Fk<same_db.internal_schema(col)>` inside a `pub schema` is a relational table constraint and is permitted (matching §3.4/§8.4 and `acme-platform` `checkout.faro`). Explicit `Visibility::Internal` is accepted silently in `E0` and stripped canonically by `faro fmt`.
4. **Honest `M2b` `transaction(db)` boundary & `TrustedContract` retention:** In `M2b`, `E3` emits `VerdictStatus::Unknown("m3_tx_semantics_pending")` unconditionally for **any** flow containing `FlowStepItem::Transaction` (zero soundness hole, zero throwaway flattening code; `M2a` `E0`/`E1` and `M2c` `query`/`patch`/`render`/`ide` handle `Transaction` fully). Keep `TrustedContract` (Decision 1 / `V1`) + `relax_derived_perm` vacuity mutant in `M2b`; defer `E_PORT_NON_TOTAL` to `M3b` alongside guarded SQL writes (`UPDATE ... WHERE`).
5. **Unified `port.requires` with dedicated `E_REQUIRES_VIOLATED`:** Retire all 10 `on invoke` invariants (**5** in `acme-platform`, **5** in `faro-self`) and `on_invoke*.rs` (`2,232` LOC). `E2a` (`requires.rs`) verifies data-only conjuncts (interval/nullability/`bool_const` + cross-field equalities, emitting `W_UNKNOWN_VERDICT` with `UNKNOWN(unsupported_requires_expr)` for unsupported non-interval data expressions); `E3` checks state/mixed + `SigmaPred::InputBoolFact` conjuncts at every callsite, emitting `Counterexample.code = "E_REQUIRES_VIOLATED"` on failure and staying non-blocking when `vacuity.rs` probes `target_inv_fqn.is_some()`. `vacuity.rs` probes `flow.enforces` invariants only (not `port.requires`); `port.requires`-only flows in `faro-self` (`mcp_slice_flow`, `mcp_packet_flow`, `render_catalog_flow`) are verified directly by `E2a`/`E3` and covered by explicit `E_REQUIRES_VIOLATED` tests (e.g., Self-mutant 4).
6. **Pre-cutover 3-catalog verification & curated behavioral `M2d` test port:** Stage in-memory `v0.2` ports of `webhook-showcase`, `acme-platform`, and `faro-self` inside `M2b`/`M2c` tests before cutover; in `M2d`, migrate 100% of soundness, vacuity, `what-if`, `propose`, `packet`/DDL, `render`, `ide`, `studio_bridge`, and CLI/MCP/LSP behavioral/regression tests while pruning strictly `v0.1`-only syntax tests (`on invoke`, `hold_locks`, `...table[cols]` spreads), keeping workspace coverage `≥ 90%`.

### Closed Decisions Table

| Decision | Choice | Status | Why / New Facts |
|---|---|---|---|
| Plan scope & path | Full `M2` (`M2a`–`M2d`), Path B Hybrid | Accepted | Locks all interfaces, 9 pre-splits, and `M2d` cutover upfront |
| Neutral shared modules | Extract `catalog/{manifest,discover_core}`, `check/{graph_cycles,interval,smt_solver}`, `query/render_shared/{layout,html_assets}` in `M2a` | Accepted | Eliminates `M2d` deletion trap & `v0.1` private/type mismatches (`CachedDiskEntry` stays version-specific; `SmtQueryOutcome` preserved) |
| Side-by-side staging & zero `dead_code` | `pub mod v02` (`M2a`–`M2c`) with `pub` cross-slice APIs + `///` docs; `v02/catalog/overlay.rs` staged in `M2c`; promote & delete `v0.1` in `M2d` | Accepted | Zero `#[allow(dead_code)]`, green `make ci` at every slice |
| Per-slice coverage gate | `≥ 92%` line coverage on `src/v02/*` in `M2a`/`M2b`/`M2c` + `≥ 90%` workspace coverage in `make ci` | Accepted | Prevents coverage cliff when `v0.1` code & tests are deleted in `M2d` |
| Nested `schema` visibility | `narrower_vis(datastore.vis, schema.vis)` + `E_SCHEMA_EXCEEDS_DATASTORE_VIS`; fix `03` §3.4 & §8.4 (`pub datastore commerce_db` + break mutual FK cycle with `Id<commerce_db.orders>`) | Accepted | Matches `component`/`port` encapsulation; resolves §3.4/§8.4 `E_SCHEMA_FK_CYCLE` |
| Opaque `Id<internal>` & `pub schema` `Fk<internal>` | `E_PRIVATE_IN_PUBLIC_SIGNATURE` applies to `pub port`/`struct`/`type`/`extern fn` signatures (exempting opaque `Id<db.schema>`, rejecting `Row`/`Pick`/`Fk` of internal schemas); intra-datastore `Fk<same_db.internal_schema(col)>` inside a `pub schema` is a relational table constraint and is permitted | Accepted | Keeps `settlement.faro:23`, `03` §3.4/§8.4, and `acme-platform` `checkout.faro` valid without leaking table layouts in public APIs |
| Explicit `Visibility::Internal` | Accepted silently in `E0`; normalized away by `faro fmt` | Accepted | Unformatted files verify cleanly |
| `faro` version gate & `parse_manifest` | `parse_manifest(src, default_version)`; `v02` requires `faro = "0.2"` (manifest & optional file header; `"0.1"` emits `E_UNSUPPORTED_FARO_VERSION`); `from_sources` sets `libs["std"] = "0.2"` | Accepted | Prevents false rejections when `faro` is omitted in `v0.2` manifests |
| `semantic_digest` normalization | Strip `///` `description`, all `Comment`/`trailing_comments`, and `RelaxationEntry.text` before `v02::fmt::format_file` + `sha256_hex` | Accepted | Prose-only edits never perturb `semantic_digest` |
| Go-style qualification | Bare names resolve only in current file; non-`pub` `import Ns::{...}` emits `E_BARE_ITEM_IMPORT`; `pub import Ns::{...}` facades permitted | Accepted | Locked in `03` §3.2 |
| User-namespace `use` hooks | `use App::...::m` validates namespace existence in `E0`; invoking non-`std` `@m` emits `E_UNSUPPORTED_USER_MACRO`; unrecognized `@m` emits `E_UNKNOWN_MACRO` | Accepted | Forward-compatible `03` §7.2 guardrail; user `pub macro` is post-`M5` |
| `W_EXTERNAL_IO_IN_TXN` placement | Checked in `v02/check/e1_graph.rs` (not `e0_resolve/flows.rs`) | Accepted | Matches `03` §3.7 line 196 & `roadmap.md` line 126 |
| `transaction(db)` in `M2b` vs `M3a` | `M2a`/`M2c` support `Transaction` fully in `E0`/`E1`/`query`/`patch`/`render`/`ide`; `M2b` `E3` unconditionally emits `VerdictStatus::Unknown("m3_tx_semantics_pending")` on any flow containing `FlowStepItem::Transaction` | Accepted | Zero soundness hole and zero throwaway flattening code before `M3a` |
| `E_PORT_NON_TOTAL` & `TrustedContract` | Keep `TrustedContract` + `relax_derived_perm` in `M2b`; defer `E_PORT_NON_TOTAL` to `M3b` alongside guarded SQL writes | Accepted | Preserves `acme-platform` ~8 partial `writes` ports & vacuity killers cleanly |
| `port.requires` unification & `E3` code | `E2a` checks data conjuncts + `bool_const: Option<bool>` (`W_UNKNOWN_VERDICT` on unsupported data exprs); `E3` checks state/mixed + `SigmaPred::InputBoolFact` emitting `E_REQUIRES_VIOLATED` (non-blocking when `vacuity.rs` sets `target_inv_fqn.is_some()`); `vacuity.rs` probes `flow.enforces` invariants only (not `port.requires`) | Accepted | Clean separation from `E_INVARIANT_VIOLATED`; preserves `faro-self` Self-mutant 4 & `skip_step` vacuity without synthetic vacuity probes |
| Scoped `lock(l) { ... }` in `M2` | Full `E0` validation, `E1` nested rank-order + `E_LOCK_HELD_ACROSS_EXTERNAL_IO`, `M2b` `E3` RAII acquire/release on all exits (including early-exit `goto` as in `faro-self/host.faro:330`) | Accepted | Required by `acme-platform` (`refresh_session_flow`) and `faro-self` (`host.faro`) |
| `machine` defaults & `require_states` in `requires` | Default `initial` = `absent` if declared else `states[0]`; `expand/file.rs` expands `require_states(...)` inside `PortBody.requires` with `OriginSpan` | Accepted | Required by `settlement.faro:61,84` and `acme-platform` `persistConfirmed` |
| `M2d` test migration | Curated behavioral port (100% behavioral/soundness/regression coverage kept, `v0.1`-only syntax tests pruned; inline `#[cfg(test)]` migrated); pre-cutover in-memory 3-catalog proofs in `M2b`/`M2c` | Accepted | Avoids 44k-LOC blind churn while protecting `≥ 90%` workspace coverage |

### Studio Bridge (`RenderDocument` / `TraceSnapshot`) `v0.2` Delta Contract (for `M2c` & `M4b`)

| Struct | `v0.1` Field(s) | `v0.2` Field(s) (Zero-Dep Pure Rust) | Notes for `M4b` `faro-studio` Sync |
|---|---|---|---|
| `FlowView` | `hold_locks: Vec<LockSpanView>` | `block_groups: Vec<FlowBlockGroup>` (`id`, `kind: Transaction \| Lock`, `target_fqn`, `step_ids`) + `hold_locks` retired | Studio renders nested `transaction`/`lock` groups directly from `block_groups` |
| `TraceSnapshot` | `held_locks`, `step_locks_used`, `waiting_on`, `actor_obligations`, `partition_obligations` | Adds `active_blocks: BTreeMap<usize, Vec<String>>` (`actor -> active block labels/targets`) | Zero engine re-simulation in `faro-studio` |
| `PortContractView` | `fails`, `env`, `ensures_ok`, `assumes`, quoted `description` | `logic_err`, `env_err`, `requires`, `ensures`, `relaxed_by`, unescaped `description: Option<String>` | Eliminates `unquote_description` & raw line-scanning in `faro_studio_core/src/convert.rs` |
| `SchemaView` | `owner: Option<String>` | `datastore_fqn: String`, `writable_by_components: Vec<String>`, `pk_cols`, `unique_sets`, `fks` | Multi-writer schema ownership visible in Studio |
| `VerdictBanner` | `assumptions` | `relaxations` (with `relaxed_by` ledger + `E_REQUIRES_VIOLATED` failure mapping) | Honest `UNKNOWN(m3_tx_semantics_pending)` preserved verbatim |

---

## 3. Out of Scope (Owned by Later Milestones)

- **M3 (Deep `E3` SQL Semantics):** Multi-step `transaction(db)` undo snapshots & mid-tx crash rollback (`M3a`), commit-boundary `unknown_on_err`, post-tx crash `scope: flow` `E_OBLIGATION_LEAK`, reentrant implicit row write-locks, `read_committed` vs. `repeatable_read`/`snapshot`/`serializable` isolation & `'SerializationConflict'`, `E_PORT_NON_TOTAL` on unguarded SQL writes (`M3b`), and bounded `counter` version-stamp `let` registers (`M3c`).
- **M4 (`iam-showcase`, `verify-gates` & `faro-studio`):** Adding `examples/iam-showcase`, rewriting `tools/faro_ref/faro_strict_parse.py` and `tools/ci/verify_gates.py`, deleting `docs/lang/prototypes/settlement.faro`, and syncing `../faro-studio`.
- **M5 (Eval, Learn Portal, Grammars, Rider & `v0.2.0`):** Migrating `tools/v01_eval/`, `editors/grammars/`, `editors/jetbrains/`, `learn/`, `.github/workflows/docs.yml`, and bumping `Cargo.toml` to `0.2.0`.
- **M6–M7 & `v0.3+`:** `faro diff`, trace-driven `scenarios`, `what-if --save-proposal`, Phase-2 C#/Rust conformance, and user-defined `pub macro` templates.

---

## 4. Pre-Split Plan (`≤ 1,000` Non-Test LOC Ceiling)

### 4.1 All 9 Near-Ceiling Files (`≥ 890` Non-Test LOC) Authored Pre-Split in `v02/`

| # | Current `v0.1` File | Non-test LOC | Target Slice | Pre-Split Submodules in `v02/` (target `≤ 650` LOC each) |
|---|---|---|---|---|
| 1 | `check/e3/explore/actor.rs` | 986 | `M2b` | `explore/actor.rs`, `explore/actor_outcomes.rs`, `explore/actor_locks.rs` |
| 2 | `check/e3/explore/invariants.rs` | 894 | `M2b` | `explore/invariants.rs`, `explore/eval_pred.rs`, `explore/trace_snapshot.rs` |
| 3 | `query/render/extract_scope.rs` | 986 | `M2c` | `render/extract_scope.rs`, `render/extract_scope_diag.rs` |
| 4 | `query/render/extract.rs` | 985 | `M2c` | `render/extract.rs`, `render/extract_banner.rs` |
| 5 | `query/render/html.rs` | 984 | `M2c` | `render/html.rs`, `render/html_sections.rs` |
| 6 | `query/what_if/eval.rs` | 974 | `M2c` | `what_if/eval.rs`, `what_if/eval_sanitize.rs` |
| 7 | `query/what_if/core_extract.rs` | 936 | `M2c` | `what_if/core_extract.rs`, `what_if/core_extract_checks.rs` |
| 8 | `query/what_if/repairs.rs` | 928 | `M2c` | `what_if/repairs.rs`, `what_if/repairs_cfg.rs` |
| 9 | `ide/navigation.rs` | 960 | `M2c` | `ide/navigation.rs`, `ide/hover.rs` |

### 4.2 Additional Proactive Splits & `> 800` LOC Guardrail

- **`v02/check/e0_resolve/flows.rs`** (would grow past 850 LOC with nested blocks): authored pre-split as `flows.rs` + `flows_cfg.rs`; `W_EXTERNAL_IO_IN_TXN` placed in `e1_graph.rs`.
- **Monitored 799–875 LOC files** (`query/pool/mod.rs` [875], `query/render/extract_contracts.rs` [874], `check/e3/explore/sources.rs` [869], `query/what_if/repairs_types.rs` [857], `query/packet/work_package_members.rs` [849], `query/packet/subject.rs` [843], `expand/file.rs` [799]): **hard rule — split immediately into cohesive submodules whenever any `v02/` file crosses 800 non-test LOC.**
- **Retired `v0.1` files deleted in `M2d`:** `check/e2_interval/on_invoke.rs` (931), `on_invoke_expr.rs` (793), `on_invoke_eval.rs` (508).

---

## 5. File Tree (`A` = Add, `M` = Modify, `D` = Delete)

### Slice `M2a` — Neutral Shared Modules, `v02` Catalog, `std::*` Expanders, Go-Style `E0` & `E1` Graph

```text
M  docs/lang/03-faro-v0.2-syntax-spec.md                      (fix §3.4 & §8.4: `pub datastore commerce_db` + `inventory_holds.order_id: Id<commerce_db.orders>`)
M  crates/faro_engine/src/lib.rs                              (export `pub mod v02;`)

# Neutral AST-independent modules (survive M2d deletion untouched)
A  crates/faro_engine/src/catalog/manifest.rs                 (`CatalogManifest`, `parse_manifest(src, default_version)`, `sha256_hex`, `validate_root_dir`, `find_catalog_dir`, `collect_faro_paths`, `namespace_matches_path`)
A  crates/faro_engine/src/catalog/discover_core.rs            (`CatalogDiscovery`, `CatalogResolveError`, `DiscoveredCatalog`, `inspect_manifest_dir`, standalone `discover_in_roots`, `resolve_within_roots` taking `default_version: &str`)
M  crates/faro_engine/src/catalog/{mod.rs,discover.rs}        (delegate to `manifest.rs` & `discover_core.rs`)
A  crates/faro_engine/src/check/graph_cycles.rs               (`find_elementary_cycles`)
M  crates/faro_engine/src/check/{mod.rs,e1_graph.rs}          (delegate to `graph_cycles.rs`)
A  crates/faro_engine/src/check/interval.rs                   (`Interval`)
M  crates/faro_engine/src/check/e2_interval/mod.rs            (re-export `crate::check::interval::Interval`)
A  crates/faro_engine/src/check/smt_solver.rs                 (`SmtSolver`, `NullSolver`, `Z3SubprocessSolver`, `SmtResult`, `SmtQueryOutcome`, `SmtReport`, `parse_smt_response`)
M  crates/faro_engine/src/check/e2_smt/{mod.rs,solver.rs}     (delegate to `smt_solver.rs`; `D solver.rs`)
A  crates/faro_engine/src/query/render_shared/{mod.rs,layout.rs,html_assets.rs} (`mod.rs` hosts `MAX_SVG_NODES_PER_DIAGRAM` & `MAX_SVG_EDGES_PER_DIAGRAM`)
M  crates/faro_engine/src/query/render/mod.rs                 (re-export `render_shared::{layout,html_assets}`; `D render/{layout.rs,html_assets.rs}`)

# Side-by-side v02 M2a modules (all cross-slice items `pub` + `///` docs)
A  crates/faro_engine/src/v02/mod.rs                          (`LANGUAGE_VERSION = "0.2"`, `expand_catalog`, `check_static_e0_e1`)
A  crates/faro_engine/src/v02/catalog/mod.rs                  (`Catalog`, `CatalogFile`, `load`, `from_sources`, `semantic_digest`, `source_digest`, `E_UNSUPPORTED_FARO_VERSION`)
A  crates/faro_engine/src/v02/expand/{mod.rs,file.rs,patterns.rs,macros.rs,macro_validate.rs}
A  crates/faro_engine/src/v02/check/mod.rs                    (`StaticE0E1Report`)
A  crates/faro_engine/src/v02/check/e0_resolve/{mod.rs,collect.rs,ports.rs,flows.rs,flows_cfg.rs,visibility.rs,visibility_comp.rs,visibility_helpers.rs,relaxations.rs}
A  crates/faro_engine/src/v02/check/e1_graph.rs               (4 cycle classes, `E_CROSS_DATASTORE_FK`, nested `lock(l)` rank order, `W_EXTERNAL_IO_IN_TXN`, inferred writes)
A  crates/faro_engine/tests/v02_expand_e0_e1.rs               (M2a suite: `settlement.faro`, §8.1–§8.5 with stubs, all E0/E1 error/warning codes, `src/v02/*` ≥ 92% coverage)
```

### Slice `M2b` — `v02` `E2` Interval/SMT & Core `E3` Explorer + Scoped `lock(...)`

```text
M  crates/faro_engine/src/v02/{mod.rs,check/mod.rs}           (wire `check_catalog`, `prove_catalog`, `prove_catalog_with_solver`)
A  crates/faro_engine/src/v02/check/e2_interval/{mod,eval,ports,flows,refine,requires}.rs
A  crates/faro_engine/src/v02/check/e2_smt/{mod,encode}.rs
A  crates/faro_engine/src/v02/check/e3/{mod,vacuity}.rs
A  crates/faro_engine/src/v02/check/e3/model/{mod,primitives,flows_sources,contracts,pred,helpers}.rs
A  crates/faro_engine/src/v02/check/e3/explore/{mod,actor,actor_outcomes,actor_locks,invariants,eval_pred,trace_snapshot,sources,scenarios}.rs
A  crates/faro_engine/tests/v02_e2_e3.rs                      (E2/E3/vacuity/scoped-lock/early-goto/`E_REQUIRES_VIOLATED`/`UNKNOWN(m3_tx_semantics_pending)` + in-memory v0.2 ports of `webhook-showcase`, `acme-platform`, `faro-self`; `src/v02/*` ≥ 92% coverage)
```

### Slice `M2c` — `v02` `query` & `ide` LSP (Pre-Split)

```text
A  crates/faro_engine/src/v02/catalog/overlay.rs              (`v02` `CachedDiskEntry` + `Catalog::load_with_overlay`)
A  crates/faro_engine/src/v02/query/mod.rs
A  crates/faro_engine/src/v02/query/refs/{mod,walk_decls,walk_exprs}.rs
A  crates/faro_engine/src/v02/query/slice/{mod,index,graph,query,render}.rs
A  crates/faro_engine/src/v02/query/patch/{mod,resolve,add,set_top,set_port,set_step,helpers}.rs
A  crates/faro_engine/src/v02/query/what_if/{mod,eval,eval_sanitize,core_extract,core_extract_checks,core_vis,repairs,repairs_cfg,repairs_types,lift,lift_add,assumptions,render,render_json}.rs
A  crates/faro_engine/src/v02/query/sensitivity/{mod,sites,exercised,sanitize,render}.rs
A  crates/faro_engine/src/v02/query/propose/{mod,store,diff,decide,workflow,render}.rs
A  crates/faro_engine/src/v02/query/pool/{mod,render}.rs
A  crates/faro_engine/src/v02/query/packet/{mod,subject,blueprint,work_package,work_package_members,checklist,scenarios,ddl,ddl_types,helpers}.rs
A  crates/faro_engine/src/v02/query/render/{mod,model,extract,extract_banner,extract_scope,extract_scope_diag,extract_topology,extract_contracts,extract_flows,extract_machines,extract_lifelines,extract_cex,extract_sanitize,svg,mermaid,html,html_sections,html_failures}.rs
A  crates/faro_engine/src/v02/query/guide/{mod,content}.rs
A  crates/faro_engine/src/v02/ide/{mod,workspace,semantic_tokens,navigation,hover}.rs
A  crates/faro_engine/src/v02/ide/completion/{mod,scan}.rs
A  crates/faro_engine/tests/v02_query_ide.rs                  (DDL `UUID`/`IDENTITY`/`Fk`, `what-if` scoped block ops, `propose`, `render` Studio bridge, `guide`, `ide`; `src/v02/*` ≥ 92% coverage)
```

### Slice `M2d` — Atomic Cutover: 3 Disk Catalogs, `faro_cli`, Curated Behavioral Tests, Promote `v02` & Delete `v0.1`

```text
M  examples/webhook-showcase/{faro.toml,.faro/app/payments/{webhooks,settlement}.faro}
M  examples/acme-platform/{faro.toml,.faro/**/*.faro}          (9 .faro files)
M  examples/faro-self/{faro.toml,.faro/**/*.faro}              (5 .faro files; map bare `per:` keys + early-goto `lock(...)`)
M  crates/faro_syntax/src/lib.rs                               (promote `v02` → root `syntax`/`fmt`, `LANGUAGE_VERSION = "0.2"`)
D  crates/faro_syntax/src/{syntax/*,fmt/*}                     (delete v0.1 syntax/fmt)
M  crates/faro_engine/src/lib.rs                               (promote `v02/*` → root `catalog`/`expand`/`check`/`query`/`ide`; neutral shared modules remain intact)
D  crates/faro_engine/src/{v0.1 catalog/expand/check/query/ide files replaced by promoted v02, incl. on_invoke*.rs}
M  crates/faro_cli/src/{lib.rs,cmd_*.rs,mcp/*.rs,lsp/*.rs}     (v0.2 CLI/MCP/LSP + inline test fixtures)
M  crates/faro_syntax/tests/syntax_and_fmt.rs                  (merge/align with v02 tests)
M  crates/faro_engine/tests/*.rs                               (curated behavioral port across 9 suites + inline `#[cfg(test)]`)
M  crates/faro_cli/tests/{lsp_stdio.rs,mcp_guide_and_multi_root.rs}
M  crates/faro_engine/benches/latency.rs
M  docs/roadmap/{milestones/m2.md,progress.md}
```

---

## 6. Reuse Map

| New `v02` Layer | Neutral / Same-Layer Code Reused |
|---|---|
| `v02::catalog` | Reuses neutral `catalog::manifest` (`CatalogManifest`, `parse_manifest(src, default_version)`, `sha256_hex`, `validate_root_dir`, `find_catalog_dir`, `collect_faro_paths`, `namespace_matches_path`) and `catalog::discover_core` (`CatalogDiscovery`, `CatalogResolveError`, `DiscoveredCatalog`, `inspect_manifest_dir`, `discover_in_roots`, `resolve_within_roots` parameterized by `default_version: &str`) |
| `v02::syntax` / `diag` | Consumes `faro_syntax::v02::{ast, ast_flow, lexer, opline, parser, fmt, token}` and shared `faro_syntax::diag::{Diagnostic, Severity, SourceMap, Span, Utf16Range}` |
| `v02::check::e1_graph` | Reuses neutral `check::graph_cycles::find_elementary_cycles` |
| `v02::check::e2_interval` | Reuses neutral `check::interval::Interval` |
| `v02::check::e2_smt` | Reuses neutral `check::smt_solver::{SmtSolver, NullSolver, Z3SubprocessSolver, SmtResult, SmtQueryOutcome, SmtReport, parse_smt_response}` |
| `v02::query` / `render` / `ide` | Reuses `crate::json` and neutral `query::render_shared::{MAX_SVG_NODES_PER_DIAGRAM, MAX_SVG_EDGES_PER_DIAGRAM, layout, html_assets}` |
| `v02::catalog::overlay`, `expand`, `e0_resolve` | No AST-level reuse with `v0.1` (`searched: catalog/overlay.rs, expand/, check/e0_resolve/`); `CachedDiskEntry` embeds `File` so `v02` owns its own AST-typed overlay & expander/resolver |

---

## 7. Phased Execution Steps & Concrete Signatures

*(Standing rule for `M2a`–`M2d`: every new `pub` struct/enum/field/function carries `///` docs and `# Errors` where returning `Result`; zero `unsafe`; zero `#[allow(dead_code)]`; `BTreeMap`/`BTreeSet` everywhere; split any `v02/` file crossing 800 non-test LOC.)*

### Phase 1 — `M2a`: Neutral Shared Modules, `v02` Catalog, `std::*` Expanders, Go-Style `E0` & `E1` Graph

1. **Extract the 6 neutral AST-independent modules** (`catalog/manifest.rs`, `catalog/discover_core.rs`, `check/graph_cycles.rs`, `check/interval.rs`, `check/smt_solver.rs`, `query/render_shared/{mod,layout,html_assets}.rs`) and wire `v0.1` callers to them cleanly. Parameterize `parse_manifest(src: &str, default_version: &str) -> Result<CatalogManifest, String>`.
2. **Fix `docs/lang/03-faro-v0.2-syntax-spec.md` §3.4 & §8.4** (`pub datastore commerce_db: relational` and `inventory_holds.order_id: Id<commerce_db.orders>` so no mutual non-null FK cycle exists in the spec).
3. **Implement `v02::catalog::Catalog` (`v02/catalog/mod.rs`):**
   - `pub const LANGUAGE_VERSION: &str = "0.2";`
   - `Catalog::load(start_dir: &Path) -> Result<Self, String>` and `Catalog::from_sources(name: &str, sources: &[(&str, &str)]) -> Self` (defaulting `manifest.faro_version = "0.2"`, `libs["std"] = "0.2"`; emitting `E_UNSUPPORTED_FARO_VERSION` if manifest or file header specifies `"0.1"` or unsupported version).
   - `Catalog::semantic_digest(&self) -> String`: strips all `Comment`/`trailing_comments`, all `description`, and `RelaxationEntry.text`, formats via `faro_syntax::v02::fmt::format_file`, hashes via `sha256_hex`.
4. **Implement `v02::expand` (`mod`, `file`, `patterns`, `macros`, `macro_validate`):**
   - `pub fn expand_catalog(catalog: &Catalog) -> ExpandedCatalog` returning `ExpandedCatalog { catalog, origins: BTreeMap<String, OriginSpan>, diagnostics }`.
   - Expand all 11 §7.1 built-in library constructs:
     - Port decorators: `@tx_ro`, `@tx_rw`, `@idempotent_external`, `@reconcile_outbox` (resolving nested `db.schema` → owning datastore automatically).
     - Machine pattern: `= two_phase_lease(...)`.
     - Property helpers: `bounded_counter`, `no_active_obligations`, `require_states`, `conservation_table` (both in `InvariantBody::Pattern` AND `require_states(...)` calls inside `PortBody.requires` with `OriginSpan`!).
     - Generator macros: `@webhook` and `@message` (synthesizing `Name::Payload`, `Name::Pending`, `Name::NoSilentDrop`, component `Name` with `machine Lifecycle` [`Name.Lifecycle`] and ports `receive`/`verify_signature`/`publish`/`ack`/`reject`; rewriting `per: payload.f` / `dedup_key: payload.f` → `Name::Payload.f` and validating field existence; checking `relaxed_by` with `E_LIB_HIDDEN_ASSUMPTION`).
     - User-namespace `use` & generic `@Path` guardrails (`E_UNSUPPORTED_USER_MACRO` when invoking a user-namespace imported `@Path`, `E_UNKNOWN_MACRO` otherwise).
5. **Implement `v02::check::e0_resolve` (`mod`, `collect`, `ports`, `flows`, `flows_cfg`, `visibility`, `visibility_comp`, `visibility_helpers`, `relaxations`):**
   - `pub fn resolve_catalog(catalog: &Catalog) -> ResolvedCatalog` indexing `symbols`, `ns_aliases`, `schemas` (`ns -> "db.schema" -> SchemaSummary`), `ports`, `machines` (both `comp.Machine` and top-level shared `Machine`), and `lock_ranks` (default `1`).
   - Enforce: `E_BARE_ITEM_IMPORT` (allowing `pub import Ns::{...}` facades), `E_SCHEMA_EXCEEDS_DATASTORE_VIS` (`narrower_vis(ds_vis, schema_vis)`), `E_PRIVATE_IN_PUBLIC_SIGNATURE` (exempting opaque `Id<db.schema>`), silent `Visibility::Internal`, `E_SCHEMA_WRITE_DENIED` (`writable_by_components` + single-writer check), `E_DUPLICATE_OUTCOME_TAG` (disjoint `logic_err`/`env_err`), `E_INVALID_PER_PATH`, `Fk<...>` + composite `pk`/`unique`/`fk`, `relaxations` (`[...local, ...]`, `without_relaxations`, DRY flow inheritance `[...local, ...<port>.relaxed_by]`, `W_ASSUMPTION_UNWIRED`), flat per-flow step/block ID uniqueness (`E_DUPLICATE_STEP_ID`), `E_UNBOUND_STEP_OUTPUT`, block error bubbling & `E_UNHANDLED_PORT_OUTCOME`, and `E_LOCK_HELD_ACROSS_EXTERNAL_IO`.
6. **Implement `v02::check::e1_graph` (`e1_graph.rs`):**
   - `pub fn check_graphs(catalog: &Catalog, resolved: &ResolvedCatalog) -> Vec<(String, Diagnostic)>`
   - Checks all 4 cycle classes (`E_NAMESPACE_IMPORT_CYCLE`, `E_COMPONENT_CYCLE`, `E_SCHEMA_FK_CYCLE` + `E_CROSS_DATASTORE_FK` across both `Fk<...>` columns and composite `fk(...)`, and `E_LOCK_ORDER_CYCLE` across intra-port locks, nested scoped `lock(l)` blocks, and CFG-propagated `acquires`/`releases`), infers component writes from port `[writes: [...]]`, and emits `W_EXTERNAL_IO_IN_TXN` for external ports inside `transaction(db) { ... }`.
7. **Gate `M2a`:** Write `crates/faro_engine/tests/v02_expand_e0_e1.rs` (testing `settlement.faro`, §8.1–§8.5 with minimal companion stubs, and all `M2a` Must-fail rows); verify `≥ 92%` coverage on `src/v02/*` and green `make ci`.

### Phase 2 — `M2b`: `v02` `E2` Interval/SMT & Core `E3` Explorer + Scoped `lock(...)`

1. **`v02::check::e2_interval` (`mod`, `eval`, `ports`, `flows`, `refine`, `requires`):**
   - `pub fn check_e2a(catalog: &Catalog, resolved: &ResolvedCatalog) -> E2Report`
   - Unify `input.`/`result`; stamp nominal `NominalKeyTag(schema_fqn)` onto physical PK types (`Uuid`, `[pk, auto_increment] Int(1..)`, `Text`, `distinct`/`opaque`) and propagate across `Id<db.s>`, `db.s.pk_col`, and `Fk<db.s(pk_col)>`.
   - Add `bool_const: Option<bool>` to `TypeInfo` for cross-step boolean postconditions (`ensures: result.passed == true`).
   - Implement `requires.rs`: split `port.requires` conjuncts into data-only (checked via intervals/nullability/`bool_const` + cross-field equalities, emitting `W_UNKNOWN_VERDICT` with `UNKNOWN(unsupported_requires_expr)` on unsupported data forms) vs. state/mixed (deferred to `E3`); emit `E_STATE_IN_DATA_ENSURES` when `ensures` reads `.state` (permitting bounded `counter` equality `ensures: result == comp.Machine.stamp` for `M3c`).
2. **`v02::check::e2_smt` (`mod`, `encode`):**
   - `pub fn run_smt_realizability(catalog: &Catalog, resolved: &ResolvedCatalog, solver: &mut dyn SmtSolver) -> SmtReport` (reusing `crate::check::smt_solver`).
3. **`v02::check::e3` (pre-split `actor`/`actor_outcomes`/`actor_locks`, `invariants`/`eval_pred`/`trace_snapshot`):**
   - `pub fn prove_catalog(catalog: &Catalog, resolved: &ResolvedCatalog, options: ProofOptions) -> ProofReport`
   - Implement `machine` default `initial` (`absent` if declared, else `states[0]`), both `comp.Machine` and top-level shared `Machine`, inferred obligation cleanup ports & invariant participants, `catch`/`rethrow`/`if-else`, and RAII scoped `lock(l) { ... }` (acquire on entry, release on **any** exit including early-exit `goto`, `rethrow`, `return`).
   - Unconditionally emit `VerdictStatus::Unknown("m3_tx_semantics_pending")` for any flow containing `FlowStepItem::Transaction`.
   - Evaluate state/mixed + `SigmaPred::InputBoolFact` conjuncts of `port.requires` at callsites, emitting `Counterexample.code = "E_REQUIRES_VIOLATED"` on normal runs while staying non-blocking when `vacuity.rs` probes `target_inv_fqn.is_some()`.
   - Preserve `TrustedContract` (Decision 1 / `V1`) + `relax_derived_perm` and add `drop_lock_scope` mutant in `vacuity.rs`.
4. **Gate `M2b`:** Write `crates/faro_engine/tests/v02_e2_e3.rs` including in-memory `v0.2` ports of `webhook-showcase`, `acme-platform`, and `faro-self` (`PROVED`, `0` `W_VACUOUS_INVARIANT`), early-`goto` lock release, `E_REQUIRES_VIOLATED`, `UNKNOWN(m3_tx_semantics_pending)`, and `E_STATE_IN_DATA_ENSURES`; verify `≥ 92%` coverage on `src/v02/*` and green `make ci`.

### Phase 3 — `M2c`: `v02` `query` & `ide` LSP (Pre-Split)

1. **`v02::catalog::overlay`:** `v02` `CachedDiskEntry` + `Catalog::load_with_overlay`.
2. **`v02::query`:** Implement `refs`, `slice`, `patch` (supporting `v02::opline::OpLine`: `add [attrs...]`, `add transaction`/`lock_scope`, flat `<flow>.<id>`, block unwrap, `E_PATTERN_OWNED`), pre-split `what_if/{eval,eval_sanitize,core_extract,core_extract_checks,repairs,repairs_cfg}` (mapping `E_REQUIRES_VIOLATED` & `relaxations`), `sensitivity`, `propose`, `pool`, `packet` (native SQL `UUID`, `BIGINT GENERATED ALWAYS AS IDENTITY`, composite `PRIMARY KEY`/`UNIQUE`/`FOREIGN KEY [DEFERRABLE INITIALLY DEFERRED]`, `Fk<...>`), pre-split `render/{extract,extract_banner,extract_scope,extract_scope_diag,html,html_sections}` (with Studio bridge delta contract from §2), and `guide/content.rs` (`v0.2` syntax & §6 op-lines).
3. **`v02::ide`:** Pre-split `navigation.rs` + `hover.rs`, `semantic_tokens.rs` (`///`, `[...]`, `@Path`, 41 keywords), and `completion/` over exact `v02` AST `Span`s.
4. **Gate `M2c`:** Write `crates/faro_engine/tests/v02_query_ide.rs` exercising `query`/`ddl`/`what-if`/`propose`/`render`/`guide`/`ide` against the in-memory `v0.2` catalogs; verify `≥ 92%` coverage on `src/v02/*` and green `make ci`.

### Phase 4 — `M2d`: Atomic Cutover, 3 Disk Catalogs, `faro_cli`, Curated Behavioral Tests & `v0.1` Deletion

1. **Move validated `v0.2` catalogs to disk:** `examples/webhook-showcase/` (2 files + `faro.toml` `"0.2"`), `examples/acme-platform/` (9 files + `faro.toml` `"0.2"`), `examples/faro-self/` (5 files + `faro.toml` `"0.2"`, mapping bare `per:` keys and `host.faro` scoped `lock` blocks).
2. **Promote `v02` & delete `v0.1`:** Promote `faro_syntax::v02` → root (`LANGUAGE_VERSION = "0.2"`) and `faro_engine::v02` → root (keeping neutral shared modules intact); delete all `v0.1` syntax/fmt/engine files (including `on_invoke*.rs`).
3. **Update `faro_cli`, curated tests & benches:** Update `crates/faro_cli/src/` (CLI/MCP/LSP + `run_smt_realizability` signature + inline tests), `crates/faro_cli/tests/`, `crates/faro_syntax/tests/`, inline `#[cfg(test)]` in `faro_engine/src/`, `crates/faro_engine/benches/latency.rs`, and perform curated behavioral port of all 9 `crates/faro_engine/tests/*.rs` suites (retaining 100% of soundness/vacuity/query/render/ide/studio_bridge regressions while pruning `v0.1`-only syntax tests).
4. **Final Verification & Review:**
   - Pass `make ci` (`fmt-check`, `clippy` pedantic+nursery `-D warnings`, `≥ 90%` workspace line coverage).
   - Verify `faro prove --vacuity` passes with `PROVED` and `0` `W_VACUOUS_INVARIANT` on `examples/webhook-showcase`, `examples/acme-platform`, and `examples/faro-self`.
   - Verify every non-test `.rs` file is `≤ 1,000` LOC and zero `#[allow(dead_code)]` / `unsafe` exist.
   - Run `fresh-context-review-loop` (dual-lens) and fix all valid findings; update `docs/roadmap/milestones/m2.md` and `docs/roadmap/progress.md`.

---

## 8. Must-Fail Matrix (Blocking Tests — 8 Single-Purpose Rows)

| # | Slice | Test Scenario | Expected Blocking Outcome |
|---|---|---|---|
| 1 | `M2a` | Non-`pub` `import App::Payments::Webhooks::{PspSettlementWebhook}` (vs. `pub import` facade) | `E_BARE_ITEM_IMPORT` on non-`pub`; facade passes |
| 2 | `M2a` | `datastore db: relational { pub schema orders { ... } }` (internal datastore, `pub` schema) vs. `pub struct R { id: Id<internal_db.s> }` | `E_SCHEMA_EXCEEDS_DATASTORE_VIS` on schema; opaque `Id<internal>` in `pub struct` passes |
| 3 | `M2a` | Unauthorized write (`writable_by_components`), unbound non-`void` step output, or duplicate tag across `logic_err`/`env_err` | `E_SCHEMA_WRITE_DENIED`, `E_UNBOUND_STEP_OUTPUT`, `E_DUPLICATE_OUTCOME_TAG` |
| 4 | `M2a` | Nested `lock(l_high) { lock(l_low) { ... } }` rank inversion, external call inside `lock(l)`, and external call inside `transaction(db)` | `E_LOCK_ORDER_CYCLE`, `E_LOCK_HELD_ACROSS_EXTERNAL_IO`, `W_EXTERNAL_IO_IN_TXN` (in `E1`) |
| 5 | `M2b` | Flow passes `Id<db.orders>` into `Fk<db.users(user_id)>`, OR `ensures` reads `.state` (vs. allowed `result == comp.M.stamp`), OR callsite violates `port.requires` (`faro-self` Self-mutant 4) | `E_CONTRACT_MISMATCH` (`E2a`), `E_STATE_IN_DATA_ENSURES` (counter eq allowed), `E_REQUIRES_VIOLATED` (`E3`) |
| 6 | `M2b` | Flow containing `FlowStepItem::Transaction` under `E3`, AND early-exit `goto` jumping out of scoped `lock(l)` (`host.faro:330` pattern) | `VerdictStatus::Unknown("m3_tx_semantics_pending")` on `Transaction`; early `goto` cleanly releases `lock(l)` with zero false deadlock |
| 7 | `M2c` | `faro_packet ddl` on `[pk] Uuid`, `[pk, auto_increment] Int(1..)`, `[deferrable] Fk<db.t(col)>`, and `faro_what_if` `del`/`add lock_scope` + macro-owned mutation | Exact `UUID PRIMARY KEY`, `BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY`, `DEFERRABLE INITIALLY DEFERRED`, and `E_PATTERN_OWNED` |
| 8 | `M2d` | `make ci` + `faro prove --vacuity` on `webhook-showcase`, `acme-platform`, `faro-self` + loading legacy `faro = "0.1"` catalog | `make ci` `≥ 90%` green, all 3 catalogs `PROVED` with `0` `W_VACUOUS_INVARIANT`, legacy `"0.1"` emits `E_UNSUPPORTED_FARO_VERSION` |

### Non-Blocking Nice-to-Have Tests
- Snapshot golden tests for `v02` `faro guide` MCP text and HTML/Mermaid render diffs.
- Stress test for deeply nested `lock(l1) { transaction(db) { lock(l2) { ... } } }` block unwrapping in `what-if`.
- `cargo bench` warm latency check (`< 200 ms`) on all 3 migrated catalogs.

---

## 9. Edge Cases & Soundness Risks

| Risk | Failure Mode if Missed | Mitigation |
|---|---|---|
| **Silent `Proved` on `transaction(db)` before `M3a`** | Flattening `transaction(db)` under `read_committed` + `crash_model: none` hides mid-tx step-2 rollback & write-lock bugs | Unconditional `VerdictStatus::Unknown("m3_tx_semantics_pending")` for any flow with `FlowStepItem::Transaction` in `M2b` |
| **Vacuity masking by `port.requires` in `E3`** | Blocking transitions when `port.requires` fails during `skip_step` mutants stalls BFS before quiescence, causing false `W_VACUOUS_INVARIANT` | Keep callsite `port.requires` non-blocking when `target_inv_fqn.is_some()` (mirroring `v0.1` `on_invoke`) |
| **Coverage cliff at `M2d` deletion** | Deleting 44k LOC of `v0.1` tests drops workspace coverage below `90%` | Gate `M2a`/`M2b`/`M2c` on `≥ 92%` coverage of `src/v02/*`, prove in-memory `v0.2` ports of all 3 catalogs before `M2d`, and port 100% of behavioral tests |
| **`E_PORT_NON_TOTAL` breaking `acme-platform`** | Rejecting partial `writes` ports breaks ~8 existing `acme-platform` ports & `TrustedContract` vacuity | Retain `TrustedContract` + `relax_derived_perm` in `M2b`; defer `E_PORT_NON_TOTAL` to `M3b` alongside guarded SQL writes |
| **Hidden nondeterminism or prose-sensitive `semantic_digest`** | `HashMap` ordering or unstripped `RelaxationEntry.text` / `trailing_comments` breaks SHA-256 determinism | `BTreeMap`/`BTreeSet` everywhere; strip all comments, `description`, and `RelaxationEntry.text` in `v02` `semantic_digest` |

---

## 10. Step 7b Consistency Pass & Contract Checklist

| Slot | Lock | Status |
|---|---|---|
| **Grammar / AST / IR** | Consumes locked `faro_syntax::v02` AST (`M1` ✅) with zero grammar changes; fixes `03` §3.4 & §8.4 spec snippets (`pub datastore`, non-cyclic `Id<commerce_db.orders>`); `std::*` expanders lower to `v02` Core Kernel AST; `faro fmt` strips `internal` canonically | Accepted |
| **Determinism & bounds** | `BTreeMap`/`BTreeSet` everywhere; counter-based `ProofOptions::max_states` cap; honest `UNKNOWN(m3_tx_semantics_pending)` for `FlowStepItem::Transaction`, `UNKNOWN(unsupported_requires_expr)` for non-interval `E2a` `requires`, `UNKNOWN(state_cap)` / `UNKNOWN(no_solver)` preserved verbatim | Accepted |
| **Diagnostics & provenance** | Exact codes locked: `E_UNSUPPORTED_FARO_VERSION`, `E_BARE_ITEM_IMPORT`, `E_SCHEMA_EXCEEDS_DATASTORE_VIS`, `E_PRIVATE_IN_PUBLIC_SIGNATURE` (exempting opaque `Id<...>`), `E_SCHEMA_WRITE_DENIED`, `E_DUPLICATE_OUTCOME_TAG`, `E_INVALID_PER_PATH`, `E_DUPLICATE_STEP_ID`, `E_UNBOUND_STEP_OUTPUT`, `E_UNHANDLED_PORT_OUTCOME`, `E_LOCK_HELD_ACROSS_EXTERNAL_IO`, `W_EXTERNAL_IO_IN_TXN` (`E1`), `E_UNSUPPORTED_USER_MACRO`, `E_UNKNOWN_MACRO`, `E_LIB_HIDDEN_ASSUMPTION`, `W_ASSUMPTION_UNWIRED`, `E_STATE_IN_DATA_ENSURES`, `E_CONTRACT_MISMATCH`, `E_REQUIRES_VIOLATED`, `E_PATTERN_OWNED` (`OriginSpan` preserved on all `std::*` expansions including `require_states` in `port.requires`) | Accepted |
| **CLI & MCP contract** | Same CLI subcommands & MCP JSON-RPC tool names/token budgets; `faro guide` updated to `v0.2` syntax & §6 op-lines; `faro packet --format ddl` emits native `UUID` & `BIGINT GENERATED ALWAYS AS IDENTITY`; line & JSON parity preserved (`E_REQUIRES_VIOLATED`, `relaxations`) | Accepted |
| **Self-model & examples** | In-memory `v0.2` ports of `webhook-showcase`, `acme-platform`, and `faro-self` proved in `M2b`/`M2c` and promoted to `examples/` in `M2d` (fixing `faro-self` bare `per:` paths and early-`goto` scoped `lock` blocks; retiring all 10 `on invoke` invariants across `acme-platform` [5] and `faro-self` [5]) | Accepted |
| **Performance gate** | Warm `faro prove` / `what-if` latency `< 200 ms` across all 3 migrated catalogs; no state-space blowup in `E3` (scoped `lock` matches `hold_locks` bitmask cost; `Transaction` short-circuits cleanly to `UNKNOWN` in `M2b`) | Accepted |

**Verdict:** **GO — ready to implement** (awaiting user instruction to begin `M2a`).

---

## 11. Success Criteria

- [x] `docs/roadmap/milestones/m2.md` created with locked `§0` rules (`R1`–`R10`) and `M2a`–`M2d` checklists.
- [ ] `M2a`, `M2b`, `M2c` each pass `≥ 92%` line coverage on `crates/faro_engine/src/v02/*` and green `make ci` (`≥ 90%` workspace coverage).
- [ ] Every non-test `.rs` file across `crates/{faro_syntax, faro_engine, faro_cli}` is `≤ 1,000` LOC; zero `unsafe` and zero `#[allow(dead_code)]`.
- [ ] Zero `v0.1` syntax, formatter, or engine code remains after `M2d`.
- [ ] `faro prove --vacuity` reports `PROVED` and `0` `W_VACUOUS_INVARIANT` on `examples/webhook-showcase`, `examples/acme-platform`, and `examples/faro-self`.
- [ ] `fresh-context-review-loop` completes clear on `M2` and `docs/roadmap/{milestones/m2.md, progress.md}` are updated.
