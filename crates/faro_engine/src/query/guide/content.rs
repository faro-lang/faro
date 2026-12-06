//! Authoritative `.faro` v0.2 guide topics, verified example catalog, and §6 op-lines.

use super::GuideTopic;

/// Canonical `faro.toml` manifest for the embedded v0.2 billing example.
pub const EXAMPLE_MANIFEST: &str = "\
[catalog]
name = \"billing_example\"
faro = \"0.2\"
root = \".faro\"

[libs]
std = \"0.2\"
";

/// Canonical, vacuity-clean `.faro` v0.2 example file matching `faro fmt`.
pub const EXAMPLE_FARO_SOURCE: &str = "\
faro 0.2

/// Minimal verified billing settlement catalog.
namespace App::Billing

use std::props::bounded_counter

relaxations {
  workers_dont_crash: \"Workers complete in-memory routing without unexpected process crashes.\"
  db_snapshot: \"Billing database transactions execute under snapshot isolation.\"
  db_rollback_known: \"Failed billing database transactions roll back cleanly.\"
}

/// Primary relational billing database.
[isolation: snapshot(relaxed_by: db_snapshot), commit_outcome: known_rollback(relaxed_by: db_rollback_known)]
datastore db: relational {
  /// Customer charge records.
  [writable_by_components: [billing]]
  schema charges {
    [pk] id: Uuid
    amount: Int(1..10_000_000)
    status: Enum['Pending', 'Settled']
  }
}

/// Per-charge lock serializing concurrent settlement attempts.
[per: db.charges.id]
lock charge_lock

/// Every charge settles at most once even under concurrent retries.
pub invariant single_settlement {
  bounded_counter(billing.ChargeState.settled_count, 0..1)
}

/// Payment processor component owning charge lifecycle state.
pub component billing {
  /// Charge lifecycle state machine.
  [per: db.charges.id, stored_in: db.charges.status, absent: 'Pending']
  machine ChargeState {
    counter settled_count: Int(0..2) = 0
    t_settle: 'Pending' -> 'Settled' on settle_charge { settled_count += 1 }
    t_dup: 'Settled' -> 'Settled' on settle_charge.logic_err('AlreadySettled')
  }

  /// Records and settles a positive customer charge.
  [writes: [db.charges], atomic: db_txn(db)]
  pub port settle_charge(charge_id: Id<db.charges>, amount: Int(1..10_000_000)) {
    returns {
      ok: { id: Id<db.charges>, settled: Bool },
      logic_err: ['AlreadySettled', 'InvalidAmount'],
      env_err: ['DbUnavailable'],
    }
    ensures: result.settled == true
  }
}

/// End-to-end settlement flow.
[enforces: [single_settlement]]
pub flow settle_flow for billing.settle_charge {
  concurrency {
    per: input.charge_id,
    crash_model: none(relaxed_by: workers_dont_crash),
  }

  steps {
    charge: let res = billing.settle_charge(charge_id: input.charge_id, amount: input.amount)
      catch {
        'AlreadySettled' | 'InvalidAmount' | 'DbUnavailable' => rethrow
      }
      return ok(res)
  }
}
";

/// Validated `.faro` v0.2 §6 op-lines corresponding to [`EXAMPLE_FARO_SOURCE`].
pub const EXAMPLE_OPLINES: &[&str] = &[
    "set App::Billing::billing.settle_charge.logic_err += 'ChargeExpired'",
    "set App::Billing::settle_flow.charge.catch += { 'ChargeExpired' => rethrow }",
    "set App::Billing::billing.settle_charge.description = Settles a verified customer charge.",
];

pub(super) const fn topic_body(topic: GuideTopic) -> &'static str {
    match topic {
        GuideTopic::Overview => OVERVIEW,
        GuideTopic::Syntax => SYNTAX,
        GuideTopic::Semantics => SEMANTICS,
        GuideTopic::Std => STD,
        GuideTopic::Ops => OPS,
        GuideTopic::ReverseEngineer => REVERSE_ENGINEER,
        GuideTopic::Examples => EXAMPLES,
        GuideTopic::Mcp => MCP,
    }
}

const OVERVIEW: &str = "\
Faro v0.2 is a verified architecture, schema, contract, and flow specification language.
Core workflow:
  1. Orient with `faro_slice` (default_ns, radius, format: line|json).
  2. Test design deltas statelessly with `faro_what_if` (depth: impact|prove, op-lines; CLI supports `--save-proposal`).
  3. Stage and approve verified changes with `faro_propose` (CAS digest + evidence token) or compare catalogs with `faro_diff`.
  4. Hand off implementation packets with `faro_packet` (blueprint, work_package, ddl, trace-driven scenarios, checklist).
