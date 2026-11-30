# Trial 1 Human Review Worksheet (`<= 25 min/flow` Gate)

> **Spec reference:** `docs/phase1/03-critical-review-and-decisions.md` §5 Decision 4 & §6
> **Output file to update:** `tools/v01_eval/authoring/human_review.json`
> **Generated HTML/Mermaid renders:** `tools/v01_eval/authoring/review/*.html`

## Instructions (Time-Boxed Review)

For each of the 3 blind agent-drafted `.faro` catalogs below:
1. Start a stopwatch before opening the `.faro` spec + standalone HTML/Mermaid render.
2. Check whether:
   - The modeled components, schemas, locks, machines, and flows faithfully represent the pre-fix implementation snapshot (`snapshots/<flow_id>/impl/`).
   - Every violation reported by `faro prove` is a **genuine design/implementation bug under the stated assumptions** (or count any violation you judge impossible under the stated assumptions as a **false positive**).
   - Note how many clauses you would edit (`edited_clauses`) to make the spec review-ready.
3. Stop the stopwatch and record `review_minutes`, `edited_clauses`, `false_positives`, and brief `notes` in `tools/v01_eval/authoring/human_review.json` (setting `"status": "COMPLETED"`).

---

## Flow 1 — `flow1_v1_session_reaper` (Rust, `v1-archive@1f6916f` *[unfixed internal v1 snapshot]*)
- **Source slice:** `snapshots/flow1_v1_session_reaper/impl/{session_idle_reaper.rs,agent_service_warmup_evict.rs}` (`3,231` tokens, `316` non-blank LOC)
- **Blind `.faro` spec:** `specs/flow1_v1_session_reaper/.faro/app/session/reaper.faro` (`3,654` tokens = **`1.13x`**, `3,185` normative = `0.99x`, `0.87x` LOC)
- **HTML/Mermaid render:** `review/flow1_v1_session_reaper.html`
- **Live `z3` verdict:** `VIOLATED` (`4` `E_OBLIGATION_LEAK` findings on `WarmActorObligation` when `configureAndBind` / `hydrateFromCatalog` fail with `ActorUnavailable`, plus `0` `design_only_invariants`, `10` `trusted_contracts`).
  - *Triage note for reviewer:* In `agent_service.rs`, error branches call `let _ = Self::soft_stop_agent(session_id).await;` (discarding cleanup errors), whereas the blind agent omitted the `compensate` block on `s3`/`s4` and modeled `reap_idle_session_flow` + `fast_path_observe_flow` alongside warmup. Judge whether the reported violation is a real defect (swallowed cleanup error / leaked actor) or a false positive due to missing `compensate` modeling!

## Flow 2 — `flow2_oss_csharp_wolverine_outbox` (C#, `JasperFx/wolverine#5439`, MIT)
- **Source slice:** `snapshots/flow2_oss_csharp_wolverine_outbox/impl/MySqlQueueSender.cs` (`3,438` tokens, `283` non-blank LOC)
- **Blind `.faro` spec:** `specs/flow2_oss_csharp_wolverine_outbox/.faro/app/outbox.faro` (`2,313` tokens = **`0.67x`**, `1,984` normative = `0.58x`, `0.67x` LOC)
- **HTML/Mermaid render:** `review/flow2_oss_csharp_wolverine_outbox.html`
- **Live `z3` verdict:** `VIOLATED` on non-transactional flows, `PROVED` (`2/2` vacuity kills) on transactional `move_or_write_to_queue_flow` (`0` `design_only_invariants`, `5` `trusted_contracts`):
  - `move_to_queue_flow`: `E_INVARIANT_VIOLATED` (`no_dual_queue_residency` -> `EnvelopeLocation='BothOutgoingAndQueue'` after autocommitted `insertIntoQueue`).
  - `move_to_scheduled_flow`: `E_INVARIANT_VIOLATED` (`no_dual_scheduled_residency` -> `EnvelopeLocation='BothOutgoingAndScheduled'`).
  - `queue_consume_and_recover_flow` / `scheduled_consume_and_recover_flow`: `E_OBLIGATION_LEAK` (`PendingOutgoingDelete` when `deleteOutgoing` hits `DbUnavailable`).

## Flow 3 — `flow3_oss_rust_hyperswitch_payouts` (Rust, `juspay/hyperswitch#14931`, Apache-2.0)
- **Source slice:** `snapshots/flow3_oss_rust_hyperswitch_payouts/impl/{routes_payouts.rs,core_payouts_fulfill.rs}` (`3,506` tokens, `349` non-blank LOC)
- **Blind `.faro` spec:** `specs/flow3_oss_rust_hyperswitch_payouts/.faro/app/payouts.faro` (`2,100` tokens = **`0.60x`**, `1,815` normative = `0.52x`, `0.51x` LOC)
- **HTML/Mermaid render:** `review/flow3_oss_rust_hyperswitch_payouts.html`
- **Live `z3` verdict:** `VIOLATED` (`2` `E_OBLIGATION_LEAK` findings on `UnrecordedDisbursement` when `executeGateway -> ok` is followed by `updateAttemptFulfilled -> DbUnavailable`, leaving `PayoutAttemptLifecycle='RequiresFulfillment'` with money disbursed; `0` `design_only_invariants`, `1` `trusted_contract`).
  - *Triage note for reviewer:* Check both the unrecorded-disbursement leak AND whether removing the leak exposes the concurrent `DoubleDisbursed` race directly in E3.

---

## Recording Template (`tools/v01_eval/authoring/human_review.json`)

```json
{
  "schema_version": "1.0",
  "reviewer": "pawelr",
  "status": "COMPLETED",
  "flows": {
    "flow1_v1_session_reaper": {
      "review_minutes": 0.0,
      "edited_clauses": 0,
      "false_positives": 0,
      "notes": ""
    },
    "flow2_oss_csharp_wolverine_outbox": {
      "review_minutes": 0.0,
      "edited_clauses": 0,
      "false_positives": 0,
      "notes": ""
    },
    "flow3_oss_rust_hyperswitch_payouts": {
      "review_minutes": 0.0,
      "edited_clauses": 0,
      "false_positives": 0,
      "notes": ""
    }
  }
}
```
