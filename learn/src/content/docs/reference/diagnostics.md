---
title: Diagnostics & Error Codes
description: Reference of Faro v0.2 error codes (E_*), warnings (W_*), and honest UNKNOWN verdicts with causes and fixes.
---

Every Faro diagnostic carries a stable code (`E_*` for errors, `W_*` for warnings) and exact `file:line:col` span.

## Parser, Lexer & Catalog Loading

| Code | Meaning & Fix |
| :--- | :--- |
| `E_PARSE`, `E_LEX_INVALID_TAG`, `E_LEX_UNEXPECTED_CHAR`, `E_LEX_UNTERMINATED_STR`, `E_LEX_UNTERMINATED_COMMENT` | Syntax or lexing error (check braces, string/comment termination, or `'Tag'` identifiers). |
| `E_LEX_RETIRED_SYNTAX` | Retired `v0.1` token (`~>` or `#` sigil) found in a `v0.2` file; migrate to `.faro 0.2` syntax (`uncertain[...]`, `.logic_err('Tag')`). |
| `E_UNATTACHED_DOC_COMMENT` | A `///` doc-comment block is not immediately followed by a declaration; attach it above a declaration or use `//` for regular comments. |
| `E_CATALOG_LOAD`, `E_IO`, `E_UNSUPPORTED_FARO_VERSION` | Missing/invalid `faro.toml` or unsupported version header (expected `faro 0.2` and `faro = "0.2"`). |
| `E_NAMESPACE_PATH_MISMATCH` | File path must match lowercase `namespace` (e.g., `App::Coupons` → `.faro/app/coupons.faro`). |
| `E_DUPLICATE_NAMESPACE`, `E_DUPLICATE_NAME` | Two files declare the same namespace or duplicate symbol in the same scope. |
| `E_UNKNOWN_MACRO`, `E_UNKNOWN_PATTERN`, `E_UNSUPPORTED_USER_MACRO`, `E_ATTR_TYPE`, `E_UNKNOWN_ATTR` | Unknown library macro/helper, unsupported user macro body, or mismatched attribute argument type during `std` expansion. |

## `E0` & `E1` — Resolution, Visibility, Ownership & Cycles

| Code | Meaning & Fix |
| :--- | :--- |
| `E_UNRESOLVED_SYMBOL`, `E_UNKNOWN_TYPE` | Referenced namespace, component, port, type, schema, or relaxation does not exist. |
| `E_BARE_ITEM_IMPORT` | Bare cross-file import (`import Ns::{item}`) is forbidden under Go-style qualification; use `import Ns as Alias` and write `Alias::item` (or `pub import Ns::{item}` strictly for public facades). |
| `E_VISIBILITY_VIOLATION`, `E_PRIVATE_IN_PUBLIC_SIGNATURE`, `E_SCHEMA_EXCEEDS_DATASTORE_VIS` | Cross-namespace reference to an `internal` item, `pub` signature exposing an `internal` type, or `pub schema` nested inside an `internal datastore`. |
| `E_SCHEMA_WRITE_DENIED` | A component calls `[writes: [db.schema]]` without being listed in the schema's `[writable_by_components: [...]]`. |
| `E_INVALID_PER_PATH` | `per:` path does not resolve to a valid schema column, struct field, or flow `input.<field>`. |
| `E_DUPLICATE_OUTCOME_TAG`, `E_UNKNOWN_OUTCOME_TAG`, `E_UNHANDLED_PORT_OUTCOME` | Overlapping tag between `logic_err` and `env_err`, catching an undeclared tag, or leaving a declared outcome unhandled by step or enclosing block `catch`. |
| `E_DUPLICATE_STEP_ID`, `E_UNBOUND_STEP_OUTPUT`, `E_EMPTY_FLOW`, `E_UNBOUNDED_FLOW_CYCLE` | Duplicate step/block ID within a flow, non-`void` step missing `let x =` / `let _ =`, empty flow, or unbounded flow loop. |
| `E_NAMESPACE_IMPORT_CYCLE`, `E_COMPONENT_CYCLE`, `E_SCHEMA_FK_CYCLE`, `E_CROSS_DATASTORE_FK` | Circular dependency across namespaces, components, or FKs, or FK spanning two different datastores. |
| `E_LOCK_ORDER_CYCLE`, `E_LOCK_HELD_ACROSS_EXTERNAL_IO` | Nested `lock(...)` blocks violate strict `rank` ordering, or an `external(...)` port is invoked inside a `lock(...)` block. |
| `E_EFFECT_CONFLICT`, `E_EXTERNAL_WITHOUT_ENV`, `E_LIB_HIDDEN_ASSUMPTION` | Combining `pure` with stateful effects, `external(...)` port missing both `env_err` and `relaxed_by`, or macro missing mandatory `relaxed_by`. |

## `E2a` & `E2b` — Types, Nullability & Contracts

