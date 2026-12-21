# Prior-step outcome guards in ordinary staged validation

**[GO for the isolated feasibility trial after separate authorization](m10f-prior-outcome-validator.review.md#independent-implementation-readiness). Planning only. M10f remains stopped at its first validator checkpoint.** The [user decisions](m10f-prior-outcome-validator.review.md#user-decisions) settle scope, ordering and the safety stop. Independent readiness covers the two feasibility checkpoints. It cannot certify the validator, authorize an experiment, authorize integration or restart M10f. The mixed-guard probe is expected to expose a compiler mismatch.

## Problem and evidence

[The locked checkpoint](m10-standard-library-migration.plan.md#phases-and-exits-for-f) requires ordinary validation to distinguish a real refund guard from a one-literal mutation. Both revisions failed identically. The producer occurs earlier in the flattened executable order. On one path a decline bypasses the refund entirely. [04, checkout](../lang/04-faro-v0.3-syntax-spec.md#catalog-outcomes) requires the unmatched branch on that path. Requiring execution or dominance to type the operand would exclude that example. Static tag membership establishes neither reachability nor a refund, reconciliation, discharge, witness or verdict.

### Governing sources

- [Milestone §0](../roadmap/milestones/m10.md), [M10 governing contract](m10-standard-library-migration.plan.md), [f decisions and stop](m10-standard-library-migration.review.md#m10f-user-decisions), [e handoff](m10e-implementation.review.md) and [c handoff](m10c-implementation.review.md). Preserve A, D1A–D4A, N1, U1 and S1. Keep generated acknowledgement at zero kill credit and its distinct bounded control separate.
- Locked [04 ordinary expressions and channels](../lang/04-faro-v0.3-syntax-spec.md#L954-L962), [diagnostics](../lang/04-faro-v0.3-syntax-spec.md#L1015-L1028), [checkout](../lang/04-faro-v0.3-syntax-spec.md#L1509-L1515) and retained [03 membership](../lang/03-faro-v0.2-syntax-spec.md#L414) and [equality](../lang/03-faro-v0.2-syntax-spec.md#L669). Both occur in authored examples. See [checkout](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L434), [OAuth](../../examples/acme-platform/.faro/app/security/authentication/oauth.faro#L208) and [webhook](../../examples/webhook-showcase/.faro/app/payments/settlement.faro#L177).
- [Language principles](../lang/design-principles.md), [verification philosophy](../architecture/verification-philosophy.md), [technology profiles](../architecture/technology-profiles.md), [ADRs 001–009](../architecture/decisions/README.md), [M9 staged boundaries](m9-named-attribute-sets.plan.md) and [known gaps](../roadmap/known-issues-later.md). No spec, ADR, profile or contract rewrite.

F = faro-lang main `707a08657903517254edea1db2f1e32e27f25dc4`. S = sibling faro-studio main `0e25b7ca9dc123434c3a4007320d56b57352d185`. The probe used F implementation base `bfa26d6d6b443afda076493cf059825afd78790a` with the planning files now committed at 707a0865. M10 plan SHA-256 `c852a05223da066784c57f91913371b85c4cbf91cb63067c3e1517f8cfc335aa`, review `40f2b0566c29e6965c4b8154ed26c34dd006c58baf80924ab5bb587a535f7478`.

Historical evidence is the private `pair.tar.gz`, SHA-256 `4c9185abc2d8c1128f94ea230ab6d71dbf02ceb2a9be15c4093412695cd968cd`. Retain the original command, module delta, logs, status and expectations per mode. Attempt 01 failed namespace/path consistency and has no validator credit. Attempt 02 corrected the namespace and pinned both revisions before observation. The disposable test alone was added to `candidate/m10_tests.rs`. Its command was

```sh
cargo test --offline --locked -p faro_engine --features m9-stage --lib candidate::m10_tests::isolated_refund_checkpoint -- --exact --nocapture
```

With Z3 5.4.1 present and with verified absence, both inputs loaded from disk and each produced one Static `E_UNRESOLVED_SYMBOL` covering the guard below. Each command exited 101. No proof ran. The private archive and original copy are historical evidence only. Reproduction must work without them.

## Example usage and independent inputs

From the disposable F copy after separate experimental authorization, create a private managed catalog per input, call `Snapshot::load(&root)`, retain its revision, then call `candidate::analyze(snapshot)`. Inspect the result with `analysis.inspect(&Scope::Full, &Selection::All, usize::MAX)`. Check exact internal diagnostics as well. In the table, `Invalid(Static)` denotes the private status. Full inspection exposes `Validation::Invalid(Some(Stage::Static))`, while public inspection withholds the stage. Use UTF-8, LF, one final LF and no other catalog files. The following two fences give the complete valid bytes. File one is `faro.toml`.

```toml
[catalog]
name = "reduced-checkout"
faro = "0.3"
root = ".faro"

[libs]
std = "0.3"
```

File two is `.faro/app/commerce/checkout.faro`.

```faro
namespace App::Commerce::Checkout

use std::props::no_active_obligations

relaxations {
  nc: "No actor crash during this checkout."
  rb: "Writes roll back on failure."
}

[commit_outcome: known_rollback(relaxed_by: rb)]
datastore db: relational {
  [writable_by_components: [payment]]
  schema payments {
    [pk] id: Uuid
    status: Enum['Uncharged', 'Captured']
  }
}

[scope: flow] obligation StockObligation
[scope: flow] obligation ChargeObligation

[check: on_flow_exit]
invariant no_unhandled_actor_obligations {
  no_active_obligations([StockObligation, ChargeObligation])
}

component inventory {
  [per: global, states: ['Free', 'Held', 'Released'], initial: 'Free']
  machine HoldLifecycle {
    reserve: 'Free' -> 'Held' on reserveStock
    release: 'Held' -> 'Released' on releaseStock
  }

  port reserveStock() {
    returns { ok: void creates [StockObligation] }
  }

  port releaseStock() {
    returns { ok: void discharges_if_active [StockObligation] }
  }
}

[deps: [inventory]]
component payment {
  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]
  machine ChargeLifecycle {
    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')
    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge
  }

  [external: [psp], writes: [db.payments]]
  port charge(id: Uuid, amount_cents: Int(100..100)) {
    requires: inventory.HoldLifecycle.state == 'Held'
    returns {
      ok: void creates [ChargeObligation],
      logic_err: ['CardDeclined'],
      env_err: ['GatewayTimeout' creates [ChargeObligation]],
    }
  }

  [external: [psp]]
  port refundPayment(id: Uuid) {
    returns {
      ok: void discharges_if_active [ChargeObligation],
      logic_err: ['RefundRejected'],
      env_err: ['GatewayTimeout'],
    }
  }
}

component order_ledger {
  port enqueueReconciliation()
}

[deps: [inventory, payment, order_ledger]]
component checkout_service {
  port submitOrder(
    order_id: Uuid,
    verified: Bool,
    tier: Enum['STANDARD', 'VIP'],
    discount_pct: Int(0..0),
    promo_pct: Int(0..0),
    subtotal_cents: Int(100..100),
    total_cents: Int(100..100),
  ) {
    requires: input.verified == true && input.tier == 'STANDARD'
    returns {
      ok: void,
      logic_err: ['CheckoutAborted'],
      env_err: ['ReconciliationEscalated'],
    }
  }
}

[enforces: [no_unhandled_actor_obligations]]
flow checkout_flow for checkout_service.submitOrder {
  concurrency {
    max_actors: 2,
    relaxed_by: [nc, rb],
    crash_model: none(relaxed_by: nc),
  }
  steps {
    s3_reserve_stock: inventory.reserveStock()
    s4_charge_payment: payment.charge(id: input.order_id, amount_cents: input.total_cents)
      retry(on: ['GatewayTimeout'], max_attempts: 2)
      catch {
        'CardDeclined' => goto c1_release_stock
        'GatewayTimeout' => goto c2_refund_payment
      }
      return ok()
  }

  compensate {
    c2_refund_payment: payment.refundPayment(id: input.order_id)
      retry(on: ['GatewayTimeout'], max_attempts: 2)
      catch {
        'RefundRejected' => goto c1_release_stock
        'GatewayTimeout' => goto c1_release_stock
      }
      goto c1_release_stock

    c1_release_stock: inventory.releaseStock()
      if c2_refund_payment.outcome in ['RefundRejected', 'GatewayTimeout'] {
        goto c3_escalate_reconciliation
      } else {
        return logic_err('CheckoutAborted')
      }

    c3_escalate_reconciliation: order_ledger.enqueueReconciliation()
      return env_err('ReconciliationEscalated')
  }
}
```

Match the single byte sequence `c2_refund_payment.outcome in ['RefundRejected', 'GatewayTimeout']` once. Change only that second list literal to `'Bogus'`. Compare the unchanged prefix and suffix. Leave the return signatures, retry lists and catches intact. Keep the positive five branch lines identical to the authored example at lines 434–438. Both manifests hash to `16f6b4140c47bdac34dc46dfe003682a7dd8442cb634da838fa856ce765ab74d`.

| Input | SHA-256 of source, then framed revision | Exact result in both environments |
|---|---|---|
| Valid | `33f357a846b9fad306121cdeac34c1157d80371ffecb4a5dc41369a4c62752cc` · `f5fcaeb4eabc8e7a3723fc7f031e27d626bcc22d4e06758abc59e0ef1d9277c6` | `Checked`, no errors or warnings. Guard [3213,3278), zero-based UTF-16 (122,9)–(122,74). |
| Invalid | `7e5603b12897bf4437a248fed5e7866bc6ef2688bed8fb7c379ed28c4c423f3c` · `841890fde8c2b5bf97d06e1f23ae698ab9ab1f1131b730c6d6edff28cd92f0ab` | `Invalid(Static)`, exactly one `E_UNKNOWN_OUTCOME_TAG`, category Static. Guard [3213,3269), UTF-16 (122,9)–(122,65). No model or verdict. |

Independently verify [snapshot framing](../../crates/faro_engine/src/catalog/snapshot.rs#L174-L210). Start with bytes `faro-source\x00\x01`, then byte 1 and manifest path and bytes, then byte 2 and `app/commerce/checkout.faro` and bytes. Prefix each path and content separately with its unsigned 64-bit big-endian byte length. Compare complete revision inputs and current root/origin separately from the digest. The table pins the pre-existing oracles. Proposed additional related sites below derive from the authored step and port name.

## Decisions locked for planning

**A, direct guards.** Cover equality and nonempty tag-list membership in ordinary step transfer guards. Preserve order within sections and flatten normal steps before compensation, including scoped steps, regardless of section placement. [04 permits either placement](../lang/04-faro-v0.3-syntax-spec.md#L123-L129) and [the formatter preserves it](../../crates/faro_syntax/src/fmt/flows.rs#L22-L50). Preserve earlier ordinary negatives and all private lexical controls. No broader expression domain, caller switch or branch substitution.

**Two ordered feasibility checks precede any acceptance work.** After explicit authorization, try the exact pair and then the Reference safety batch in a disposable copy. On any confirmed safety mismatch, preserve the counterexample and stop before accepting or integrating the validator. A separate compiler correction plan and approval are mandatory. An incomplete or masked discriminator also blocks progression. No waiver for a pre-existing defect or for membership alone.

### Closed decisions

| Decision | Choice | Status | Why / new facts |
|---|---|---|---|
| Boundary | F ordinary staged static validation only. Keep the same path under tests and non-test `m9-stage`. | Accepted | Staged analysis is exposed by the existing feature. A test-only bypass would not correct the validator. |
| Scope | A, direct equality and list membership on strictly earlier same-flow steps. | Accepted | User selected both 03 forms. |
| Order | Existing normal-first flattened executable order. | Accepted | The user selected the order of local bindings and compiled indices, independent of physical section order. |
| Domain | Selected effective logic and environment keys plus the stored success spelling `'ok'`. Test string equality only. | Provisional | [Signature construction](../../crates/faro_engine/src/candidate/core.rs#L82-L125) and [outcome storage](../../crates/faro_engine/src/check/e3/explore/actor_outcomes.rs#L562-L564) agree with the private lexical domain. Confirm collision behavior in the safety batch. |
| Diagnostics | Existing codes, expression primary and authorized context. Preserve diagnostics on all unrelated inputs. | Provisional | Existing handler diagnostics and the failed guard ranges fix the boundary. |
| Safety | Keep all capability, execution, disclosure and budget rules intact. Stop on every confirmed safety mismatch and require a separate compiler correction plan and approval. | Accepted | A checked revision becomes accessible to staged Reference assessment. |
| Sequencing | Separate plan, separate authorization, separate review and explicit later M10f restart. | Accepted | The original mandatory stop remains binding. |

**Out of scope.** No new grammar, parser, AST, IR, spec, language oracle, name resolver, public API, mode, dependency, solver lifecycle, lowering, compiler, runtime, proof policy, shipment, catalog, Studio, CLI, MCP, profile or CI workflow change. No edits to old tests, historical inputs, expectations, schedule, registry, e verdict requirements or existing plans. Only the exact tooling changes below may accommodate the new files and current digests. No advancement of f, its second validator checkpoint, mutation, replay, vacuity or later cases. The only new valid-input assessments are the independent Reference safety controls. No extra M10f work is authorized even if a probe succeeds. M10g owns the actual four catalog migrations and 22 controls with 30 enforcing pairs, h the trial and operational benchmarks, i release handoff, M11 production integration and M12 extended reporting. Keep watchdog isolation mandatory before any non-test operational solver exposure.

## Implementation file tree and reuse

C = F/crates/faro_engine/src/candidate, E = F/crates/faro_engine/src, T = F/tools/ci/m10. Only this plan is authored in this step. The review belongs to the coordinator. All code and gate work below is future work. Through checkpoint 2 work only in a disposable exact copy of F and a private evidence directory. The two Rust paths below are the only experimental deltas there. All F implementation, tooling and handoff paths are conditional on passing both checkpoints and implementation authority.

| Action | Paths | Responsibility |
|---|---|---|
| A | F/docs/plans/m10f-prior-outcome-validator.plan.md, F/docs/plans/m10f-prior-outcome-validator.review.md | Plan and separate independent critique, decisions, disposition and readiness. |
| A | F/docs/plans/m10f-prior-outcome-validator-implementation.review.md | Future implementation evidence and limits, including failures. |
| M | C/calls/static_checks.rs | Ordinary guard context, typed comparison and test module declaration. Sole validator edit. |
| A | C/calls/static_checks/outcome_tests.rs | Isolated staged tests, raw string fixture and independent expected data. |
| M | F/tools/ci/check_m10.py | Exact new path permissions and inventory challenges. |
| M | T/materialize.py, T/technology.py, T/portable.py | One current digest in an existing pair, reviewed dialect matches and normalized input pin. |
| D | None | Retain historical data and all prior registrations. |

### Reuse map

- [C/mod.rs](../../crates/faro_engine/src/candidate/mod.rs#L116-L140), [refresh.rs](../../crates/faro_engine/src/candidate/refresh.rs#L115-L150) and [core.rs](../../crates/faro_engine/src/candidate/core.rs#L179-L332) converge on ordinary validation. `complete` uses `complete_for(..., false)` in tests and `CheckedModel::lift` calls `validate` again. The test-only true branch supplies settings for extra operands. Keep all callers, C/core.rs and C/core/flows.rs byte-identical.
- [C/calls.rs](../../crates/faro_engine/src/candidate/calls.rs#L87-L169) already projects inputs, locals and links. Its test-only operand map and tag check are broader than this fix. [C/references.rs](../../crates/faro_engine/src/candidate/references.rs#L322-L359) intentionally leaves ordinary local paths for checking. [C/headers.rs](../../crates/faro_engine/src/candidate/headers.rs#L563-L590) records labels. Use structural owner and target via the bound table, `Facts::callees` and `Facts::signatures`. Preserve origin, route, key and audience handling.
- [E/check/e0_resolve/flows_cfg.rs](../../crates/faro_engine/src/check/e0_resolve/flows_cfg.rs#L56-L99) flattens authored steps before compensation, including scoped steps. A labeled block can alias its first step for goto. A block label supplies no called port. [C/calls/static_checks.rs](../../crates/faro_engine/src/candidate/calls/static_checks.rs#L171-L365) pairs catch expressions, then updates local bindings before transfer expressions. Reuse its traversal, Boolean requirement, arithmetic checks, `Mark` and `Context::error`.
- [E/check/e3/model/helpers.rs](../../crates/faro_engine/src/check/e3/model/helpers.rs#L14-L72), [flows.rs](../../crates/faro_engine/src/check/e3/model/flows.rs#L141-L181), [checked.rs](../../crates/faro_engine/src/check/e3/model/checked.rs#L123-L166) and [explore/eval_pred.rs](../../crates/faro_engine/src/check/e3/explore/eval_pred.rs#L271-L289) constrain admissible shapes and serve as read-only compatibility checks. Keep [operational value lookup](../../crates/faro_engine/src/candidate/operational/values.rs#L308-L344), skipped history and lexical tests unchanged.
- Reuse `candidate::fixtures::Temp` from F/crates/faro_engine/tests/support/m9_snapshot.rs, `Snapshot::load`, `Analysis::refresh`, existing inspection, [static tests](../../crates/faro_engine/src/candidate/static_tests.rs#L29-L60), trusted lift selection and test-only Reference checks with `NullSolver`. Reuse T/portable.py environments and existing M9/M10 inventory checks. No external fixture dependency.

## Future implementation steps and exits

### 1. Authenticate and reproduce red

Capture HEAD, branch, staged, unstaged, ignored inputs relevant to the gates and untracked inventories separately in both roots. Preserve S's local ignore file, local skill files and owner index. Put logs, command lines, temporary catalogs, targets and attempts in private output directories. Verify the [87-path e manifest](m10e-implementation.review.md#implementation-manifest) at its historical tree and 707a0865 against `d7474f56d27f2cecabaa4cb4a3e9b502478cc72d993f81f3d5845511ab7214c7`. Reproduce the original and subsequent M9i 89-path identities separately, CURRENT i, inventory, deadlines and fields as in [M10 starting evidence](m10-standard-library-migration.plan.md#starting-evidence-and-reuse). Authenticate both Git owner indexes, 425 + 24 regular blobs, historical/current pairs, probe, worker export and prior registry, schedules, frames, joins and manifests. Verify the 801-input normalized pin `fd0ba0e35caafe8d73fc099efde0606316fed8c394ab8da2bf4f5b999d60a192`. Record the baseline test listings and authenticate the unchanged e reports against the stated joins and hashes. Use a disposable regular-file copy of tracked F at the authenticated implementation revision, verify path and byte equality against the checkout and preserve separate hashes of both planning documents. Reject any unrelated executable delta or missing input. Keep all test assets, logs and target directories outside both checkouts. Distinguish this isolated probe from an authenticated due run.

[The existing baseline check](../../tools/ci/check_m10.py#L79-L113) rejects the new planning paths even when untracked. Record that limitation explicitly. No pin changes, Git mutation, hidden untracked set or broad path exception to run the experiment. After both checkpoints pass, phase 4 requires fresh pre-integration due runs in the real checkout with only an authenticated docs permission and its pin change. A checkpoint stop leaves this later work unrun.

**Freeze before observation.** Derive and review a manifest containing every source and single-edit variant, revision, label and target index, guard span, expected diagnostics, declared tags, route, actor bound, activation and independent branch/obligation evidence below. Pin both feature environments, exact case IDs, all selectors and the stop predicates before the first probe. Distinguish hand-derived requirements from predicted faulty results. Include the same-compiler baselines for the data-only controls of checkpoint 2. Capture those controls as part of that checkpoint from an unchanged validator copy with only its test files added. Preserve every attempt and any reviewed fixture-authoring correction. No learned golden outputs.

In C/calls/static_checks.rs add `#[cfg(test)] mod outcome_tests;` and the test file only. Put exact bytes above in private Rust constants. Use fresh `Temp` roots and replace only their own seeded `.faro/app.faro` and manifest with the specified inventory. Check the directory has exactly the intended sources. Read through the managed loader, assert disk origin, `catalog::manifest::sha256_hex`, digests, complete input equality and current sites. Use separate synthetic control catalogs. Prepare only `refund_pair` and `reference_boundary` in the disposable module initially. Require one result row for each named case before aggregate assertions so a failed first input cannot hide the second. Run the exact pair in both modes with no implementation change. Require the two historical failures with complete diagnostics and anchors. Distinguish a compile failure, wrong selector, syntax failure, unrelated stage or unexpected pass from the required red state.

From the disposable F copy run the following separately in each verified environment. The test name deliberately avoids all existing M9, M10b and later discovery prefixes.

```sh
cargo test --locked --offline -p faro_engine --features m9-stage --lib candidate::calls::static_checks::outcome_tests::refund_pair -- --exact --nocapture
```

Wrap targeted library commands with `python3 -B` using T on the import path and `with portable.environment(absent=absent)` for each Boolean. Record actual argv, cwd, revision and target, `shutil.which("z3")`, live version and successful `(check-sat)` → `sat`, or verified absence before and after. Keep exit codes, stdout and stderr separately, including failures. Use `subprocess.run` with status collection and check the postconditions after leaving the context. Compare the exact test list and executed names, including nonempty case inventories. No forced solver answer. The pair itself invokes no solver.

For both full workspace listings and complete Cargo workspace runs in **each** mode use `portable.environment(absent=absent, census=True)` to retain the pinned toolchain's `rustdoc`, including compile-fail doctests. Keep the Make and due drivers' own environments, verify their actual modes separately and do not run the shipping gates inside a missing-tool wrapper.

### 2. Trial static rule in the disposable copy

Change private functions in C/calls/static_checks.rs only. Keep the existing public `candidate::analyze(snapshot: Snapshot) -> Analysis`, `Analysis::refresh(self, loaded: Result<Snapshot, LoadError>) -> Result<Self, LoadError>`, existing visibility of `CheckedModel::lift(&self, lifted: &BTreeSet<DeclId>) -> Result<Facts, Diagnostics>` and all callers unchanged.

1. In `flows` use the existing `flat.steps` walk. Build once per flow a borrowed `BTreeMap<&str, usize>` of actual step names to their zero-based ordinals from `flat.steps.iter().enumerate()`. Use each unique label only after the existing duplicate checks. Construct this map only for the ordinary path, preserving the private operational mode's original work. Carry that same ordinal alongside `Some(step)` in the existing step iterator, and no ordinal for the chained block items. Supply a private `Guard<'a> { flow: &'a DeclId, facts: &'a Facts, order: &'a BTreeMap<&'a str, usize>, current: usize }` only for `guard == true` on executable steps in ordinary validation. Include steps in locks and transactions. Pass `None` on all other calls to `evaluate`, including block conditions, catch actions, return expressions, requires, ensures and channel guards. Preserve order and binding of arguments, catches and local results. Keep `Environment::outcomes`, `states` and the alternate test mode unchanged. In production staging this context is always ordinary. In tests disable the new context only for `operational == true`. No new runtime mode.
2. Extend private `evaluate` with final `guard: Option<Guard<'_>>`. Reuse its exact `Role::Expression` mark, ordered field-path tape after the existing property argument filter and arithmetic checks. For a guard, consult a private `fn prior_guard(ctx: &Context<'_>, env: &Environment, guard: &Guard<'_>, expr: &Expr, paths: &[Mark], related: &mut Vec<Mark>) -> Option<super::Evaluation>`. Pass the unconsumed `paths.as_slice()`. `None` runs normal `Expressions::eval` with the original iterator. `Some` represents only a complete recognized comparison, goes through the same expected-type and error path, and never retries on error. Keep `ctx.error` at the outer expression and combine evidence through the existing nested mark vector. No error filtering.
3. Peel outer `Expr::Paren` iteratively. Recognize only an entire `BinaryOp::Eq` with a direct right `Literal::Tag`, or an entire `Expr::InList` with one or more items, all `Literal::Tag`. Peel parentheses on the left only. Require exactly one `Expr::FieldPath` with one unqualified segment and exactly the field `outcome`, with exactly one matching path in the tape. A parenthesized right literal, reversed operand, `!=`, compound Boolean, non-tag or mixed list, record, call, option, projection suffix, qualified root or any other shape continues through existing evaluation unchanged. Never silently drop a list item. Duplicated legal literals have the same membership semantics.
4. Reserve `input` and `result`, respect `env.locals` including the just-bound result and all settled links via `ctx.reference(path_mark)`. These always use existing resolution, even beside a same-spelled step. Never reinterpret a failed data projection. For an eligible unlinked path resolve `ctx.index.source.table.member(guard.flow, base)`, require `Kind::Step`, exact flow parent, same document and `guard.order.get(step_id.name())` strictly less than `guard.current` after successful lookup. Byte offsets locate diagnostics only. Resolve the actual called port via `guard.facts.callees.get(step_id)` and its checked signature via `facts.signatures.get(callee)`. Require the declaration marks used for evidence. A forward, current, other-flow, block-only, absent or unresolved producer yields no new operand. No fallback to a printed name, alias-to-entry table, positional adjacency, local bind name, reachable path or unordered callee inventory. Requiring a bound call excludes a block even where headers label both as steps.
5. Check every requested tag against exact quoted `'ok'` or keys of that signature's `logic` or `env` maps, including already-settled contributions and generated port signatures. `Signature::output` means a result needs binding. It does not define success. Exclude entry-only and sibling outcomes, catch and retry lists, implicit block failures, inferred effects and a fabricated skipped token as sources of domain membership. Do not remove declared tags by reachability, guarded success, policy or lift. A legal comparison yields nonoptional `Type::new(Family::Bool)`. Only these comparisons have a fully typed left operand and all-tag right operand by construction. Keep normal `types::check_with_owners` and unrelated checks intact.
6. On the first unknown literal in source order return `Some(Err("E_UNKNOWN_OUTCOME_TAG"))`. Emit a single issue per guard with related `ctx.mark(step_id)`, then `ctx.mark(callee)` for the actual declaration or existing generation site. For the refund mutation require `c2_refund_payment` [2892,2909), UTF-16 (113,4)–(113,21), then `refundPayment` [1600,1613), (61,7)–(61,20), same revision and relative path, no operation ordinal. Keep Static normalization, source ordering across issues, generated ownership and diagnostic permissions. Project using existing access controls. No tag list, hidden callee or stale site in safe output.

These are scoped typing rules. Keep the ordinary fallback on unsupported syntax and original binding failures, including earlier-stage diagnostics. No success on a partial match. Leave C/calls.rs, reference graph and lowering unchanged. Use borrowed maps and simple iteration. Indexing S executable steps in one flow takes O(S log S) time and O(S) borrowed entries. Added work per eligible condition is a constant number of ordered owner and signature lookups plus one membership lookup per literal per channel. Avoid per-expression clones of signatures and rescans of the flow. Use BTreeMap/BTreeSet for structural order, vectors for authored order, synchronous dependency-free safe Rust with no dead-code allowance, untrusted indexing or unwrap. Keep files ≤1,000 non-test lines. Current static_checks.rs is 608 total lines. Document the invariant and any exposed items with `///` and fallible API errors with `# Errors`. No new public items.

### 3. Ordered feasibility checkpoints

**Checkpoint 1, refund_pair.** Immediately after applying the trial rule run the same exact isolated pair in both modes. Require both green with the original observations, ordered related sites, full and public inspection, no public file sites, and invalid `assess(&Scope::Full, &ClaimRequest::All, ProofOptions::default())` returning `E_INVALID_REQUEST` before solver launch. No assessment of the positive checkout. On failure retain both cases and stop. A pass permits only the next authorized feasibility check. Keep additional post-checkpoint assertions separate until the first trial passes.

**Checkpoint 2, reference_boundary.** Run this immediately after the pair, before wider tests, integration, pin edits, any acceptance or further f work. Replace only the previous exact test name with `candidate::calls::static_checks::outcome_tests::reference_boundary`. Require its exact 1/1 listing and execution per mode. In a separate baseline copy with the original validator, use that same selector with its test body restricted to M's six inputs under the old static expectations. Record the test-only delta. Keep that baseline wrapper out of the trial and final module. Compare the trial's 21 pinned observations per mode (M 6, H 3, T 5, K 7) with the independent oracles. Require 19 valid and two invalid inputs, no missing or duplicate rows. It is one fixed differential batch, M first, then H, T and K below. Collect every observation in both modes before the batch assertion, without short-circuiting on a claim status. Distinguish invalid inputs, inability to compile and unsupported admission. All new positive controls use ordinary `analyze`. No lexical validation, alternate kernel, hand-built model, branch modification during execution or proof of the reduced checkout.

Use single-file synthetic `a.faro` inputs below with LF and final LF. Expand specified edits uniquely against the named original. Log exact bytes, independent revision digest, label order, operation owners, relevant tag sets and control routes. Use [CheckedModel::compile_entry](../../crates/faro_engine/src/candidate/evidence/input.rs#L133-L153) on the checked flow ID with its actual enforced slice and fresh ordered gaps and peers. Record the original compiled step indices, callees, bindings, track flags, ordered arms, transaction slots, catch and exit targets even if [assessment prerequisites](../../crates/faro_engine/src/candidate/evidence.rs#L262-L295) would later prevent exploration. For valid inputs also run existing `candidate::evidence::assess(model, None, options, &mut NullSolver)`, following [the static regression](../../crates/faro_engine/src/candidate/static_tests.rs#L225-L243). Use `ProofOptions` with 100,000 states, 64 trace steps, exhaustive reachability, 4,096 post-violation states, bindings and vacuity off. Record requested and effective options. Require the exact `Claim::Safety(flow_id)` and its status, trigger, reasons and witnesses independently of aggregate status.

For supported controls require an admitted no-crash singleton actor, unfiltered exploration, no omitted peer, no gap, no clipping or cap and actual visited route evidence. Compare [audit](../../crates/faro_engine/src/check/e3/explore/audit.rs#L11-L26) roots, visited PCs, parents, transition actions, relevant machine states, hits and retained traces. Join runtime witness index to the hit and trace with the same actor, operation, trigger and obligation. Check native model and source together where the audit omits private history. A first-parent trace cannot establish a second prefix after merging. Record reached branch PCs via the audit and use the reachability variants to expose otherwise masked exits. Do not equate any terminal with a distinct stored history. Use the fixed branch-separating controls below. If evidence still cannot discriminate, stop as incomplete. Never add a runtime observer under this plan. A precise capability refusal requires a real gap for the disputed operation and an UNKNOWN on the affected claim without false success. A different gap, unrelated witness, fallback explanation or absence of a witness cannot discharge a control.

#### M. Mixed data and history, expected stop

```faro
namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port read_value() { returns { ok: Enum['Ready'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() if p.outcome == 'ok' { goto h } else { return ok() }
    h: c.tick()
    x: let x = c.read_value()
    d: c.tick() if x == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
```

Cross three k transfers (as written, `if p.outcome in ['ok'] { goto h } else { return ok() }`, and plain `goto h`) with two labels (`x: let x` and `read_step: let x`). The single label edit changes no data binding, reference, jump or operation. Take the two plain-goto data baselines with the pre-change validator as well. The four prior-guard versions require exactly Static `E_UNRESOLVED_SYMBOL` at k's condition in the old validator. Require Checked on the two old plain-goto cases and retain both admission and assessment observations. In the trial, all six must type check. The argument-free route is p → k → h → read → d → leak → ok with O open. The only possible read value is Ready. For each of the two unchanged plain-goto inputs require identical ordinary decisions and Reference observations before and after the trial. A confirmed safety defect in either combination remains blocking. For a supported assessment require reached safety VIOLATED with `E_OBLIGATION_LEAK` for O at that exit. In every admitted guarded variant, the two forms of the p test read tracked slot 0 from k at 1. Plain goto has no such test. d at 4 uses the local bound at 3. An unsupported data condition may instead be refused as `unsupported_step_guard` with the corresponding safety UNKNOWN. It may never become a history comparison.

[The helper](../../crates/faro_engine/src/check/e3/model/helpers.rs#L14-L54) currently matches the first segment without checking suffixes or data bindings. It also filters non-tags in lists. [Ordinary transfer compilation](../../crates/faro_engine/src/check/e3/model/flows.rs#L666-L701) can therefore track step x and use slot 3 for Ready. [Successful execution](../../crates/faro_engine/src/check/e3/explore/actor_outcomes.rs#L562-L564) stores `'ok'` there. Renaming only the label removes that accidental match. **A d arm reading slot 3 as history is itself a blocking mismatch**, even with an unrelated UNKNOWN or a masked trace. A silent PROVED is a further failure. Preserve both the independent data-only defect and the newly assessable combinations. Do not repair by renaming the fixture or vetoing unrelated catalogs.

#### H. First bypass and repeated bypass

```faro
namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port pick() { returns { ok: void, logic_err: ['Skip'] } }
  port open_it() { returns { ok: void creates [O] } }
  port clear_it() { returns { ok: void discharges_if_active [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    a: c.pick() catch { 'Skip' => goto b }
    p: c.open_it() goto a
    b: c.tick() if p.outcome == 'ok' { goto clear_it } else { return ok() }
    clear_it: c.clear_it() return ok()
  }
}
```

b at 2 reads p at 1. On a first Skip, p never ran and O is closed. Require fallthrough to else. Make this branch observable in a separate control by replacing a with `a: c.tick() goto b` and b's else with `else { goto leak }`, appending `leak: c.open_it() return ok()` after clear_it. Require the leak via a → b → leak. In the opposite control replace a with `a: c.tick()` and `p: c.open_it() goto a` with `p: c.open_it() goto b` in that first-bypass control. Require a → p → b → clear_it, O discharged and safety PROVED.

In the original, also require the prefix a success → p success with O open → a Skip → b with O still open. No name collision or transaction is involved. [The existing path rule](../../crates/faro_engine/src/check/e3/explore/operational/edges.rs#L5-L29) carries a prior observation on a back edge but invalidates it on the subsequent forward bypass. A never-executed producer retains Skipped. [An unresolved read](../../crates/faro_engine/src/candidate/operational/values.rs#L326-L331) loses binding evidence. [Reference](../../crates/faro_engine/src/check/e3/explore/eval_pred.rs#L271-L299) looks up the last stored tag. Never infer that the old success justifies taking clear_it on this later visit. Require independent justification for the chosen transfer under the retained semantics or explicit uncertainty about that history. An unmatched exit with O open must expose the leak. Stale success silently avoiding it, treating ambiguous history as definitively skipped or missing route evidence blocks acceptance. No new runtime rule is chosen here.

#### T. Rollback and writer attribution

```faro
namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  [stored_in: db.rows.status, states: ['Open', 'Done']]
  machine Status { finish: ['Open', 'Done'] -> 'Done' on change_row }
  port run()
  port tick()
  [writes: [db.rows]] port change_row()
  [reads: [db.rows]] port read_row() { returns { ok: void, env_err: ['Abort'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    tx: transaction(db) {
      p: c.change_row()
      tail: c.read_row()
    } catch { 'Abort' => goto b } return ok()
    b: c.tick() if p.outcome == 'ok' { return ok() } else { goto leak }
    leak: c.open_it() return ok()
  }
}
```

- **T1, inner abort.** p at 0 succeeds and stages the machine change. A successful tail at 1 commits and returns normally. The inner read Abort must [roll back](../../crates/faro_engine/src/check/e3/explore/actor_outcomes_env.rs#L50-L76) and reach b at 2. Require the original state restored on the Open seed. The writer has no environment tag. [Rollback invalidates an earlier step's history](../../crates/faro_engine/src/check/e3/explore/feasibility.rs#L186-L204). Reject a branch that relies on p's earlier successful observation to suppress a possible leak, or a fabricated definite outcome where evidence is unresolved. Require an independently justified branch or explicit history limitation. Replace the b transfer with `goto leak` as a separate reachability control. Require the aborted path to produce `E_OBLIGATION_LEAK` for O.
- **T2, commit boundary.** From T1 replace `port change_row()` by `port change_row() { returns { ok: void, env_err: ['Busy'] } }`, replace the whole read declaration after its reads attribute with `port read_row()`, change only the catch tag to Busy, and replace b with `b: c.tick() if tail.outcome == 'ok' { goto leak } else { return ok() }`. The store uses default unknown-on-error. On success the actual transition stages a state change, satisfying [the commit work condition](../../crates/faro_engine/src/check/e3/explore/actor_tx.rs#L373-L387). Require a sole writer p with Busy and a read-only infallible tail. Observe distinct immediate Busy before tail, clean success, and [applied and rolled-back commit Busy](../../crates/faro_engine/src/check/e3/explore/actor_tx.rs#L536-L598) after the tail. Compare the Open seed, Done after application and original state on rollback. Immediate Busy bypasses tail. Normal commit returns ok. A separate b transfer `goto leak` checks reachability. Preserve branch-specific audit prefixes even if a common witness is deduplicated.
- Verify [block tag collection](../../crates/faro_engine/src/check/e3/model/flows.rs#L276-L293) against the writer. Compare [the commit assignment](../../crates/faro_engine/src/check/e3/explore/actor_tx.rs#L823-L841) with the actual exiting index, its track flag, callee and the compiled b arm reading slot 1. A feasible boundary writing the writer's Busy into the infallible tail's slot is a blocking misattribution even if the Boolean happens to match a skipped result. Do not infer the contents of an unexposed slot from a trace string. Join the observed boundary, exact compiled indices and unchanged assignment code. Require an independently justified transfer or an explicit limitation for unresolved commit history. A separate one-literal change from `'ok'` to `'Busy'` in b **must** remain Static `E_UNKNOWN_OUTCOME_TAG` on the guard. No assessment of that negative and no addition of block failures to a step domain.

These are isolated validator safety controls. They neither invoke nor satisfy M10f's later two-handler checkpoint.

#### K. Success spelling and channel collision

From H replace the steps body with the following and replace the single declared `'Skip'` with `'ok'`.

```faro
    p: c.pick() catch { 'ok' => goto err_path }
    normal_path: c.tick() if p.outcome == 'ok' { goto leak } else { return ok() }
    err_path: c.tick() if p.outcome in ['ok'] { goto leak } else { return ok() }
    leak: c.open_it() return ok()
```

[Channel checks](../../crates/faro_engine/src/candidate/library.rs#L239-L258) reject duplicate error tags across logic and environment. They permit a single explicit error spelling `'ok'` alongside success. Compare stored strings only, as in [invocation](../../crates/faro_engine/src/candidate/operational/invocation.rs#L29-L37). Require Checked, distinct success and logic routing into their respective PCs and the same match on both. To separate merged targets, replace one `goto leak` at a time with `return ok()`. Require the remaining route's named witness, once through normal_path and once through err_path. Repeat with just `logic_err` changed to `env_err`. Add the same tag on both error channels as a separate Destination `E_DUPLICATE_OUTCOME_TAG` rejection. Never infer successful application from the string alone. Loss of actual channel provenance or a required channel distinction is a separate stop.

#### Exit from feasibility

Record every source, original and trial delta, digest, command, status, complete diagnostics and raw admitted or refused observations for each mode and each named case. Review independently against frozen expectations. **On any confirmed mismatch, stop before validator acceptance.** Preserve the evidence outside both checkouts. Require a separate compiler correction plan and approval. No trial promotion, pin update, alternate validation, workaround, reclassification of a failed control, compiler or runtime edit, or later M10f work. An unresolved comparison also stops. Re-establish prerequisites from scratch after any separately reviewed correction. Only a fully green feasibility batch and authorization covering the subsequent work permit phase 4.

### 4. Conditional integration and remaining controls

**Pre-integration baseline.** Only after both checkpoints pass and integration is authorized, recheck both worktrees, prior permissions and evidence. Allow exactly the three listed documentation paths in F/tools/ci/check_m10.py, review this isolated tooling delta and recompute only the corresponding normalized source pin in T/portable.py. Preserve the 801-input count and verify those two changed tooling paths separately against the historical e manifest. Before changing the real validator or adding tests to F, rerun both due commands in step 3 of the final todo. Record both fingerprints and verify all historical bytes and joins. Label these as docs-admission baseline runs. Unexpected drift stops work. Then transfer only the reviewed Rust delta into F and repeat both checkpoints before expanding coverage. Keep the four exact test names under `candidate::calls::static_checks::outcome_tests::`. Run each with the same exact invocation pattern and every named case in both modes.

**refund_pair, additional controls.** Include a Unicode prefix comment after the namespace and LF/CRLF variants separately. Derive byte starts and ends from unique substring occurrences, compute zero-based lines and UTF-16 units independently, and reject reuse of the original spans.

**domain_and_scope.** Use this independent control at synthetic `a.faro` and pin exact variants before observation.

```faro
namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Busy' { return ok() } else { return ok() }
  }
}
```

Require Checked for `'Busy'`, `'Down'`, `'ok'`, `((p.outcome) in ['Down', 'Busy', 'Busy'])`, a prior step with no explicit errors compared to `'ok'`, and a main-step producer read from a later compensation step. Keep a second control where an earlier jump bypasses p, as in the managed pair. Exercise multiple arms and a prior result nested inside a lock. Test the [generated Topic.ack input](../../crates/faro_engine/src/candidate/static_tests.rs#L254-L259) by guarding a later tick on that actual port's success, then changing only the guard tag to an undeclared name. Keep the generator and its established channel handling intact.

Require Static `E_UNKNOWN_OUTCOME_TAG` on the entire guard for wrong case, missing first, middle or last tag, a second wrong tag in the same list, `'Skipped'`, a tag belonging only to a different step or entry, and ordinary equality with `'Bogus'`. Two bad guards produce two issues in authored order. Use two flows each with p but distinct ports and domains and repeat in reverse file discovery order. For otherwise unlinked, unbound missing, forward, self and block-label reads require the original Static `E_UNRESOLVED_SYMBOL` at the guard. Preserve existing outcomes for qualified, nested, shadowed, `input`, `result`, data-field, non-tag, empty-list if parsable, mixed, reversed, compound, argument, return, block transfer and port guard controls. A data field legal before the change remains legal. An absent field on a real record retains its normal projection error. A forward `p.outcome == 'Bad'` remains unresolved even where a later loop might execute p. Preserve [both ordinary c rejections and the private lexical invalid case](../../crates/faro_engine/src/candidate/m10c_tests.rs#L652-L666), [M9 static negatives](../../crates/faro_engine/src/candidate/static_tests.rs#L29-L105), [d lexical prior fixture](../../crates/faro_engine/src/candidate/m10d_tests/fixtures.rs#L246-L250) and all c/d registrations without changing their validation modes.

**Section ordering under domain_and_scope.** Use the component in the p/b control and replace only the flow with the following.

```faro
flow f for c.run {
  steps { p: c.tick() goto q }
  compensate { q: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() } }
}
```

Cross each of these three cases with both physical orders of those complete sections. Pin each source separately. Require the exact same ordinal map p = 0 and q = 1 in every case. Only the diagnostic sites move with the source.

| Case | Exact variant | Required ordinary result |
|---|---|---|
| Normal to compensation | As written, then change only `'ok'` to `'Bogus'` in the condition. | Checked, then Static `E_UNKNOWN_OUTCOME_TAG` at that complete condition, with p and its actual tick declaration related. |
| Compensation to normal | Replace p's transfer with `if q.outcome == 'ok' { goto q } else { return ok() }` and q's entire transfer with `return ok()`. | Static `E_UNRESOLVED_SYMBOL` at the normal guard in both layouts. |
| Bound local | From the original add `port read_value() { returns { ok: Enum['Ready'] } }` to c and replace `p: c.tick()` by `p: let p = c.read_value()`. | Static `E_UNMAPPED_INPUT` at the q guard because the enum local has no outcome field. No fallback to step history. |

Repeat the successful direction and forward rejection with membership in `['ok']`. Keep same-section prior, self and forward reads in both sections. Require membership and equality to use the same ordinal boundary. Physical site ordering continues to govern diagnostic presentation.

**Partial disclosure under domain_and_scope.** Use the following exact synthetic LF sources including one final LF each. Require full analysis of the pair as a single catalog, in both discovery orders. First change just `'Bogus'` to `'ok'` and require Checked, confirming the cross-file call is valid. For the invalid pair use `Selection::All` and `usize::MAX` throughout.

`a.faro`

```faro
namespace A
pub component remote { pub port try_once() }
```

`b.faro`

```faro
namespace B
use A::remote
[deps:[remote]] component c { port run() port tick() }
flow f for c.run {
  steps {
    p: remote.try_once()
    b: c.tick() if p.outcome == 'Bogus' { return ok() } else { return ok() }
  }
}
```

Pin G = b.faro guard [154,174), UTF-16 (6,19)–(6,39), P = b.faro p [114,115), (5,4)–(5,5), D = a.faro try_once [44,52), (1,32)–(1,40). Check [file rights](../../crates/faro_engine/src/candidate/inspection/access.rs#L94-L111) and [diagnostic projection](../../crates/faro_engine/src/candidate/inspection/diagnostics.rs#L190-L232) independently. Require no verdict, no producers, no clipping and no hidden site, path or label in any projected row. Public callable visibility conveys no file entitlement.

| Scope | Validation | Diagnostic and sites | Restricted |
|---|---|---|---|
| Full | `Invalid(Some(Static))` | One `E_UNKNOWN_OUTCOME_TAG`, G primary, [P, D] related in that order. | Neither row nor report. |
| Local B, caller | `Invalid(None)` | One `E_UNKNOWN_OUTCOME_TAG`, G primary, [P] related. | Row and report. |
| Local A, callee | `Invalid(None)` | One `restricted` row, no primary, [D] related, “Evidence withheld. Visible sites provide context only.” | Row and report. |
| Public | `Invalid(None)` | No diagnostic rows. | Report. |

**revision_and_lift.** Consume the managed resident in place with `refresh` on reload, valid → bad → valid. Compare each to a cold analysis of identical bytes and context. Verify no prior model or comparison survives invalidity. Separately change p's declaration and corresponding catch together from Busy to Retry, preserving the original guard. Require the new single guard error, then change the guard to Retry and recover. Exercise `lift(&BTreeSet::new())` and a genuine nonempty lift on a valid small control. For the latter extend [activation_changes_transaction_obligations](../../crates/faro_engine/src/candidate/static_tests.rs#L29-L60) with a preceding p calling an infallible tick and a succeeding b with `if p.outcome == 'ok'` and two ok returns, keeping the strict transaction and handler. The original validates. Lift the actual active r. Require the existing handler-only `E_UNKNOWN_OUTCOME_TAG` on the SerializationConflict arm, no guard error, no lifted model or verdict. Repeat on a valid control where lifting a named no-crash relaxation changes activation only, checking the actual changed decision, unchanged comparison and fresh facts. Never fabricate a model or lift a rejected input.

**reference_boundary, additional controls.** Keep every feasibility case. In the p/b control give the two arms distinct targets by making the matching arm jump to a final tick z and the else return ok. For direct equality require p at index 0 tracked, b at 1 with one conditional arm reading index 0 and exactly `["'Busy'"]`, jumping to index 2, else return ok. For membership require the authored ordered tag vector, including repetitions, and the same targets. Insert a preceding unrelated tick to detect hard-coded index zero. Check the same identity from the shifted positions. Require a completed, gap-free comparison. Retain the checked step count bound and all real unsupported reasons.

Check collisions with a real `input.outcome`, a just-bound record's `x.outcome`, a block alias, imported values and a later same-name local reachable by back edge. Compare data-only controls before and after, then place them next to the newly admitted guard in separate arms, same flow and independent flows of a common catalog. Do not change data resolution or couple unrelated flows' validation. The same compiler safety stop applies throughout.

### 5. Authenticate only the reviewed delta

After all targeted checks pass, inventory the actual changes. Expected implementation delta is one existing Rust file, one new Rust test file and four existing Python files. Review any discrepancy before changing pins.

- T/materialize.py retains 49 `STAGED_DELTAS`. For C/calls/static_checks.rs keep historical `bd09363ed24f76712f09b840872778083101172225d1106cd4dc008b75dd6877`, verify previous current `f94e8f2f8f8abbb2a46cf9dae63007ad9513d73fdd10c7170c65bc3b93e8d2fd` and replace only that current half with the new reviewed digest. Keep C/calls.rs current `94546684109d1629be4bd950fff315cc092206d135c7abec8791bbdc29bf1d74`. Retain all owner indexes and historical halves. Recheck the e manifest against its original tree and explicitly account for each overridden current path in the handoff. The four Python paths overlap the e manifest. Record the two Rust paths as separate deltas.
- In F/tools/ci/check_m10.py retain the three exact docs permissions and add the exact new Rust test path via a separate singleton addition set. Leave `E_ADDITIONS` at 37. Enforce disjointness and union membership. Delete and substitute each of the 38 additions independently in memory, and corrupt each half of each pair separately. Require all 76 + 98 = 174 inventory rejections with exact unique labels and the original fault coverage. Preserve earlier fault groups. Do not relax baseline, inventory or route checks.
- Review each line selected by T/technology.py `fingerprint` in both Rust paths including the embedded checkout. Update only their precise `APPROVED` count and digest where matches exist. Require the existing technology controls and inspect the actual diff for unwanted technology logic. No regex, scope or import exemptions.
- Last, independently reconstruct the T/portable.py sorted source list and hashes, including untracked files via its exact pathspec and regular-file checks. Require 801 + 1 = 802 inputs, since docs/plans lies outside this inventory. Normalize only the single 64-hex `SOURCE_PIN` literal in that module to zeroes, hash the resulting path→digest map using the existing sorted JSON encoding, update the reviewed count and pin, then recheck native and worker inventories. Preserve the probe, toolchain, original 17-entry export, M9 suite, registry `dbadc4da9725567ca5f5a2d97222ef446bde49cfa4c61c10788f4107916161a8`, e expectations `2074595f664d8193a25abef45ab4f3fd82626828ce749ec1064275db720d0d6d`, 1,651 rows, 123 fields, all deadlines and ownership. No new scheduled M10 group, driver registration or f credit.

## Must-fail matrix

| Blocking comparison | Deliberate fault | Required detection |
|---|---|---|
| Managed pair | Retain unresolved lookup, skip list item two or replace the branch | Exact input, status, code, issue count or site mismatch in each mode. |
| Ownership | Resolve by byte order, leaf name, current step, forward loop, sibling or block alias | Rejection or wrong-domain control fails, including both c forward regressions. |
| Typed scope | Admit mixed lists, unrelated contexts or shadowed data as history | Ordinary negative or data differential fails. No private mode switch. |
| Diagnostics | Use a literal span, sort related sites by offset, leak a private site or retain a verdict | Whole guard, ordered context, restricted view and request error disagree. |
| Revalidation | Reuse an old signature, drop the operand on lift or suppress handler validation | Cold/reloaded mismatch or wrong lifted result and failing site. |
| Reference | Alias data, preserve stale loop or rollback history, misattribute commit tags or conflate channel and token | M/H/T/K fails before acceptance. Require a separate plan and approval for confirmed mismatch. |
| Provenance | Alter historical or current source, omit or substitute test input, change old registry | Exact inventories, 174 negative controls, mode-specific payloads and joins fail. |
| Isolation | Hide a test through selection, expose alternate mode, modify defaults or ship the change | Exact listings, feature builds, full gates and independent diff audit fail. |

**Nonblocking follow-ups.** Additional long lists and nested parentheses within parser limits, more namespace permutations and an extra generated product family. These cannot discharge a failed blocking comparison.

## Edge cases and soundness risks

| Risk | Required behavior |
|---|---|
| Prior call skipped, retried or rolled back | Static domain stays declaration-based. Never synthesize a last outcome, discharge or legal path. |
| Shadowing, aliasing and grants | Data and authored links retain precedence. Bind from the structural step owner. Existing visibility checks govern every diagnostic site. Stop on any newly exposed compiler confusion. |
| Nondeterminism | Reverse discovery, repeated analyses, same-input cold and warm runs and both solver environments preserve authored evidence and exact revision-relative sites. |
| UNKNOWN or missing execution | INVALID and rejected requests have no verdict. Preserve real unsupported, evidence and budget reasons and independent violations. No proof from absence, clipping or a passing static check. |
| Cost or representation | No domain cloning per guard, global scan or new work budget. Keep checked narrowing and capability limits. Report actual work, timing and any drift. |

## Contract checklist

| Slot | Status | Boundary |
|---|---|---|
| Studio | Accepted | No UI state, rendering, workspace, API, grant or verdict change. Verify sibling compatibility. |
| Ownership | Accepted | F staged validation only. Existing private tests and public staged API. No new bridge. |
| Grammar, AST and IR | Accepted | Existing parse, formatter, typed declarations, kernel targets and shipping v0.2 unchanged. |
| Determinism and bounds | Provisional | Ordered owner lookup, normal-first executable ordinals, source-ordered diagnostics, unchanged counters and explicit unknowns. Confirm with the four roots. |
| Diagnostics and provenance | Provisional | Exact Static codes and sites, current authority, generated origin and `E_PATTERN_OWNED` behavior intact. |
| CLI and MCP | Accepted | No flag, JSON-RPC, line/JSON, token or caller change. |
| Self-model and examples | Accepted | Read-only checks on faro-self, ACME, IAM and webhook. Preserve solver and scratch lifecycle, cache and proposal decisions. No live migration. |
| Performance | Provisional | No shipping work or latency change expected. Measure the existing gates. No new speed claim. |

## Success criteria and final implementation todo

Only after passing both feasibility checks and receiving implementation authority, run the four staged roots between fixes with exact listings, relevant `candidate::static_tests::`, `candidate::m10c_tests::path_regressions`, inspection, refresh, proof and generated ownership controls, formatting and warning-free lint. Check the non-test feature with `cargo check --locked --offline -p faro_engine --features m9-stage --lib`. Exercise the same ordinary path in staged unit tests and confirm test-only branches remain isolated by source review and builds. Run the existing `m3_sql_e3`, `m2d_review_regressions` and `v02_e2_e3` integration suites. On a final identified tree, run sequentially from F under [M10 gates](m10-standard-library-migration.plan.md#execution-and-quality-gates) and [performance contract](m10-standard-library-migration.plan.md#performance-contract).

1. Compare exact `cargo test --locked --offline --workspace -- --list` and the same with `--features faro_engine/m9-stage` before `--`. Require 290 default unchanged, 1,565 + 4 = 1,569 unified with exactly the four new roots, no displaced IDs or selectors. Run the matching full workspace Cargo tests without `-- --list`. For both listings and full test runs require `portable.environment(absent=absent, census=True)` in each mode with `rustdoc` available. Keep the existing 18 b tests disjoint.
2. Run `make m9-verify` including `make verify-gates`, `make ci`, `make m9-check` and hidden solver. Require zero compiler and lint warnings, ≥90% shipping and staged line coverage, all 193 parser checks, 2,251 M9 assertions, four catalogs and historical 22/22 vacuity per mode.
3. Run `make m10-check` and `python3 -B tools/ci/check_m10.py --due --without-solver`. Require 462 portable cases, five local fault groups, 150 snapshot and 240 paired syntax observations per mode. Recheck fresh command/run joins and full original, static, public, operational, Actors and Effects frames (5, 2,046, 59, 283, 442 and 802). Require unchanged e portable bytes live `696fffcbdf0518e7cb54d0007eea61a1ae5309b80935cd1bf320680a44917edc` and absent `d632607e3f0eb4e3b4402c4208b250afd0eda27caba3675a16a6720fb22572ed`. New local inventory faults remain separate.
4. Run `OUT="$(mktemp -d)/workers" bash tools/ci/m10_determinism.sh` with a fresh private output path. Require two native and two offline Linux live repeats with matching bytes and original export manifest `1b8740c80e42a8854628ed25caccd0eed35556fe7f6372ba43313442936c87a6`. Run `make verify-eval` and `make docs`. Preserve historical evaluation limitations.
5. Run `make bench` and `OUT="$(mktemp -d)/work" python3 -B tools/ci/m10/performance.py --native-work --require-z3` separately with fresh private output. Verify the printed 1,500/50/300 ms limits independently, three distinct proofs, exact entry and query counts and unchanged ACME/self/IAM/webhook vectors 11,795/1,598/340/634. Record all attempts, failures, workload and environment.
6. Run `CARGO_TARGET_DIR="$PWD/.m9/studio/target" cargo test --manifest-path ../faro-studio/Cargo.toml -p faro_studio_core --features faro_engine/m9-stage` against the same dependency. No Studio product change or full release handoff. Inspect both roots, untracked and staged inventory, staged and unstaged whitespace, file sizes, dependency and feature isolation.
7. Require independent engineering `fresh-context-review` and separate specification audit on the same final fingerprint. Reconstruct the mutation and ranges from bytes, challenge the lookup and mixed-guard differential, verify empty and nonempty lifts, and audit historical halves and current pins. Repeat impacted checks on every fix. Record exact manifests, commands, solver states, counts, coverage, deviations, blockers, skips and all review dispositions in the separate implementation handoff. Any unanswered safety check, unexplained drift, missing gate or unresolved blocker holds the stop.

### Return to M10f only by later authorization

Preserve the old checkpoint failure and locked plan. Hand off this prerequisite as an explicit reviewed delta from e through 707a0865. A future M10f decision must reconcile the baseline before starting. If a separate compiler correction intervenes, authenticate its own reviewed paths and recompute all affected projections first. Assuming exactly the planned validator paths and no other changes, adjust the f projection from 824 to 825 sources, 55 pairs unchanged, 230 to 232 inventory challenges and 1,569 + 1 unified tests. Re-derive actual overlaps, pins and listings. Keep the 36 f assignments, projected 497 portable cases and six local groups unchanged. Do not change those registrations here.

Only after separate resumption authority authenticate the corrected baseline and repeat the original isolated `candidate::analyze` pair from scratch in both modes using the same managed bytes, ordinary path and anchors. On failure freeze and stop again. On success retain both assets for future registration, then repeat the exact e two-handler validator checkpoint before any dependent f freeze, invocation or semantic work. Follow every remaining [ordered f checkpoint](m10-standard-library-migration.plan.md#phases-and-exits-for-f). This prerequisite cannot substitute for that sequence.
