# Prior-step outcome guards in ordinary staged validation

**A1 evidence requirements locked for planning.** A fresh trial requires a recorded GO from [A1 independent readiness](m10f-prior-outcome-validator.review.md#a1-independent-readiness) and separate authorization. The [original clearance](m10f-prior-outcome-validator.review.md#independent-implementation-readiness) is historical. Trial 02 failed at checkpoint 2. [Reference history correction](m10f-reference-history-correction-implementation.review.md) cleared its own review. The [validator choices](m10f-prior-outcome-validator.review.md#user-decisions), [A1 decision](m10f-reference-history-correction.review.md#user-decisions) and [authority sequence](m10f-reference-history-correction.plan.md#later-authority) govern a fresh trial. No rerun, validator acceptance, integration or M10f restart is authorized. M10f remains stopped at its first validator checkpoint.

## Problem and evidence

[The locked checkpoint](m10-standard-library-migration.plan.md#phases-and-exits-for-f) requires ordinary validation to distinguish a real refund guard from a one-literal mutation. Both revisions failed identically. The producer occurs earlier in the flattened executable order. On one path a decline bypasses the refund entirely. [04, checkout](../lang/04-faro-v0.3-syntax-spec.md#catalog-outcomes) requires the unmatched branch on that path. Requiring execution or dominance to type the operand would exclude that example. Static tag membership establishes neither reachability nor a refund, reconciliation, discharge, witness or verdict.

### Governing sources

- [Milestone §0](../roadmap/milestones/m10.md), [M10 governing contract](m10-standard-library-migration.plan.md), [f decisions and stop](m10-standard-library-migration.review.md#m10f-user-decisions), [e handoff](m10e-implementation.review.md) and [c handoff](m10c-implementation.review.md). Preserve A, D1A–D4A, N1, U1 and S1. Keep generated acknowledgement at zero kill credit and its distinct bounded control separate.
- Locked [04 ordinary expressions and channels](../lang/04-faro-v0.3-syntax-spec.md#L954-L962), [diagnostics](../lang/04-faro-v0.3-syntax-spec.md#L1015-L1028), [checkout](../lang/04-faro-v0.3-syntax-spec.md#L1509-L1515) and retained [03 membership](../lang/03-faro-v0.2-syntax-spec.md#L414) and [equality](../lang/03-faro-v0.2-syntax-spec.md#L669). Both occur in authored examples. See [checkout](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L434), [OAuth](../../examples/acme-platform/.faro/app/security/authentication/oauth.faro#L208) and [webhook](../../examples/webhook-showcase/.faro/app/payments/settlement.faro#L177).
- [Language principles](../lang/design-principles.md), [verification philosophy](../architecture/verification-philosophy.md), [technology profiles](../architecture/technology-profiles.md), [ADRs 001–009](../architecture/decisions/README.md), [M9 staged boundaries](m9-named-attribute-sets.plan.md) and [known gaps](../roadmap/known-issues-later.md). No spec, ADR, profile or contract rewrite.

F = faro-lang main, S = sibling faro-studio main. The historical M10f probe used F implementation base `bfa26d6d6b443afda076493cf059825afd78790a` with M10 planning committed at `707a08657903517254edea1db2f1e32e27f25dc4`. M10 plan SHA-256 `c852a05223da066784c57f91913371b85c4cbf91cb63067c3e1517f8cfc335aa`, review `40f2b0566c29e6965c4b8154ed26c34dd006c58baf80924ab5bb587a535f7478`. See §1 for the current inputs.

Historical evidence is the private `pair.tar.gz`, SHA-256 `4c9185abc2d8c1128f94ea230ab6d71dbf02ceb2a9be15c4093412695cd968cd`. Retain the original command, module delta, logs, status and expectations per mode. Attempt 01 failed namespace/path consistency and has no validator credit. Attempt 02 corrected the namespace and pinned both revisions before observation. The disposable test alone was added to `candidate/m10_tests.rs`. Its command was

```sh
cargo test --offline --locked -p faro_engine --features m9-stage --lib candidate::m10_tests::isolated_refund_checkpoint -- --exact --nocapture
```

With Z3 5.4.1 present and with verified absence, both inputs loaded from disk and each produced one Static `E_UNRESOLVED_SYMBOL` covering the guard below. Each command exited 101. No proof ran. The private archive and original copy are historical evidence only. Reproduction must work without them.

### Why the trial must start over

Keep the [original evidence](m10f-reference-history-correction.plan.md#evidence-to-preserve), including all failed and inconclusive attempts. The pre-amendment validator plan and review at F commit 6fce0e6 hash to `f9685082717f9c77ec335db0755822bf8205169e8abdbd361b02323a241d2377` and `765eed0bdc67c46a36d0a05a73f94a23923855ba0dd5638134e68cdbcdc15d2e`. Trial 02 on 707a0865 used `candidate::calls::static_checks::outcome_tests::{refund_pair,reference_boundary}`. It reproduced red, separated the pair and ran six baseline controls. Its 21-case batch exited 101 in both modes. Among 19 Checked inputs, 16 admitted and three refused. Two inputs were invalid. M confused data with history, H reused stale success, T1 relied on rolled-back success and T2 could store a writer error on an infallible tail. T2_reach lacked incoming rollback evidence. Preserve the K successes. The failed trial earns no acceptance.

[Operational binding](m10f-operational-binding-correction-implementation.review.md) and [staged Reference history](m10f-reference-history-correction-implementation.review.md) separately addressed these risks. Their private, structural or forced tests cannot establish ordinary validation of guarded inputs. A1 supersedes only the future evidence requirement to execute disputed H/T routes inside the original guarded model. Require both exact guarded refusal and the independently forced execution on the same corrected compiler. No alternate way to pass.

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
| A1 | Exact attributed refusals plus fresh forced H/T routes, including staged delta and merge. Preserve all other discriminators. | Accepted | [A1](m10f-reference-history-correction.review.md#user-decisions) requires both parts. An UNKNOWN alone has no credit. |
| Test access | Child of the existing private history recorder's parent. Four distinct new roots. | Provisional | Permits exact observation with no new API or compiler behavior. |
| Sequencing | Separate amendment review and readiness, rerun authority, trial review, validator acceptance decision, later integration authority and review, explicit M10f restart. | Accepted | Every stop remains binding. |

**Out of scope.** No new grammar, parser, AST, IR, spec, language oracle, name resolver, public API, mode, dependency, solver lifecycle, lowering, compiler, runtime, proof policy, shipment, catalog, Studio, CLI, MCP, profile or CI workflow change. No edits to old tests, historical inputs, expectations, schedule, registry, e verdict requirements or other plans. Only the exact tooling changes below may accommodate the new files and current digests. No advancement of f, its second validator checkpoint, mutation, replay, vacuity or later cases. The only new valid-input assessments are the independent Reference safety controls. No extra M10f work is authorized even if a probe succeeds. M10g owns the actual four catalog migrations and 22 controls with 30 enforcing pairs, h the trial and operational benchmarks, i release handoff, M11 production integration and M12 extended reporting. Keep watchdog isolation mandatory before any non-test operational solver exposure.

## Implementation file tree and reuse

C = F/crates/faro_engine/src/candidate, E = F/crates/faro_engine/src, T = F/tools/ci/m10. This amendment covers only planning and roadmap handoff. The coordinator owns the review and handoff. All code and gate work is future work. Through checkpoint 2 work only in fresh disposable copies of F and private evidence directories. The three Rust paths below are the only experimental deltas there. All real implementation and tooling work requires passage of both checkpoints, independent verification, explicit acceptance and later integration authority.

| Action | Paths | Responsibility |
|---|---|---|
| M | F/docs/plans/m10f-prior-outcome-validator.plan.md, F/docs/plans/m10f-prior-outcome-validator.review.md | In-place amendment and independent critique, disposition and readiness. Preserve prior reports. |
| M | F/docs/roadmap/{milestones/m10,progress,roadmap}.md | Status and remaining decisions. |
| A | F/docs/plans/m10f-prior-outcome-validator-implementation.review.md | Future integration evidence and limits. Preserve trial failures externally. |
| M | C/calls/static_checks.rs | Ordinary guard context and typed comparison. Sole validator edit. |
| M | C/evidence/input/history.rs | Only a test module declaration. No visibility or behavioral change. |
| A | C/evidence/input/history/outcome_tests.rs | Isolated staged tests, raw string fixtures, independent comparisons and private recorder access. |
| M | F/tools/ci/check_m10.py | Exact path permissions, verified housekeeping and inventory challenges. |
| M | T/materialize.py, T/technology.py, T/portable.py | One current digest in an existing pair, reviewed dialect matches and normalized input pin. |
| D | None | Retain historical data and all prior registrations. |

### Reuse map

- [C/mod.rs](../../crates/faro_engine/src/candidate/mod.rs#L116-L140), [refresh.rs](../../crates/faro_engine/src/candidate/refresh.rs#L115-L150) and [core.rs](../../crates/faro_engine/src/candidate/core.rs#L179-L332) converge on ordinary validation. `complete` uses `complete_for(..., false)` in tests and `CheckedModel::lift` calls `validate` again. The test-only true branch supplies settings for extra operands. Keep all callers, C/core.rs and C/core/flows.rs byte-identical.
- [C/calls.rs](../../crates/faro_engine/src/candidate/calls.rs#L87-L169) already projects inputs, locals and links. Its test-only operand map and tag check are broader than this fix. [C/references.rs](../../crates/faro_engine/src/candidate/references.rs#L322-L359) intentionally leaves ordinary local paths for checking. [C/headers.rs](../../crates/faro_engine/src/candidate/headers.rs#L563-L590) records labels. Use structural owner and target via the bound table, `Facts::callees` and `Facts::signatures`. Preserve origin, route, key and audience handling.
- [E/check/e0_resolve/flows_cfg.rs](../../crates/faro_engine/src/check/e0_resolve/flows_cfg.rs#L56-L99) flattens authored steps before compensation, including scoped steps. A labeled block can alias its first step for goto. A block label supplies no called port. [C/calls/static_checks.rs](../../crates/faro_engine/src/candidate/calls/static_checks.rs#L171-L365) pairs catch expressions, then updates local bindings before transfer expressions. Reuse its traversal, Boolean requirement, arithmetic checks, `Mark` and `Context::error`.
- [E/check/e3/model/helpers.rs](../../crates/faro_engine/src/check/e3/model/helpers.rs#L14-L72), [flows.rs](../../crates/faro_engine/src/check/e3/model/flows.rs#L141-L181), [checked.rs](../../crates/faro_engine/src/check/e3/model/checked.rs#L123-L166) and [explore/eval_pred.rs](../../crates/faro_engine/src/check/e3/explore/eval_pred.rs#L271-L289) constrain admissible shapes and serve as read-only compatibility checks. Keep [operational value lookup](../../crates/faro_engine/src/candidate/operational/values.rs#L308-L344), skipped history and lexical tests unchanged.
- Reuse `candidate::fixtures::Temp` from F/crates/faro_engine/tests/support/m9_snapshot.rs, `Snapshot::load`, `Analysis::refresh`, existing inspection, [static tests](../../crates/faro_engine/src/candidate/static_tests.rs#L29-L60), trusted lift selection and test-only Reference checks with `NullSolver`. Reuse T/portable.py environments and existing M9/M10 inventory checks. No external fixture dependency.
- Reuse [compile_family](../../crates/faro_engine/src/candidate/evidence/input.rs#L155-L188), [history decisions](../../crates/faro_engine/src/candidate/evidence/input/history.rs#L529-L558), [tracking](../../crates/faro_engine/src/candidate/evidence/input/history.rs#L679-L762), [private capture](../../crates/faro_engine/src/candidate/evidence/input/history.rs#L770-L930) and [incoming::observe](../../crates/faro_engine/src/check/e3/explore/audit.rs#L314-L410). The former test location under calls cannot see the recorder. The new child can use `super::capture`, candidate analysis, inspection, fixtures, lift and evidence. Test through those entry points. Keep private helpers in calls and [history/tests.rs](../../crates/faro_engine/src/candidate/evidence/input/history/tests.rs) untouched. Run sibling tests by exact selector.

## Future implementation steps and exits

### 1. Authenticate and reproduce red

Before any rerun, require independent A1 critique, resolved findings, consistency check, separate readiness and explicit rerun authorization. Record free space, existing outputs and ownership, both heads, branches, indexes, staged and unstaged diffs, nonignored untracked paths and hashes, and relevant ignored files separately. Recheck at each boundary. Preserve all unrelated changes, logs, receipts, failed attempts, archives and originals. Follow both roots’ verified cleanup instructions even on a stop. A drift in commit, inventory, permissions, executable inputs or evidence requires explicit reconciliation before use.

**Authenticate three layers independently.**

1. Reproduce the [87-path e manifest](m10e-implementation.review.md#implementation-manifest) at bfa26d6 and 707a0865 against `d7474f56d27f2cecabaa4cb4a3e9b502478cc72d993f81f3d5845511ab7214c7`, historical 801-source pin `fd0ba0e35caafe8d73fc099efde0606316fed8c394ab8da2bf4f5b999d60a192`, eight original and subsequent M9i 89-path identities separately, CURRENT i, inventory, deadlines and fields per [M10](m10-standard-library-migration.plan.md#starting-evidence-and-reuse). Authenticate both Git owner indexes, 425 + 24 regular blobs, all historical/current pairs, probe, toolchain, 17-entry worker export, registry, schedules, frames, joins and reports. Verify trial 02 archive `9fd1d0ea733504803f2da9d3f865bbd2701636d1b341c435a684e0a0864f8293` and freeze `c796d1c0f2b1ad86dd94e644f44b2f28232ea8dcdabbacadae7696ccf78780f4`. Keep the [other correction archives](m10f-reference-history-correction.plan.md#evidence-to-preserve) and intervening attempts.
2. F main HEAD `6fce0e695b068508c01552765b41217b75f31fc1` is the [binding baseline](m10f-operational-binding-correction-implementation.review.md#implementation-manifest). Confirm its eight e replacements, 79 preserved, 15-file digest `9db3b292d95c5074b770dbe39730120661f0b6fd73a84bc0c982c7ec10a345a6`, 803 raw entries `57b56b7bc9e0baa5ebe056f9ddf8b1ecf61d9f1324c06eda9db11e1831206bd8` and normalized pin `d70ea728c58eec2da42d452443f8e8e19104b350507ceb9dccefc131074cfbbf`.
3. Require the **uncommitted corrected working tree** on that HEAD. Reconstruct the [ten integrated inputs](m10f-reference-history-correction-implementation.review.md#integrated-inputs) byte for byte including both untracked files C/evidence/input/history.rs and history/tests.rs. Compare with `/private/tmp/faro-history-int03/` or authenticated retained copies. Require `delta.json` SHA-256 `db68b86c00d9e6bc285327480253812ca27bab26786a4f6f82a320dc24eb858f`, 805-entry `inventory.json` `ed45379e83847726c618e30398cae46e224c885e43f4da18cdb3571b84c53583`, and `final.md` equal to the untracked Reference implementation review `4c1fff34d1c3ec853c3d87f6b27bb1e92f86c5881782d4f3c6614b482629a426`. Raw path→SHA-256 maps use sorted JSON with two-space indentation and final LF. Independently enumerate [portable sources](../../tools/ci/m10/portable.py#L136-L175) and require normalized pin `b1572581d7488dd98f1c3cb6db50c1dfaccc9554832c1c7e729a09ce5bc53828` per §5. Confirm 75/87 e and 11/15 binding digests unchanged by comparing each manifest independently. Require 49 pairs and 52 distinct other reviewed paths, 202 inventory rejections in the reviewed receipts and the five existing path sets listed in §5, excluding the future validator addition. Check both correction reviews, unchanged e portable bytes, all runs and joins against the [integrated receipts](m10f-reference-history-correction-implementation.review.md#sequential-gates), including both failed workers and the successful third attempt. No inherited test credit.

Account separately for the modified Reference plan and review (`9c5c9385252c03d67d1a38de51d93ccf29114d10af8a3d6df9002c156ad8076a`, `9f8c50206fca813951a6c8308f3748909596786bc4923c83b8465ff7da26696e`), this amendment, review and three roadmap files. Bind their final approved bytes before copying. S main `0e25b7ca9dc123434c3a4007320d56b57352d185` retains .gitignore, .agents/references/quality-gates.md, .agents/skills/implement-review-fix/SKILL.md, both untracked plan-critique-loop-codex skill files and tools/m10/inputs/index.json. Preserve both local AGENTS.md additions of verified cleanup instructions. Their full raw SHA-256 values are F `7eb21fceeafee2d970c4691e68f28a58d34501c3a2f300e75b71261b58a8427a` and S `244f65666accd8dd3b6d2e0df9437abbeb61b377b91484a167b74fbd52d768ab`. Both indexes were unchanged at amendment start. No AGENTS.md, roadmap or plans file enters the portable map.

[baseline()](../../tools/ci/check_m10.py#L107-L150) already permits both validator planning files, the three roadmap files and all Reference paths. It rejects the AGENTS.md change on **each** root relative to fixed BASE and STUDIO_BASE, including if committed. Record that limitation. Perform authentication directly against real inputs. No alteration, staging, stash, broad exception, pin edit, due invocation or hidden untracked set for the trial. Reserve fresh pre-integration due runs for §4.

Build separate pristine trial and control trees from the authenticated **working bytes** of every F `git ls-files -co --exclude-standard -z` path (945 tracked plus three untracked here). Require distinct regular files, real parents, preserved modes, no links and exact path and digest equality. Reject HEAD-only exports and check the 805-source subset separately. Keep logs, targets, workers and transient catalogs in distinct private paths outside both roots and source copies. Obtain authenticated fixture exports from the owner checkouts where required. No dependency on a historical temporary path in Rust. Record fresh unmodified workspace listings in both modes (290 default, 1,576 unified) before wiring. Compare all names to the integrated Reference listings.

**Freeze before observation.** Derive and review a manifest containing every source and single-edit variant, revision, label and target index, guard span, expected diagnostics, declared tags, route, actor bound, activation and independent branch/obligation evidence below. Pin both solver environments, exact case IDs, all selectors and the stop predicates before the first probe. Freeze the authorized phase only. Before integration controls, independently freeze their extensions too. Distinguish hand-derived requirements from predicted faulty results. Include the same-compiler baselines for the data-only controls of checkpoint 2. Capture those controls as part of that checkpoint from an unchanged validator copy with only its test files added. Preserve every attempt and any reviewed fixture-authoring correction. No learned golden outputs.

In each disposable copy add only `#[cfg(test)] mod outcome_tests;` in C/evidence/input/history.rs and its new child file. Put the exact bytes above in private Rust constants. Use fresh `Temp` roots and replace only their own seeded `.faro/app.faro` and manifest with the specified inventory. Check the directory has exactly the intended sources. Read through the managed loader, assert disk origin, `catalog::manifest::sha256_hex`, digests, complete input equality and current sites. Use separate synthetic control catalogs. Prepare only refund_pair and reference_boundary initially. Require one result row for each named case before aggregate assertions so a failed first input cannot hide the second. Run the exact pair against trial expectations with no validator edit in both modes. Require both historical failures with complete diagnostics and anchors, aggregate exit 101 per mode. Distinguish a compile failure, wrong selector, syntax failure, unrelated stage or unexpected pass from the required red state.

From the disposable F copy run the following separately in each verified environment. The test name deliberately avoids all existing M9, M10b and later discovery prefixes.

```sh
cargo test --locked --offline -p faro_engine --features m9-stage --lib candidate::evidence::input::history::outcome_tests::refund_pair -- --exact --nocapture
```

Replace `--nocapture` with `--list` for discovery, then execute as written. Require 1/1 exact discovery and execution, no ignored rows. Use the same command with the full selector substituted for every named library root. A nonzero exit outside required red holds the stop.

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

**Checkpoint 2, reference_boundary.** Immediately after pair success in both modes, run `candidate::evidence::input::history::outcome_tests::reference_boundary` before wider tests, integration, pin edits, any acceptance or further f work. First use the separate control copy with the unchanged validator and only the six M inputs under old static expectations. Verify its test-only delta and require exit 0 in both modes. Keep this baseline wrapper out of the trial and final module. Then run the trial's single fixed 21-case batch in each mode in the exact order below. Use the same corrected compiler as the control, with only §2 and the reviewed test wiring. Collect all 21 cases per mode before disposition, without short-circuiting on a claim or a failed assertion. Preserve incomplete rows as failures. No selective retries. Run the separate forced-route root below as part of this checkpoint in both modes. Do not count extra observations as more original cases.

| Ordered IDs, expanding each brace left to right | Ordinary trial | Reference Safety in each mode |
|---|---|---|
| M_eq_{x,renamed}, M_in_{x,renamed}, M_goto_{x,renamed} | Six Checked | Six exact d refusals |
| H_repeat, H_bypass, H_direct | Three Checked | One exact b refusal, one leak, one proof |
| T1_abort, T1_reach, T2_commit, T2_reach, T2_bad_tag | Four Checked and one Static rejection | Two exact b refusals alternating with two leaks, invalid unassessed |
| K_logic_{both,normal,error}, K_env_{both,normal,error}, K_duplicate | Six Checked and one Destination rejection | Six leaks, invalid unassessed |

Require 19 Checked without issues, nine refused and ten admitted (nine reached VIOLATED with `E_OBLIGATION_LEAK` for O, one reached PROVED), plus two invalid. Never assess either invalid control. Use single-file synthetic `a.faro` inputs below with LF and final LF. Expand specified edits uniquely against the named original. Check all 23 original assets including the managed pair against trial 02's frozen bytes and revisions. Freeze the A1 expectations separately. Require all positive controls through ordinary `candidate::analyze`. No lexical validation, alternate kernel, hand-built model, branch modification during execution or proof of the reduced checkout.

For each Checked input independently run [CheckedModel::compile_entry](../../crates/faro_engine/src/candidate/evidence/input.rs#L133-L153) on the checked flow ID with its actual enforced slice and fresh ordered gaps and peers. Then separately run `candidate::evidence::assess(model, None, options, &mut NullSolver)`, following [the static regression](../../crates/faro_engine/src/candidate/static_tests.rs#L225-L243). For the original safety batch and its six controls require one direct attempt per Checked input. Use 100,000 states, 64 requested trace steps (effective `usize::MAX`), exhaustive reachability, 4,096 post-violation states, bindings and vacuity off. Compare requested and effective options, active nc and no crash, one actor, no sources or peers, all independent claims, reasons, triggers and witnesses including `Claim::Safety(A::f)`. No unrelated gap, missing dependency, filtered search, clipped evidence or budget substitution.

**Every compilation attempt.** Use separate scoped `capture::observe` calls for direct compilation and assessment. Require direct sequence 0, and [assessment retries](../../crates/faro_engine/src/candidate/evidence.rs#L234-L265) 0 and 1 on refusal, only 0 on admission. Each has empty active invariants, entry and sole participating flow A::f, Reference (family and recorded edition None), and the exact result. Compare each decision in order to independently frozen structural IDs, zero-based Site::Step, Use::Guard(0), operand ordinal 0, authored expression node, revision, file and complete span, producer ID and index or exact local with no history producer, stage, error and available tracking sets and crossing edges. No mismatch record. Require complete logs under the existing 256-attempt and 4,096-decision caps. Never manufacture a lowered operand or a model for a refusal.

Require matching `CoverageGap::Unsupported(reason)` on direct Err and on each refused assessment attempt. Assessment admission must be that Err and run.gaps exactly its singleton. Require Safety UNKNOWN with exactly `Reason::Unsupported(reason)`, undetermined trigger, no witness, no explored entry, empty traces and default audit (no root, visit, hit or edge). No substitute claim, peer, gap or malformed request. Check the discriminator itself by independently corrupting recorded consumer, producer, occurrence, stage, reason, sequence and retry presence, and replacing d with a premature k refusal while leaving final UNKNOWN intact. Each must fail. Never alter live inputs for these corruptions.

For admissions record the compiled indices, callees, bindings, track flags, ordered arms, transaction slots, catch and exit targets. Require gap-free unfiltered exploration and actual route evidence. Compare [audit](../../crates/faro_engine/src/check/e3/explore/audit.rs#L11-L26) roots, visited PCs, parents, transitions, machines, hits and traces. Join each witness index to its hit, trace, actor, operation, trigger and obligation. Check native model and source together where the audit omits private history. A first-parent trace cannot establish a second prefix after merging. Use the existing incoming observer for required incoming edges. If evidence still cannot discriminate, stop as incomplete. Never add a runtime observer under this plan.

**Guarded admissions.** For H_bypass, H_direct and all six admitted K inputs require a separate [incoming::observe](../../crates/faro_engine/src/check/e3/explore/audit.rs#L314-L410) around each assessment with its compilation capture. Each has one source-free flow, one actor, at most five steps, no machine or transaction and only one tracked producer. Require a complete capture within the existing bounds, with the same outcomes, warnings and runs as observation off. At each guard join the incoming edge's destination ID and full after-state to the outgoing edge's source ID and before-state. Check actor 0, A::f, visited PCs, action, step and FlowPort provenance against the bound call, the full `tracked_outcomes` vector and the actual successor. These guards call untracked tick, so verify their slot inputs against [target selection](../../crates/faro_engine/src/check/e3/explore/eval_pred.rs#L271-L289). Preserve each edge even when keys merge. In copies of the observations inject a spurious nonmatching slot on bypass. For every populated guard separately change only the slot index, only the token and only the incoming action. Each comparison must fail even with unchanged branches and verdicts. These evidence checks add no cases or selectors.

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

Cross k as written, `if p.outcome in ['ok'] { goto h } else { return ok() }` and plain `goto h` with `x: let x` and `read_step: let x`. The label-only edit changes no data binding, reference, jump or operation. On the unchanged validator require exactly Static `E_UNRESOLVED_SYMBOL` at k for the first four, then Checked and the precise d refusal for both plain-goto inputs. Compare those two inputs' complete ordinary and Reference records before and after the trial. The argument-free route under supported data execution would be p → k → h → read → d → leak → ok with O open, since the only possible read value is Ready.

The original expected stop occurred in trial 02. [The shared helper](../../crates/faro_engine/src/check/e3/model/helpers.rs#L14-L54) previously let d read slot 3 as history on label x. Now require the corrected [Reference arm check](../../crates/faro_engine/src/candidate/evidence/input/history.rs#L529-L558). On every guarded trial attempt first require accepted Binding at k=1 reading p=0, equality [372,389) or membership [372,391). Plain goto has no k decision. All six must refuse `x == 'Ready'` at d=4, Shape, `Operand::Local(3)`, no history producer, `unsupported_step_guard` before lowering, no tracking sets or crossings. Respectively require d spans [487,499), [495,507), [489,501), [497,509), [441,453), [449,461). Preserve the [raw label candidate](../../crates/faro_engine/src/candidate/evidence/input/history.rs#L454-L485) on every d decision. Require `Read.simple == Some(3)` for step x and `None` for read_step. Both have `typed == None`, local writer 3 and no producer ID or history index. That incidental label match allocates no slot. Any d reading history blocks acceptance even under another UNKNOWN. No supported-data substitution, rename workaround or static veto.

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

b at 2 reads p at 1. On a first Skip, p never ran and O is closed. Require fallthrough to else. Make this branch observable in a separate control by replacing a with `a: c.tick() goto b` and b's else with `else { goto leak }`, appending `leak: c.open_it() return ok()` after clear_it. In H_bypass require a's tick success → b with O closed and an empty tracked vector, including no slot 1 or fabricated skipped value. Require b's else → leak at 4 and the leak via a → b → leak. In the opposite control replace a with `a: c.tick()` and `p: c.open_it() goto a` with `p: c.open_it() goto b` in that first-bypass control. In H_direct require a → p, then p's open_it success → b with O open and exactly `[(1, "'ok'")]`. Require the match → clear_it at 3, O discharged and safety PROVED. Both compiled models track only p at 1.

**H_repeat guarded.** [The path rule](../../crates/faro_engine/src/check/e3/explore/operational/edges.rs#L5-L29) makes repeated bypass ambiguous. Require accepted Binding then Lowered at b=2 reading p=1 [499,516), original and retained track sets {1}, then Bypass refusal `ambiguous_outcome_history` on that guard with crossings ((1,0),(0,2)). No stale success, fabricated skipped token, observed branch or alternative execution on the refused input.

**Additional forced H.** From H_repeat replace only b's entire transfer with `return ok()`, leaving clear_it intact. Source SHA-256 `7268c5c4d6fc2be56b3ee539e5e5bb4c44bb9ff29075ffff519e1c3216b97ec9`. Require both prefixes in this separate admitted input. First Skip → b → ok keeps O closed with no leak. A success → p success → a Skip → b → ok carries O open from p through b and exposes the leak. Require the actual incoming edges, obligations, PCs, visited exits and hit from the open b only. This extra control never replaces the guarded H_bypass and H_direct observations above.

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

- **T1_abort.** Require b=2 reading p=0 at [793,810). Binding accepted, original and retained track sets {0}, then Transaction(0) refusal `transaction_outcome_history` on that guard before a successful Lowered decision. No bypass record. The writer has no environment tag. [Rollback](../../crates/faro_engine/src/check/e3/explore/feasibility.rs#L186-L204) makes reliance on the earlier success unsound. For T1_reach replace only b's transfer with `goto leak`. Require clean commit and inner read Abort restoring Open → b → leak.
- **T2_commit.** From T1_abort replace `port change_row()` by `port change_row() { returns { ok: void, env_err: ['Busy'] } }`, replace the whole read declaration after its reads attribute with `port read_row()`, change only the catch tag to Busy, and replace b with `b: c.tick() if tail.outcome == 'ok' { goto leak } else { return ok() }`. Require b=2 reading tail=1 at [791,811), accepted Binding and both sets {1}, then the same Transaction(0) refusal on that read, no successful Lowered or bypass decision. For T2_reach replace only b's transfer with `goto leak`. Require immediate writer Busy bypassing tail, clean success, and [applied and rolled-back commit Busy](../../crates/faro_engine/src/check/e3/explore/actor_tx.rs#L536-L598) after the tail under default unknown-on-error.
- **Attribution.** Verify [block tag collection](../../crates/faro_engine/src/check/e3/model/flows.rs#L276-L293) against sole writer p=0, its writes and Busy declaration in T2, infallible read-only tail=1, and both steps' transaction 0. Check [the commit assignment](../../crates/faro_engine/src/check/e3/explore/actor_tx.rs#L823-L841) against the actual exiting index. Require no tracked producer in either forced model. Any admitted guarded model risking a writer error on tail blocks acceptance. Never infer a slot from an action string. T2_bad_tag changes only the guard literal in T2_commit from `'ok'` to `'Busy'`. Require one Static `E_UNKNOWN_OUTCOME_TAG` [791,813), related tail [708,712) then read_row [489,497). No assessment or block failures added to a step domain.

**Mandatory forced evidence in both modes.** During reference_boundary observe T1_reach and T2_reach with [incoming::observe](../../crates/faro_engine/src/check/e3/explore/audit.rs) around the assessment, retaining the actual pre-discovery lookup and returned destination. Immediately after the 21-case batch, separately list and run `candidate::evidence::input::history::tests::forced_routes` on that identical trial fingerprint. For this separate root require assessment evidence through the existing test, with no change to its assertions or extra direct-compile requirement. Require fresh evidence for all three exact [fixtures and comparisons](../../crates/faro_engine/src/candidate/evidence/input/history/tests.rs#L1992-L2383), including additional forced H. Check its T bytes, revisions, outcomes and complete routes against the two reach cases. Require exactly one successful assessment compilation per observed run. Also compare identical projections with observation off and on. Require complete bounded captures per [Reference §4](m10f-reference-history-correction.plan.md#4-recover-the-missing-transaction-edge). Require actual canonical IDs, source, before/after actor state including attempt, transaction, tracked slots and obligations, provenance, action, committed machines, key, seen, destination and merge on each edge. No changed parent, key, deduplication or search order.

From Open require p success → tail PC globally Open with active transaction and datastore 0, staged_states exactly [(0,0,1)] (Status instance zero to Done), no staged counter. Match that destination to each pre-tail source. Require cleared active transaction and Done on clean commit → ok, Open on T1 Abort, Open on immediate T2 Busy, Done applied and Open rolled back on T2 commit Busy. Require `tx_error = Some("'Busy'")` only on the two post-tail faults. Require five edges for T1 and nine for T2. Compare the entire canonical immediate and rollback keys for equality. The rollback edge from tail must have seen the immediate b ID, merge into that exact ID and leave its immediate first parent unchanged. Trace the visited b → leak → open-O exit from every error destination, including both prefixes into the same node. Reject an unexplained split, missing edge or shortest-hit-only evidence. Require negative comparisons deleting only the staged delta, only the commit tag or only the incoming rollback edge, and corrupting source, destination and action individually. Require a reached violation and joined leak for each forced input, independently of the guarded refusals.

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

The normal variant retains only normal_path's leak, the error variant only err_path's. In both variants keep both guards. Require K_duplicate's single Destination issue (Static category) at [196,200), related [179,183) then pick [138,142), no assessment. For every admitted K require only p=0 tracked and exactly `[(0, "'ok'")]` at **each** guard. Join p's pick success (`-> ok`) to normal_path at 1 and the actual `-> logic_err 'ok'` or `-> env_err 'ok'[not_applied]` action to err_path at 2. Require the exact equality and membership arms respectively, each matching the stored token. Check both guard continuations against the specified targets, including the separated cases where one arm and its else both return ok. For K_logic_both require both incoming edges into the same leak node. For K_env_both preserve the distinct leak states with and without callee environment failure. Never infer the channel from the token.

#### Exit from feasibility

Require exact execution and exit 0 for each positive test command in each mode including the original six-row comparison. Record every source, original and trial delta, digest, listing, command, status, complete diagnostics, attempts, raw admissions, refusals and route records. Compare each mode to the independent freeze and then to the other mode, accounting separately for paths, timing and solver checks. Require independent engineering and specification review of the same frozen inputs, actual deltas, all raw observations, corruptions and decisions. No aggregate summary can override missing or wrong evidence.

**Stop after the trial.** On a confirmed compiler mismatch preserve the counterexample and require a separate correction plan and approval. Any inconclusive, missing, masked or unexplained comparison also blocks acceptance. Repeat from scratch after any separately reviewed correction. No trial promotion, pin update, alternate validation, workaround, reclassification of a failed control, compiler or runtime edit, or later M10f work. Even a clean, independently verified batch requires an explicit validator acceptance decision and later separate integration authorization before §4.

### 4. Conditional integration and remaining controls

**Pre-integration baseline.** Only after both checkpoints pass, independent verification, explicit acceptance and later integration authorization covering tooling and pins, reauthenticate §1 in both real roots. Before any validator or test edit there, resolve the two AGENTS.md blockers narrowly in F/tools/ci/check_m10.py. On **every** baseline() call, outside the changed-path loop, require the corresponding owner's tracked root AGENTS.md as a single regular index entry, read the working file via `regular_bytes` and compare its raw SHA-256 with that owner's exact §1 digest. Check both F and S even when neither file appears in the delta. Inside the loop add only the literal root path permission for each owner. Keep fixed base and ancestry checks, all existing paths, real inventories and owner identity. In isolated controls for each owner require rejection of the other owner's digest, changed bytes, untracked replacement, missing file, symlink, an unpermitted near-name path and restoration to that owner's original fixed-base bytes with AGENTS.md absent from the delta. Keep these out of the scheduled negative counts. No S edit, fixture change or directory exception. Add only the future validator implementation review documentation permission. Recompute just T/portable.py's normalized pin after independent review of these two tooling paths, preserving 805 inputs and the 202 inventory controls. Reconcile this intermediate digest separately. Before real validator work run both due commands in step 3 of the final todo, preserving 307 live and 305 hidden negatives and all joins and bytes. Any drift stops work.

Reapply only the reviewed validator rule and its test wiring on this authenticated baseline. Install test wiring alone to reproduce red in F before applying the rule. Then repeat both checkpoints from scratch with a fresh unchanged-validator control copy and both modes before expanding coverage. Verify the isolated delta against the accepted trial. Keep the four exact test names under `candidate::evidence::input::history::outcome_tests::` (refund_pair, reference_boundary, domain_and_scope, revision_and_lift). Run each with the same exact invocation pattern and every named case in both modes. Keep negative pre-change expectations exclusively in external controls.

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

After all targeted checks pass, inventory the actual changes relative to §1 including §4's intermediate tooling step. Expect two existing Rust paths, one new Rust test file and four existing Python paths. Review any discrepancy before final pin changes. Recheck each historical manifest independently, recording all supersessions with old and new digests. The four Python paths already superseded e bytes. Three already superseded binding bytes. Expect the same 75/87 and 11/15 historical digests. Of Reference's ten, five remain unchanged and four Python paths plus history.rs change. Require only the cfg(test) module declaration difference in history.rs, raw baseline `039a1aa665e8f6a7dc4a1b1ea59ccd45ce89cc0a001bca6f1c6dc18788f632de`. Preserve the other five Rust paths byte-for-byte.

- T/materialize.py retains 49 `STAGED_DELTAS`. For C/calls/static_checks.rs keep historical `bd09363ed24f76712f09b840872778083101172225d1106cd4dc008b75dd6877`, verify previous current `f94e8f2f8f8abbb2a46cf9dae63007ad9513d73fdd10c7170c65bc3b93e8d2fd` and replace only that current half with the new reviewed digest. Keep C/calls.rs current `94546684109d1629be4bd950fff315cc092206d135c7abec8791bbdc29bf1d74`. Retain all owner indexes and historical halves. Recheck the e manifest against its original tree and explicitly account for each overridden current path in the handoff. The four Python paths overlap the e manifest. Record all three Rust paths separately.
- In F/tools/ci/check_m10.py retain §4's exact permissions. Add only C/evidence/input/history/outcome_tests.rs via a singleton VALIDATOR_ADDITIONS in baseline and inventory_faults. Require 37 E_ADDITIONS, 2 BINDING_ADDITIONS, 10 BINDING_MODIFICATIONS, 2 REFERENCE_ADDITIONS, 1 REFERENCE_MODIFICATIONS and 1 new addition. All 53 distinct paths present and disjoint from the pairs. history.rs is already challenged. Delete and substitute each of the 53 independently in memory, and corrupt each half of each pair separately. Require all 106 + 98 = 204 distinct inventory rejections with exact unique labels and original fault coverage, projecting 309 live and 307 hidden negatives with only two solver substitutions differing. Preserve every earlier fault group.
- Review each line selected by T/technology.py `fingerprint` in all three Rust paths including the embedded checkout. Check prior 15 matches for static_checks.rs and 14 for history.rs. Update only justified `APPROVED` counts and digests, including review of zero-match files. Require all 54 technology controls and inspect the actual diff for unwanted technology logic. No regex, scope or import exemptions.
- Last, independently reconstruct the T/portable.py sorted source list and hashes, including untracked files via its exact pathspec and regular-file checks. Require 805 + 1 = 806 inputs. Set the count first. Normalize only the single 64-hex `SOURCE_PIN` literal in that module to zeroes, hash the resulting path→digest map using default sorted JSON without a final newline, update the reviewed pin last, then recheck native and worker inventories. Preserve the probe, toolchain, original 17-entry export, M9 suite, registry `dbadc4da9725567ca5f5a2d97222ef446bde49cfa4c61c10788f4107916161a8`, e expectations `2074595f664d8193a25abef45ab4f3fd82626828ce749ec1064275db720d0d6d`, 1,651 rows, 123 fields, all deadlines and ownership. No new scheduled M10 group, driver registration or f credit.

## Must-fail matrix

| Blocking comparison | Deliberate fault | Required detection |
|---|---|---|
| Managed pair | Retain unresolved lookup, skip list item two or replace the branch | Exact input, status, code, issue count or site mismatch in each mode. |
| Ownership | Resolve by byte order, leaf name, current step, forward loop, sibling or block alias | Rejection or wrong-domain control fails, including both c forward regressions. |
| Typed scope | Admit mixed lists, unrelated contexts or shadowed data as history | Ordinary negative or data differential fails. No private mode switch. |
| Diagnostics | Use a literal span, sort related sites by offset, leak a private site or retain a verdict | Whole guard, ordered context, restricted view and request error disagree. |
| Revalidation | Reuse an old signature, drop the operand on lift or suppress handler validation | Cold/reloaded mismatch or wrong lifted result and failing site. |
| Reference | Alias data, mask an early refusal, lose an incoming merge or staged delta, retain stale history, misattribute Busy or conflate channel and token | Exact M/H/T/K decisions, mandatory forced routes and corruption checks fail before acceptance. Require a separate plan and approval for a confirmed compiler mismatch. |
| Provenance | Alter historical or current source, omit or substitute test input, change old registry | Exact inventories, 204 inventory rejections, mode-specific payloads and joins fail. |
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

Only after §4 authority and passage of the repeated checkpoints, run the four staged roots between fixes with exact listings, all 12 listed `candidate::static_tests::` tests, `candidate::m10c_tests::paths` (calls the private path_regressions helper), inspection, refresh, proof and generated ownership controls, formatting and warning-free lint. Check the non-test feature with `cargo check --locked --offline -p faro_engine --features m9-stage --lib`. Exercise the same ordinary path in staged unit tests and confirm test-only branches remain isolated by source review and builds. Run the existing `m3_sql_e3`, `m2d_review_regressions` and `v02_e2_e3` integration suites. On a final identified tree, run sequentially from F under [M10 gates](m10-standard-library-migration.plan.md#execution-and-quality-gates) and [performance contract](m10-standard-library-migration.plan.md#performance-contract).

List and run each exact root in each mode on the final fingerprint, including all 11 existing [correction selectors](m10f-reference-history-correction.plan.md#5-executable-correction-controls) alongside the four new roots. Require all six `candidate::evidence::input::history::tests::{mixed_data,forced_routes,operational_data,guard_binding,history_limits,edition_families}` and five `candidate::operational::binding::tests::{operational_data,lexical_sites,history_identity,other_consumers,relational_reads}`. Expand braces into individual full IDs. Never select by suffix. Preserve both operational_data selectors, the original private operational controls, all four migrated storage checks, retry and family evidence, and separate independent violations. No lexical success substitutes for ordinary A1.

1. Compare exact `cargo test --locked --offline --workspace -- --list` and the same with `--features faro_engine/m9-stage` before `--`. Require 290 default unchanged, 1,576 + 4 = 1,580 unified with exactly the four new roots, no displaced IDs or selectors. Run the matching full workspace Cargo tests without `-- --list`. For both listings and full test runs require `portable.environment(absent=absent, census=True)` in each mode with `rustdoc` available. Compare annotations separately from IDs, including four expected panics and one compile-fail. Keep the existing 18 b tests disjoint.
2. Run `make m9-verify` including `make verify-gates`, `make ci`, `make m9-check` and hidden solver. Require zero compiler and lint warnings, ≥90% shipping and staged line coverage, all 193 parser checks, 2,251 M9 assertions, four catalogs and historical 22/22 vacuity per mode.
3. Run `make m10-check` and `python3 -B tools/ci/check_m10.py --due --without-solver`. Require 462 portable cases, five local fault groups, 150 snapshot and 240 paired syntax observations per mode. Recheck fresh command/run joins and full original, static, public, operational, Actors and Effects frames (5, 2,046, 59, 283, 442 and 802). Require unchanged e portable bytes live `696fffcbdf0518e7cb54d0007eea61a1ae5309b80935cd1bf320680a44917edc` and absent `d632607e3f0eb4e3b4402c4208b250afd0eda27caba3675a16a6720fb22572ed`. Keep local inventory faults separate. Require the exact §4 or §5 negative counts at the corresponding stage.
4. Run `OUT="$(mktemp -d)/workers" bash tools/ci/m10_determinism.sh` with a fresh private output path. Require two native and two offline Linux live repeats with matching bytes and original export manifest `1b8740c80e42a8854628ed25caccd0eed35556fe7f6372ba43313442936c87a6`. Preserve any stalled attempts and prohibit mixing runs. Record worker settings, including any CPU affinity, and require a complete matching attempt. Run `make verify-eval` and `make docs`. Check all controls even on exit 0 and preserve [historical evaluation limitations](m10f-reference-history-correction-implementation.review.md#evaluation-and-documentation).
5. Run `make bench` and `OUT="$(mktemp -d)/work" python3 -B tools/ci/m10/performance.py --native-work --require-z3` separately with fresh private output. Verify the printed 1,500/50/300 ms limits independently, three distinct proofs, exact ACME/self/IAM/webhook entries 7/10/2/1 and queries 9/14/0/1 and unchanged ACME/self/IAM/webhook vectors 11,795/1,598/340/634. Record all attempts, failures, workload and environment.
6. Run `CARGO_TARGET_DIR="$PWD/.m9/studio/target" cargo test --manifest-path ../faro-studio/Cargo.toml -p faro_studio_core --features faro_engine/m9-stage` against the same dependency. No Studio product change or full release handoff. Inspect both roots, untracked and staged inventory, staged and unstaged whitespace, file sizes, dependency and feature isolation.
7. Require independent engineering `fresh-context-review` and separate specification audit on the same final fingerprint. Reconstruct the mutation and ranges from bytes, challenge the lookup and mixed-guard differential, verify empty and nonempty lifts, and audit historical halves and current pins. Repeat impacted checks on every fix. Record exact manifests, commands, solver states, counts, coverage, deviations, blockers, skips and all review dispositions in the separate implementation handoff. Any unanswered safety check, unexplained drift, missing gate or unresolved blocker holds the stop.
8. Finish every authorized implementation session under [verified cleanup](../../AGENTS.md#mandatory-verified-cleanup) in both roots, even for failed trials. Track exact outputs across attempts. After reviews and gates stop, verify inactivity, snapshot Git and protected bytes immediately before cleanup, preserve all source and evidence, check archives against original paths and hashes, and remove only verified inactive session-owned caches and redundant outputs. Recheck protected hashes, Git, evidence access and space. Report exact changes, retention, blockers or verified no-op. Leave uncertain paths untouched and flag mismatches.

### Return to M10f only by later authorization

Preserve the old checkpoint failure and locked plan. Hand off this prerequisite as an explicit reviewed delta from e through binding, Reference and validator integration. A future M10f decision must reconcile actual overlaps, listings and pins from scratch. Conditional on exactly the planned validator tree and [23 f additions](m10-standard-library-migration.plan.md#implementation-file-tree-and-reuse-map-for-f), project 806 + 23 = 829 inputs, 49 + 6 = 55 pairs (five inspection files and routes.rs newly paired), 53 + 23 = 76 separately challenged paths and 110 + 152 = 262 inventory rejections. Count overlapping modifications once, including existing evidence/input.rs, operational.rs, explore/operational.rs and search.rs. Unified 1,580 + 1 = 1,581, default 290. Keep the 36 f assignments, projected 497 portable cases and six local groups unchanged. Do not change registrations here.

Only after separate resumption authority authenticate the corrected baseline and repeat the original isolated `candidate::analyze` pair from scratch in both modes using the same managed bytes, ordinary path and anchors. On failure freeze and stop again. On success retain both assets for future registration, then repeat the exact e two-handler validator checkpoint before any dependent f freeze, invocation or semantic work. Follow every remaining [ordered f checkpoint](m10-standard-library-migration.plan.md#phases-and-exits-for-f). This prerequisite cannot substitute for that sequence.