Key v0.2 pillars:
  - `///` doc comments replace `description: \"...\"`.
  - `[...]` bracket attributes decorate declarations, columns, and transitions.
  - Nested `datastore db: relational { schema t { ... } }` models SQL tables directly.
  - Unified `port` blocks: `requires`, `returns { ok, logic_err, env_err }`, `ensures`.
  - Explicit `relaxations { name: \"rationale\" }` opt-outs (`relaxed_by:`) replace implicit optimism.
  - Scoped `transaction(db) { ... }` and `lock(l) { ... }` flow blocks replace flat `hold_locks`.";

const SYNTAX: &str = "\
.faro v0.2 Syntax Summary:
  Header:     faro 0.2
              namespace App::Billing
              import App::Shared as Shared
              use std::props::bounded_counter
  Docs:       /// Plain-language doc comment attached to next declaration/member/step
  Attrs:      [writes: [db.charges], atomic: db_txn(db)]
  Datastore:  datastore db: relational {
                [writable_by_components: [billing]]
                schema orders {
                  [pk] id: Uuid
                  [pk, auto_increment] seq: Int(1..)
                  [deferrable] user_id: Fk<db.users(id)>
                  amount: Int(1..1000)
                  unique(user_id, seq)
                }
              }
  Types:      void | Bool | Uuid | Int(lo..hi) | Decimal(p, s, rounding) | Text(lo..hi, bytes|codepoints)
              Bytes(lo..hi) | Instant(ms|us) | Enum['A', 'B'] | Id<db.t> | Fk<db.t(col)> | Row<db.t>
              Pick<db.t, [a, b]> | List<T>(lo..hi) | Map<K, V>(lo..hi) | { f: T } | T?
  Component:  pub component billing {
                [initial: 'Open']
                machine State { 'Open' -> 'Closed' on close }
                [writes: [db.orders], external: [stripe]]
                pub port pay(id: Id<db.orders>) {
                  requires: State.state == 'Open'
                  returns {
                    ok: { paid: Bool } creates [receipt_obl],
                    logic_err: ['Declined'],
                    env_err: ['Timeout'],
                  }
                  ensures: result.paid == true
                }
              }
  Flow:       [enforces: [inv]]
              pub flow checkout for billing.pay {
                concurrency { k: 2, per: input.id }
                steps {
                  hold: lock(l) {
                    s1: let r = billing.pay(id: input.id)
                      retry [max: 3, backoff: exp]
                      catch { 'Declined' | 'Timeout' => rethrow }
                      return ok(r)
                  }
                }
                compensate { ... }
              }
  Relaxations: relaxations { workers_dont_crash: \"Rationale text.\" }";

const SEMANTICS: &str = "\
Verification Pipeline (E0..E3 + z3):
  - expand: Deterministic expansion of `std::*` macros (`@std::http::webhook`, `@std::bus::message`, `@std::patterns::tx_rw`) with OriginSpan tracking.
  - E0:     Symbol, visibility (`pub`, `pub(parent)`, `pub(in Path)`, `internal`, `@boundary`), nested `db.schema`, `comp.Machine`, and relaxation resolution.
  - E1:     DAG/cycle checks (`E_NAMESPACE_IMPORT_CYCLE`, `E_COMPONENT_CYCLE`, `E_SCHEMA_FK_CYCLE`, `E_LOCK_ORDER_CYCLE`, `E_UNBOUNDED_FLOW_CYCLE`), lock-over-external-IO (`E_LOCK_HELD_ACROSS_EXTERNAL_IO`), external-without-env (`E_EXTERNAL_WITHOUT_ENV`).
  - E2a:    Pure-Rust interval, nullability (`E_NULLABILITY_LEAK`, `E_NESTED_OPTION`), nominal-key (`Id`/`Fk`), and data-plane `port.requires` (`E_REQUIRES_VIOLATED`, `E_CONTRACT_MISMATCH`).
  - E2b:    Optional `z3` SMT-LIB2 realizability (`UNKNOWN(no_solver)` when z3 is absent — never a silent pass).
  - E3:     Bounded concurrency model checker (`k=2` actors, `p=1` preemption/crash): invariants (`E_INVARIANT_VIOLATED`), state-plane `port.requires` (`E_REQUIRES_VIOLATED`), linear obligation leaks (`E_OBLIGATION_LEAK`), deadlocks (`E_DEADLOCK`), and vacuity checks (`W_VACUOUS_INVARIANT`).
  - SQL transactions: `transaction(db)` buffers staged writes/obligations with atomic rollback, commit-boundary `unknown_on_err`, reentrant implicit row write-locks, `read_committed`/`snapshot`/`serializable` isolation, and bounded version-stamp checks (`ensures: result == M.c`).";

const STD: &str = "\
Built-in Standard Library Macros (`std = \"0.2\"`):
  - `@std::http::webhook` (`@webhook`): expands verified HTTP webhook ingress source, consumer port, and dedup scaffolding.
  - `@std::bus::message` (`@message`): expands async message bus topic, publisher, and consumer scaffolding.
  - `@std::patterns::tx_rw` (`@tx_rw`): annotates transactional read/write port with lock + env_err defaults.
  - `std::props::{bounded_counter, conservation_table, no_active_obligations}`: standard invariant templates.
Pattern-owned declarations carry `OriginSpan` metadata; editing them directly returns `E_PATTERN_OWNED` with the macro callsite.";

const OPS: &str = "\
§6 Op-Line Grammar (`faro_what_if` & `faro_propose`):
  Modify declarations:
    set Ns::comp.port.logic_err += 'NewTag'
    set Ns::comp.port.env_err += 'Timeout'
    set Ns::comp.port.requires = State.state == 'Open'
    set Ns::comp.port.ensures = result.ok == true
    set Ns::comp.port.ok = { id: Uuid }
    set Ns::comp.port.relaxed_by += workers_dont_crash
    set Ns::comp.port.description = Updated doc comment
  Modify flow steps & blocks:
    set Ns::flow.step.args.amount = input.amount
    set Ns::flow.step.catch += { 'Timeout' => goto rollback }
    set Ns::flow.step.retry = [max: 3, backoff: exp]
    set Ns::flow.step.next = return ok(res)
    add lock_scope Ns::flow.my_lock(l) { s1, s2 }
    add transaction Ns::flow.my_tx(db) { s1, s2 }
    del Ns::flow.my_lock   # unwraps block steps in place
  Add/remove declarations:
    add [writes: [db.t]] port Ns::comp.new_port(id: Uuid) { returns { ok: void } }
    del Ns::comp.old_port";

const REVERSE_ENGINEER: &str = "\
Reverse-Engineering Existing Codebases to .faro v0.2:
  1. Start with `datastore db: relational` blocks and nested `schema` tables matching existing migrations/ORMs.
  2. Define `component` boundaries and `port` contracts (`requires`, `returns`, `ensures`, `writes`, `external`).
  3. Model critical state lifecycles as `machine` blocks inside owning components.
  4. Express cross-component workflows as `flow` blocks with `lock(...)` / `transaction(...)` scopes and `compensate` handlers.
  5. Capture known optimistic runtime assumptions in `relaxations { ... }` and verify sensitivity with `faro_what_if(assume_rank: true)`.
  6. Run `faro check --vacuity` until 0 errors and 0 `W_VACUOUS_INVARIANT` warnings.";

const EXAMPLES: &str = "\
Example `faro.toml`:
  faro = \"0.2\"
  name = \"billing_example\"
  root = \".faro\"
  [libs]
  std = \"0.2\"

Example `.faro` v0.2 snippet:
  faro 0.2
  namespace App::Billing
  relaxations { workers_dont_crash: \"No crashes during short billing routing.\" }
  datastore db: relational {
    schema charges { [pk] id: Uuid, amount: Int(1..10_000_000) }
  }
  pub component billing {
    [writes: [db.charges], atomic: db_txn(db)]
    pub port settle_charge(charge_id: Id<db.charges>, amount: Int(1..10_000_000)) {
      returns { ok: { id: Id<db.charges>, settled: Bool }, logic_err: ['InvalidAmount'] }
      ensures: result.settled == true
    }
  }

Example op-lines:
  set App::Billing::billing.settle_charge.logic_err += 'ChargeExpired'
  set App::Billing::settle_flow.charge.catch += { 'ChargeExpired' => rethrow }";

const MCP: &str = "\
Agent MCP Tool Loop (Faro v0.2 — 8 tools):
  1. `faro_guide(topic)`          — fetch concise v0.2 syntax/op-line reference on demand.
  2. `faro_catalogs()`            — discover open workspace roots and faro.toml catalogs.
  3. `faro_slice(target, r)`      — inspect bounded neighborhood within strict token cap.
  4. `faro_what_if(variants)`     — compare candidate op-line deltas (`depth: impact|prove`, `check_repairs`, `assume_rank`).
  5. `faro_propose(ops, base)`    — stage, diff, and approve verified proposals via CAS lockfile.
  6. `faro_packet(format)`        — generate `blueprint`, `work_package`, `ddl`, trace-driven `scenarios`, or `checklist` packets (`bind > 0` when `.faro/bindings/*.yaml` exists).
  7. `faro_diff(cat_a, cat_b)`    — compare structural, verdict, relaxation, and trust-anchor deltas across two catalogs.
  8. `faro_conformance(...)`      — evaluate Phase-2 code-drift conformance over `.faro/bindings/*.yaml` and root-confined ConformanceFacts bundles.";
