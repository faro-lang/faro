//! Version-locked embedded `.faro` language, semantics, `std::*`, op-line, MCP, and
//! reverse-engineering guide content.
//!
//! Every `.faro` catalog snippet, `faro.toml` manifest, and op-line in this module is verified by
//! `guide::tests` against `faro_syntax` (`parse_file`, `format_source`, `parse_opline`),
//! `Catalog::parse_manifest_str`, and `prove_catalog(..., check_vacuity: true)`.

use super::GuideTopic;

/// Canonical example `faro.toml` manifest embedded in the `examples` topic.
pub const EXAMPLE_MANIFEST: &str = "\
[catalog]
name = \"billing_example\"
faro = \"0.1\"
root = \".faro\"

[libs]
std = \"0.1\"
";

/// Relative file path for [`EXAMPLE_FARO_SOURCE`] inside `root = ".faro"`.
pub const EXAMPLE_FARO_PATH: &str = "app/billing.faro";

/// Canonical, vacuity-clean `.faro` file embedded in the `examples` topic.
pub const EXAMPLE_FARO_SOURCE: &str = "\
faro 0.1
namespace App::Billing
description \"Minimal verified charge-and-release catalog.\"

use std::patterns::{stutter_on_err, tx_ro, tx_rw}
use std::props::{bounded_counter, no_active_obligations}

internal datastore billing_db: relational(
  isolation: snapshot(assumes: A_db_snapshot),
  commit_outcome: known_rollback(assumes: A_db_rollback_known)
) {
  description \"Primary billing database.\"
}

assumptions {
  internal A_db_snapshot: \"Snapshot isolation on billing_db.\"
  internal A_db_rollback_known: \"Failed DB transactions roll back cleanly.\"
  internal A_no_crash: \"Worker completes flow steps without mid-step crash.\"
  internal A_ops_pager_reliable: \"Fallback ops escalation sink accepts alert records reliably.\"
}

internal schema charges @ billing_db (owner: charge_store, partition: charge_id) {
  charge_id: Text(1..64, bytes) @pk
  amount_cents: Int(1..10_000_000)
  status: Enum['Held', 'Captured', 'Released']
}

internal lock charge_row(partition: charge_id, reentrant: false, rank: 1) {
  description \"Per-charge row lock held across check-then-reserve, never across external I/O.\"
}

internal obligation HoldObligation(scope: actor_local, cleanup_via: charge_store.release) {
  description \"Active hold that must be captured or released before exit.\"
}

pub invariant single_capture by [billing_api, charge_store] always =
  bounded_counter(ChargeLifecycle.captures, 0..1)

pub invariant no_leaked_holds by [billing_api] on terminal_exit =
  no_active_obligations([HoldObligation])