| Code | Meaning & Fix |
| :--- | :--- |
| `E_NULLABILITY_LEAK`, `E_NESTED_OPTION` | Passing `T?` where `T` is required (fix with `unwrap_or(x, default)` or narrowing), or writing `T??`. |
| `E_CONTRACT_MISMATCH` | Caller arguments violate callee `requires:` data predicates or integer range `Int(lo..hi)`. |
| `E_POSSIBLE_DIV_BY_ZERO`, `E_NONLINEAR_ARITH` | Divisor's proven range includes `0`, or nonlinear expression outside the linear SMT fragment. |
| `E_UNMAPPED_INPUT`, `E_STATE_IN_DATA_ENSURES` | Missing named argument on port call, or machine state referenced inside a pure data `ensures:` (bounded `counter` version-stamp capture is allowed). |

## `E3` — Deep SQL, Concurrency, Locks & Obligations

| Code | Meaning & Fix |
| :--- | :--- |
| `E_INVARIANT_VIOLATED` | An `always`, `on_flow_exit`, or `on_quiescence` invariant failed — inspect the attached `cex [...]` trace. |
| `E_REQUIRES_VIOLATED` | Dynamic call-site check of a port's `requires:` state-machine or boolean-fact precondition failed. |
| `E_PORT_NON_TOTAL` | A `writes` port is reachable in a state not covered by any transition or guarded `logic_err`; add explicit `when` + rejection transition (prevents silent blind-overwrite modeling). |
| `E_OBLIGATION_LEAK` | An actor exited, crashed post-commit, or reached quiescence with an active obligation still undischarged/unescalated. |
| `E_DEADLOCK`, `E_SELF_DEADLOCK` | Multi-actor lock wait cycle (including implicit `row_lock:<schema>`) or non-reentrant lock re-acquisition by the same actor. |
| `E_COUNTER_OVERFLOW`, `E_DETERMINISTIC_ESCALATION` | Machine `counter` exceeded its declared `Int(lo..hi)` bound, or every reachable path escalates without any normal success path. |

## Proposals, Queries & Multi-Root MCP

| Code | Meaning & Fix |
| :--- | :--- |
| `E_STALE_BASE`, `E_DIGEST_MISMATCH`, `E_EVIDENCE_MISMATCH`, `E_LOCK_CONTENTION` | Proposal's `base` digest is stale, evidence digest drifted, or `.faro/proposals/.lock` is held concurrently. |
| `E_PROPOSAL_VIOLATED`, `E_PROPOSAL_NOT_PENDING`, `E_PROPOSAL_REJECTED`, `E_PROPOSAL_UNKNOWN`, `E_PROPOSAL_CAPACITY`, `E_UNKNOWN_PROPOSAL`, `E_UNSUPPORTED_APPROVAL` | Proposal approval blocked by non-`PROVED` verdict (pass `--force`), non-pending status, unknown ID, or capacity cap. |
| `E_OP_PARSE`, `E_OP_APPLY`, `E_UNKNOWN_ID`, `E_DANGLING`, `E_DUPLICATE_TARGET`, `E_PATTERN_OWNED`, `E_NO_CHANGES`, `E_BUDGET` | Op-line parse/apply error, attempt to mutate a macro-synthesized item directly (`E_PATTERN_OWNED`), no-op patch, or invalid token budget. |
| `E_NO_CATALOG`, `E_AMBIGUOUS_CATALOG`, `E_NO_WORKSPACE`, `E_OUTSIDE_ROOTS`, `E_ROOTS_PENDING`, `E_SYMLINK_ESCAPE`, `E_WOULD_OVERWRITE_APPROVED_HTML`, `E_FORMAT_REPARSE`, `E_INVALID_REQUEST` | Multi-root MCP workspace selection, path containment / symlink guard, or safe-output guards. |

## Warnings (`W_*`) & Honest `UNKNOWN(...)`

| Code | Meaning |
| :--- | :--- |
| `W_ASSUMPTION_UNWIRED` | A relaxation in `relaxations { ... }` was declared but never wired into any datastore, machine, port, source, or flow. |
| `W_EXTERNAL_IO_IN_TXN` | `E1` detected a port with `[effects: [external(...)]]` invoked inside a `transaction(db) { ... }` block. |
| `W_VACUOUS_INVARIANT` | `--vacuity` detected an invariant that stayed true even under mutation (`skip_step`, `drop_tx_scope`, `drop_lock_scope`, `relax_isolation`, `drop_version_check`). |
| `W_UNKNOWN_VERDICT` | An engine hit a cap or unsupported construct (`UNKNOWN(state_cap)`, `UNKNOWN(version_register_budget)`, `UNKNOWN(unbound_version_param)`, `UNKNOWN(no_components_in_scope)`, `UNKNOWN(no_relational_schemas)`). |
