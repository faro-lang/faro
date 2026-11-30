---
title: Diagnostics & Error Codes
description: Reference of Faro error codes (E_*), warnings (W_*), and honest UNKNOWN verdicts with causes and fixes.
---

Every Faro diagnostic carries a stable code (`E_*` for errors, `W_*` for warnings) and exact `file:line:col` span.

## Parser & Catalog Loading

| Code | Meaning & Fix |
| :--- | :--- |
| `E_PARSE`, `E_LEX_*` | Syntax or lexing error (check semicolons/braces, string/comment termination, or valid `'Tag'` literals). |
| `E_CATALOG_LOAD`, `E_IO`, `E_VERSION` | Missing/invalid `faro.toml` or unsupported `faro` version header (expected `faro 0.1`). |
| `E_NAMESPACE_PATH_MISMATCH` | Under `style = "hierarchical"`, file path must match lowercase `namespace` (e.g., `App::Coupons` → `.faro/app/coupons.faro`). |
| `E_DUPLICATE_NAMESPACE`, `E_DUPLICATE_NAME` | Two files declare the same namespace or duplicate symbol in the same scope. |
| `E_UNKNOWN_MACRO`, `E_UNKNOWN_PATTERN`, `E_ATTR_TYPE`, `E_UNKNOWN_ATTR` | Unknown library helper or mismatched attribute argument type during `std` expansion. |

## `E0` — Topology, Visibility & Cycles

| Code | Meaning & Fix |
| :--- | :--- |
| `E_UNRESOLVED_IMPORT`, `E_UNRESOLVED_SYMBOL` | Referenced namespace, component, port, type, or assumption does not exist. |
| `E_VISIBILITY_VIOLATION` | Cross-namespace reference to an `internal` declaration; promote to `pub` or route via a `pub` facade port. |
| `E_PRIVATE_IN_PUBLIC_SIGNATURE` | A `pub` port or type exposes an `internal` type in its signature. |
| `E_NAMESPACE_IMPORT_CYCLE`, `E_COMPONENT_CYCLE`, `E_SCHEMA_FK_CYCLE` | Circular dependency detected across namespaces, component `deps`, or schema foreign keys. |
| `E_CROSS_DATASTORE_FK` | Foreign key spans two different datastores; replace with an application-level ID reference. |
| `E_LOCK_ORDER_CYCLE`, `E_SELF_DEADLOCK` | Lock acquisition violates strict rank ordering or re-acquires a `reentrant: false` lock. |
| `E_EFFECT_CONFLICT` | Port combines `pure` with a non-pure effect (`reads`, `writes`, `acquires`, `releases`, `nondet`, or `external`). |
| `E_LIB_HIDDEN_ASSUMPTION` | A library expansion introduced an assumption not explicitly wired by the caller. |

## `E1` & `E2a/E2b` — Types, Nullability & Contracts

| Code | Meaning & Fix |
| :--- | :--- |
| `E_NULLABILITY_LEAK`, `E_NESTED_OPTION` | Passing `T?` where `T` is required (fix with `unwrap_or(x, default)` or narrowing), or writing `T??`. |
| `E_CONTRACT_MISMATCH` | Caller arguments violate callee `requires`, integer range `Int(lo..hi)`, or `on invoke` data invariant. |
| `E_POSSIBLE_DIV_BY_ZERO` | Divisor's proven range includes `0`; guard with `>= 1`. |
| `E_NONLINEAR_ARITH` | Nonlinear expression outside linear SMT fragment (emits error or honest `UNKNOWN`). |
| `E_UNHANDLED_PORT_OUTCOME`, `E_OUTCOME_KIND_MISMATCH` | Flow step ignores a declared `fails`/`env` variant or mixes `fail` vs `env` handlers. |
| `E_EXTERNAL_WITHOUT_ENV` | External port (`effects [external(...)]`) must declare at least one `env [...]` fault variant. |
| `E_UNMAPPED_INPUT`, `E_STATE_IN_DATA_ENSURES` | Missing named argument on port call, or machine state referenced inside a pure data `ensures_ok`. |

## `E3` — Concurrency, Locks & Obligations

| Code | Meaning & Fix |
| :--- | :--- |
| `E_INVARIANT_VIOLATED` | An `always`, `on invoke`, `on terminal_exit`, or `on quiescence` invariant failed — inspect the attached `cex [...]` trace. |
| `E_OBLIGATION_LEAK` | An actor exited or partition reached quiescence with an active obligation still undischarge/unescalated. |
| `E_LOCK_HELD_ACROSS_EXTERNAL_IO` | A DB lock is held while calling an `effects [external(...)]` port; release lock before external I/O. |
| `E_INVALID_LOCK_SPAN` | `hold_locks` references unknown steps or an inverted `from`/`to` span. |
| `E_COUNTER_OVERFLOW` | Ghost counter exceeded its declared `Int(lo..hi)` bound. |
| `E_DETERMINISTIC_ESCALATION` | Every reachable path escalates without any normal success path. |
| `E_UNBOUNDED_FLOW_CYCLE`, `E_EMPTY_FLOW` | Compensation/step graph contains an unbounded cycle or zero steps. |

## Proposals & Queries

| Code | Meaning & Fix |
| :--- | :--- |
| `E_STALE_BASE`, `E_DIGEST_MISMATCH`, `E_DIGEST_PREFIX` | Proposal's `base` digest no longer matches the catalog (re-propose against the latest digest). |
| `E_LOCK_CONTENTION` | Active `.faro/proposals/.lock` held by another approval/rejection process. |
| `E_PROPOSAL_VIOLATED`, `E_PROPOSAL_UNKNOWN` | `proposal approve` refused because verdict is not `PROVED` (fix ops or pass `--force`). |
| `E_OP_PARSE`, `E_OP_APPLY`, `E_PATTERN_OWNED`, `E_NO_CHANGES` | Malformed op-line, attempt to mutate a macro-generated item directly, or no-op patch. |

## Warnings (`W_*`) & Honest `UNKNOWN(...)`

| Code | Meaning |
| :--- | :--- |
| `W_ASSUMPTION_UNWIRED` | An `A_*` assumption was declared but never referenced in any datastore, port, or flow. |
| `W_VACUOUS_INVARIANT` | `--vacuity` detected an invariant that stayed true even under mutation (unreachable or tautological). |
| `W_UNKNOWN_VERDICT` | An engine hit a cap or unsupported construct (`UNKNOWN(state_cap)`, `UNKNOWN(no_components_in_scope)`, `UNKNOWN(no_relational_schemas)`). |