internal component charge_store modifies [charges] {
  internal machine ChargeLifecycle(
    partition: charge_id,
    stored_in: charges.status,
    absent: 'None',
    initial: 'None'
  ) {
    ghost counter captures: Int(0..3) = 0
    @stutter_on_err(checkFree#'AlreadyHeld': ['Held', 'Captured', 'Released'])
    t_check: 'None' -> 'None' via checkFree
    t_reserve: ['None', 'Held'] -> 'Held' via reserve
    t_capture: ['Held', 'Captured'] -> 'Captured' via capture delta(captures: +1)
    t_release: 'Held' -> 'Released' via release
  }

  @tx_ro(charges, env: 'DbDown')
  internal port checkFree(charge_id: Text(1..64, bytes)) -> Unit
    fails ['AlreadyHeld' when ChargeLifecycle.state != 'None']
  {
    ok_when: ChargeLifecycle.state == 'None'
  }

  internal port reserve(charge_id: Text(1..64, bytes), amount_cents: Int(1..10_000_000)) -> Unit
    env ['DbDown']
    effects [reads(charges), writes(charges)]
    atomic db_txn(billing_db)
  {
    creates_on_ok: [HoldObligation]
  }

  @tx_rw(charges, lock: charge_row, env: 'DbDown')
  internal port capture(charge_id: Text(1..64, bytes)) -> Unit {
    discharges_on_ok: [HoldObligation]
  }

  @tx_rw(charges, lock: charge_row, env: 'DbDown')
  internal port release(charge_id: Text(1..64, bytes)) -> Unit {
    discharges_if_active_on_ok: [HoldObligation]
  }
}

internal component gateway {
  internal port authorize(charge_id: Text(1..64, bytes), amount_cents: Int(1..10_000_000)) -> Unit
    fails ['Declined']
    env ['GatewayTimeout']
    effects [external(card_network)]
    atomic none
  {
    description \"External card authorization call.\"
  }
}

internal component reconciler {
  internal port escalate(charge_id: Text(1..64, bytes)) -> Unit
    env []
    effects [external(ops_pager)]
    atomic none
  {
    description \"Escalates unreleased hold to operations for manual reconciliation.\"
    discharges_if_active_on_ok: [HoldObligation]
    assumes: [A_ops_pager_reliable]
  }
}

pub component billing_api deps [charge_store, gateway, reconciler] {
  pub port submit(charge_id: Text(1..64, bytes), amount_cents: Int(1..10_000_000)) -> Unit
    fails ['AlreadyHeld', 'Declined']
    env ['DbDown', 'GatewayTimeout', 'Escalated']
    atomic none
  {
    description \"Public billing submission entrypoint.\"
  }
}

flow charge_flow: exemplary for billing_api.submit {
  concurrency(
    partition_key: charge_id,
    conflicts: [charge_flow],
    max_actors: 2,
    crash_model: none(assumes: A_no_crash),
    assumes: *
  )
  hold_locks charge_row from s1_check to s2_reserve
  enforces [single_capture, no_leaked_holds]
  steps {
    s1_check: charge_store.checkFree(charge_id: req.charge_id) ?fail['AlreadyHeld'] ?env['DbDown']
    s2_reserve: charge_store.reserve(charge_id: req.charge_id, amount_cents: req.amount_cents) ?env['DbDown']
    s3_auth: gateway.authorize(charge_id: req.charge_id, amount_cents: req.amount_cents) on_fail { 'Declined' => c1_release } on_env { 'GatewayTimeout' => c1_release }
    s4_capture: charge_store.capture(charge_id: req.charge_id) -> ok() on_env { 'DbDown' => c1_release }
  }
  compensate {
    c1_release: charge_store.release(charge_id: req.charge_id) -> err('Declined') on_env { 'DbDown' => c2_escalate }
    c2_escalate: reconciler.escalate(charge_id: req.charge_id) -> env('Escalated')
  }
}
";

/// Valid op-line examples embedded in the `ops` and `examples` topics.
pub const EXAMPLE_OPLINES: &[&str] = &[
    "add column charges.currency Text(3..3, bytes)",
    "set charge_flow.s3_auth.retry = env: ['GatewayTimeout'], max_attempts: 2",
    "set billing_api.description = Public billing submission endpoint.",
    "del charge_flow.compensate.c1_release",
];

/// Returns the deterministic markdown/plain-text body for `topic`.
#[must_use]
pub fn topic_body(topic: GuideTopic) -> String {
    match topic {
        GuideTopic::Overview => OVERVIEW_BODY.to_owned(),
        GuideTopic::Syntax => SYNTAX_BODY.to_owned(),
        GuideTopic::Semantics => SEMANTICS_BODY.to_owned(),
        GuideTopic::Std => STD_BODY.to_owned(),
        GuideTopic::Ops => OPS_BODY.to_owned(),
        GuideTopic::ReverseEngineer => REVERSE_ENGINEER_BODY.to_owned(),
        GuideTopic::Examples => build_examples_body(),
        GuideTopic::Mcp => MCP_BODY.to_owned(),
    }
}

fn build_examples_body() -> String {
    let mut out = String::new();
    out.push_str("# Minimal Verified .faro Catalog\n\n");
    out.push_str("## faro.toml\n```toml\n");
    out.push_str(EXAMPLE_MANIFEST);
    out.push_str("```\n\n## .faro/");
    out.push_str(EXAMPLE_FARO_PATH);
    out.push_str("\n```faro\n");
    out.push_str(EXAMPLE_FARO_SOURCE);
    out.push_str("```\n\n## Sample Op-Lines (for faro_what_if / faro_propose)\n");
    for op in EXAMPLE_OPLINES {
        out.push_str("- `");
        out.push_str(op);
        out.push_str("`\n");
    }
    out
}

const OVERVIEW_BODY: &str = "\
# Faro Overview

Faro (.faro) is a deterministic, pre-code specification and formal verification language for
system architecture, data schemas, component contracts, concurrency, locks, and compensation flows.

## What Faro Models vs. Excludes
- MODELS: namespaces & visibility boundaries, datastores & isolation/commit assumptions, schemas,
  locks (with rank ordering), linear obligations, finite state machines + ghost counters, component
  ports (inputs/outputs, fails/env outcomes, effects, atomicity, idempotency), end-to-end flows
  (retries, lock spans, compensation), and safety/quiescence/exit/precondition invariants.
- EXCLUDES: Turing-complete algorithms, loops, arbitrary business logic. Model complex logic as
  contracted black-box `port`s (plus optional `spec fn` symbols); executable code stays in target languages.

## Catalog Layout Rules
- Root manifest: `faro.toml` with `[catalog] name = \"...\"`, `faro = \"0.1\"`, `root = \".faro\"`, `[libs] std = \"0.1\"`.
- Namespace <-> file path rule (enforced by `E_NAMESPACE_PATH_MISMATCH`):
  `namespace App::Orders::Checkout` MUST live at `.faro/app/orders/checkout.faro` or `.faro/app/orders/checkout/mod.faro`.
- Format canonically with `faro fmt`; check with `faro check` or `faro prove --vacuity`.

## Topic Index (call faro_guide(topic: \"<name>\"))
- `overview`: this summary and catalog layout rules.
- `syntax`: compact cheat sheet for every `.faro` declaration.
- `semantics`: E0-E3 + z3 pipeline, honest verdicts, pessimistic defaults, assumptions, vacuity.
- `std`: built-in `std::patterns`, `std::props`, `std::bus::message!`, `std::http::webhook!`.
- `ops`: one-line patch syntax for `faro_what_if` and `faro_propose`.
- `reverse_engineer`: step-by-step workflow to model an existing codebase into `.faro`.
- `examples`: minimal, vacuity-clean `faro.toml` + `.faro` catalog + sample op-lines.
- `mcp`: how all 6 MCP tools compose across multi-root workspaces.";

const SYNTAX_BODY: &str = "\
# .faro Syntax Cheat Sheet

## Header, Imports & Visibility
- Header: `faro 0.1`, `namespace A::B::C`, optional `description \"...\"`
- Imports: `import A::Other as Other`, `use std::patterns::{stutter_on_err, tx_rw}`
- Visibility on top-level/component members: `pub`, `internal`, `pub(parent)`, `pub(in A::B)`

## Datastore, Assumptions, Types, Schemas, Locks, Obligations
- `internal datastore db: relational(isolation: snapshot(assumes: A_iso), commit_outcome: known_rollback(assumes: A_rb))`
  (kinds: `relational`, `kv`, `doc`, `queue`; `commit_outcome`: `unknown_on_err` default or `known_rollback(assumes: ...)`)
- `assumptions { internal A_iso: \"...\" }`
- `pub type Money = Int(0..10_000_000)` or record `{ id: Text(1..64, bytes), ok: Bool }`
- `internal schema orders @ db (owner: store, partition: order_id) { order_id: Text(1..64, bytes) @pk, total: Int(1..9999), note: Text(0..200, bytes)?, status: Enum['New', 'Paid'] }`
- `internal lock order_row(partition: order_id, reentrant: false, rank: 1)`
- `internal obligation Hold(scope: actor_local, cleanup_via: inv.release)` (`scope`: `actor_local` | `partition_global`; optional `terminal_allowed_on_err: true`)

## Invariants
- `pub invariant inv_name by [comp1, comp2] always = <prop_expr>`
- Triggers: `always`, `on quiescence`, `on terminal_exit`, `on invoke comp.port: <pred>`

## Components, State Machines & Ports
- `pub component comp deps [dep1] modifies [orders] { ... }` (use `async_deps [...]` for non-cyclic async edges)
- `internal machine M(partition: k, stored_in: orders.status, absent: 'None', initial: 'None') { ghost counter c: Int(0..4) = 0; t1: 'None' -> 'Paid' via pay delta(c: +1) }`
- `pub port pay(id: Text(1..64, bytes)) -> Unit fails ['Declined' when M.state != 'New'] env ['Timeout'] effects [reads(orders), writes(orders), external(card_api)] atomic db_txn(db) idempotent(key: [id]) { requires: ...; ok_when: ...; ensures_ok: ...; creates_on_ok: [Hold]; discharges_on_ok: [Hold]; discharges_if_active_on_ok: [Hold]; assumes: [A_x] }`

## Flows, Lock Spans, Retries & Compensation
- `flow f: exemplary for api.submit { concurrency(partition_key: k, conflicts: [f], max_actors: 2, crash_model: none(assumes: A_nc), liveness: fair(assumes: A_fair), assumes: *) hold_locks order_row from s1 to s2 enforces [inv_name] steps { s1: _ = store.op(k: req.k) retry(env: ['Timeout'], max_attempts: 2) ?fail['Err'] on_env { 'Timeout' => c1 } } compensate { c1: store.undo(k: req.k) -> err('Aborted') } }`";

const SEMANTICS_BODY: &str = "\
# Verification Semantics (E0-E3 + z3)

## Pipeline Stages
- `expand`: deterministic lowering of `std::patterns`, `std::props`, `std::bus::message!`, `std::http::webhook!` with `OriginSpan` provenance.
- `E0` (resolution & visibility): namespace/symbol resolution, `pub`/`internal`/`pub(parent)`/`pub(in ...)` encapsulation, assumption wiring (`W_ASSUMPTION_UNWIRED`).
- `E1` (graph & structural): synchronous dependency cycles, lock rank inversions, locks held across `external(...)` I/O (`E_LOCK_HELD_ACROSS_EXTERNAL_IO`), ownership (`modifies`).
- `E2a` (intervals & static): numeric range/nullability checks, ghost counter overflow (`i8` bounds), `on invoke` precondition checks.
- `E2b` (optional `z3` SMT): contract realizability (`requires`/`ok_when`/`ensures_ok` satisfiability); reports `UNKNOWN` / skipped queries honestly when `z3` is absent.
- `E3` (bounded BFS model checker): explores concurrent actor interleavings (`max_actors`, `max_states` counter cap), checking:
  - `always`, `on quiescence`, `on terminal_exit`, and `on invoke` invariants
  - linear obligation leaks on terminal exit (`E_OBLIGATION_LEAK`)
  - deadlocks / non-reentrant lock re-acquisition / rank violations
  - deterministic escalation (`E_DETERMINISTIC_ESCALATION`)

## Honest Verdicts & Pessimistic Defaults
- Verdicts: `PROVEN`, `PROVEN_UNDER(A...)`, `BOUNDED_OK(k,p)`, `VIOLATED`, `UNKNOWN(reason)`.
- Never assume silent safety: defaults are pessimistic (`crash_between_steps`, `unknown_on_err`, `reentrant: false`, `unfair`).
- Every relaxation requires an explicitly declared and wired `A_*` assumption (`assumes: A_...`).
- Vacuity (`--vacuity` / `check_vacuity: true`): mutates guards/compensations to prove each invariant can actually fail (`W_VACUOUS_INVARIANT` flags tautologies or dead invariants).";

const STD_BODY: &str = "\
# Built-in Standard Libraries (`std::*`)

Import via `use std::patterns::{...}`, `use std::props::{...}`, `use std::bus::message!`, or `use std::http::webhook!`.
Expanded nodes retain `OriginSpan` provenance: patching an expanded node directly in `faro_what_if` / `faro_propose` fails with `E_PATTERN_OWNED` pointing to the macro callsite—edit the callsite instead.

## `std::patterns` (Attribute Macros)
- `@stutter_on_err(port#'ErrTag': ['StateA', 'StateB'])` (inside `machine`): adds explicit self-loop error transitions on listed states so E3 models failed calls without changing machine state.
- `@tx_rw(schema, lock: lock_name, env: 'DbErr')` (on `port`): expands `effects [reads(schema), writes(schema)]`, transient lock acquisition of `lock_name`, `atomic db_txn(...)`, and `env ['DbErr']`.
- `@tx_ro(schema, env: 'DbErr')` (on `port`): expands read-only transactional `effects [reads(schema)]` and `env ['DbErr']`.
- `@reconcile_outbox(...)`: expands durable outbox enqueue/reconciliation structure with explicit assumptions.

## `std::props` (Invariant Predicates)
- `bounded_counter(Machine.counter, min..max)`: checks ghost counter stays within inclusive range.
- `no_active_obligations([Obl1, Obl2])`: asserts none of the listed linear obligations remain undischarged (typically `on terminal_exit`).
- `require_states(MachineA: 'StateA', MachineB: 'StateB')`: asserts each named machine is in its required state.
- `conservation_table(cols: [M.state, M.counter], rows: [['A', 0], ['B', 1]])`: asserts tuple of machine state/counters matches one of the valid rows (typically `on quiescence`).

## `std::bus` & `std::http` (Declaration Macros)
- `std::bus::message! Name(delivery: at_least_once, ordering: partition_fifo, max_attempts: 3, dlq: DlqSym, partition: k, terminal: true, assumes: [A_bus]) { ... }` (`ordering`: `unordered` | `partition_fifo`; `terminal`: `true` | `false`)
- `std::http::webhook! Name(signature: hmac_sha256, replay_window_ms: 300000, dedup_key: event_id, partition: k, assumes: [A_hmac]) { ... }`
- Both enforce M1-M6 validation: required `assumes: [...]` cannot be empty (`E_LIB_HIDDEN_ASSUMPTION`).";

const OPS_BODY: &str = "\
# Op-Line Patch Syntax (`faro_what_if` & `faro_propose`)

Op-lines are single-line, JSON-escaping-free AST mutations addressing nodes by ID (never by line number).
Three verbs: `add`, `set` (`=`, `+=`, `-=`), `del`.

## `add`
- `add column <schema>.<col> <TypeExpr> [= <default>]`
  Example: `add column charges.currency Text(3..3, bytes)`
- `add port <comp>.<port> [like <existing_comp.port>] [<port_tail>]`
  Cloning via `like` copies signature/body from an existing port with minimal tokens.
- `add step <flow>.<step_id> ...` / `add lock <name>(...)` / `add obligation <name>(...)` / `add invariant ...` / `add assumption <name>: \"...\"`
- `add <macro_path>! <target>(<attrs>) [{ ... }]` (e.g. `add std::http::webhook! OrderHook(...)`).

## `set`
- `set <target>.<field> = <value>` (or `+=` / `-=` for list fields like `fails`, `env`, `in`, `enforces`)
  Examples:
  - `set charge_flow.s3_auth.retry = env: ['GatewayTimeout'], max_attempts: 2`
  - `set billing_api.description = Public billing submission endpoint.`
  - `set charge_flow.concurrency.max_actors = 2`
  - `set charge_store.reserve.fails = ['AlreadyHeld']`

## `del`
- `del <target>`
  Examples:
  - `del charge_flow.hold_locks`
  - `del charge_flow.compensate.c1_release`

## Rules & Errors
- Pass `ns: \"App::Billing\"` in `faro_what_if`/`faro_propose` to shorten local IDs.
- `E_PATTERN_OWNED`: target was synthesized by a macro (`@tx_rw`, `@stutter_on_err`, `std::bus::message!`); patch the macro callsite instead.
- Non-normative `description` edits may use `faro_propose(..., approval: \"auto_if_non_normative\")`; all normative changes require human approval via `faro proposal approve`.";

const REVERSE_ENGINEER_BODY: &str = "\
# Reverse-Engineering Existing Code into .faro

Use this workflow when modeling an existing codebase (Rust, Go, TypeScript, C#, Python, Java, etc.)
from scratch with no existing `faro.toml`.

## Code -> .faro Mapping
- Database / Redis / Queue client config -> `datastore` + `assumptions` (isolation, rollback semantics)
- DB migrations / SQL tables / ORM models -> `schema <tbl> @ <db> (owner: <repo>, partition: <pk>)`
- Row locks (`SELECT FOR UPDATE`), mutexes, distributed locks -> `lock <name>(partition: <k>, reentrant: false, rank: <n>)`
- Reservations, holds, leases, temp files, outbox records needing cleanup -> `obligation <Name>(scope: actor_local, cleanup_via: <comp.port>)`
- Entity status columns & state transitions -> `component <repo> modifies [<tbl>] { machine <Name>(...) }` + `ghost counter` for at-most-once / conservation checks
- Repository methods, HTTP/gRPC clients, service handlers -> `port` with exact `fails [...]` (domain errors), `env [...]` (timeouts/5xx/DB down), `effects [...]`, `atomic ...`, `idempotent(key: [...])`
- End-to-end request/job handlers (retries, rollbacks, DLQ/escalation) -> `flow <name>: exemplary for <api.port>` with `concurrency(...)`, `hold_locks`, `steps`, `compensate`
- Business & safety properties (no double charge, no leaked holds, no deadlock) -> `invariant` (`always`, `on terminal_exit`, `on quiescence`, `on invoke`)

## Step-by-Step Workflow
1. Create `faro.toml` in the repo root (`[catalog] name`, `faro = \"0.1\"`, `root = \".faro\"`, `[libs] std = \"0.1\"`).
2. Create `.faro/<namespace_path>.faro` matching `namespace A::B` -> `.faro/a/b.faro` (see `faro_guide(topic: \"examples\")`).
3. Start with 1 critical flow (e.g. checkout, refund, auth session, job lease) rather than the whole repo.
4. Keep algorithms abstract: model each external call or DB mutation as a black-box `port` with honest `fails` and `env` outcomes.
5. Wire every optimistic assumption (`A_*`) explicitly—never hide crashes, timeouts, or weak isolation.
6. Validate immediately over MCP (empty-ops audit mode automatically includes all preexisting findings and `line:col` on syntax/lex errors):
   `faro_what_if(catalog: \"<repo_dir>\", depth: \"prove\", check_vacuity: true)`
   Or via CLI: `faro check <repo_dir>` and `faro prove --vacuity <repo_dir>`.
7. Iterate until 0 errors, 0 warnings, and 0 vacuous invariants (`W_VACUOUS_INVARIANT`), then format with `faro fmt`.";

const MCP_BODY: &str = "\
# Faro MCP Server Workflow (6 Tools + Multi-Root)

## Available Tools
1. `faro_guide(topic?, max_tokens?, format?)`: learn `.faro` syntax, semantics, `std::*`, op-lines, or reverse-engineering (works even with no `faro.toml`).
2. `faro_catalogs(max_tokens?, format?)`: list open workspace roots and discovered `faro.toml` catalogs.
3. `faro_slice(catalog?, targets?, ns?, radius?, include?, view?, max_tokens?, format?)`: token-budgeted neighborhood slice; always call first on an existing catalog to get `base` digest and local IDs.
4. `faro_what_if(catalog?, base?, ns?, shared?, variants?, depth?, max_states?, check_repairs?, check_vacuity?, assume?, include_preexisting?, max_tokens?, format?)`:
   - Speculative dry-run of 0-3 op-line patch variants (delta-first by default).
   - Empty-ops audit mode: omitting `shared`, `variants`, `assume`, and `include_preexisting` automatically audits the catalog on disk (`include_preexisting = true`) with `line:col` on `E_PARSE`/`E_LEX_*`.
5. `faro_propose(catalog?, base, ns?, ops, title, rationale?, open_questions?, evidence?, approval?, max_states?, max_tokens?, format?)`: governed write path under `base` CAS digest -> `.faro/proposals/P-nnnn.json` for human approval (`faro proposal approve`).
6. `faro_packet(catalog?, proposal?, target?, ns?, format?, render?, max_states?, max_tokens?)`: export verified `blueprint`, `checklist`, `scenarios`, `work_package`, or Postgres `ddl`.

## Multi-Root & `catalog` Parameter
- Pass `catalog` (repo dir, `faro.toml`, or any file/subdir inside the repo) when multiple catalogs exist across open roots.
- Omitting `catalog` auto-selects when exactly 1 catalog exists; returns `E_AMBIGUOUS_CATALOG` when >1 exist.
- If the client is still replying to initial `roots/list`, catalog tools return retryable `E_ROOTS_PENDING` while `faro_guide` remains immediately available.";
