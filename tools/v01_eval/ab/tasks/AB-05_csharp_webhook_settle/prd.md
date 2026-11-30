# Engineering Specification: `HandleWebhookAsync` (Idempotent PSP Settlement Webhook Consumer)

Implement `SettlementWorker.HandleWebhookAsync(ISettlementWebhookDeps deps, SettlementPayload payload)` in `Solution.cs`.

## Functional Workflow & Invariants
1. **Payload Bounds & Signature Verification:**
   - Validate payload schema bounds before recording any settlement:
     - `payload.SettledCents` MUST be in `1..=10_000_000`
     - UTF-8 byte length of `payload.DeliveryId` MUST be in `1..=128`
     - UTF-8 byte length of `payload.OrderId` MUST be in `1..=64`
     - If any bound is violated, reject the webhook via `await deps.RejectAsync()` (propagating `ClientDisconnected` if responder fails) and return `WebhookError.RejectedWebhook` — never silently drop the webhook and never call `RecordSettlementAsync`!
   - Verify the HMAC-SHA256 signature and replay window via `await deps.VerifySignatureAsync(payload)`.
     - On `InvalidSignature` or `ReplayWindowExpired`: call `await deps.RejectAsync()` (propagating `ClientDisconnected`) and return `WebhookError.RejectedWebhook`.
2. **Serialized Deduplication Claim (`IDedupLock`):**
   - Acquire `await deps.AcquireDedupLockAsync(payload.OrderId)` and call `await deps.ClaimDeliveryAsync(payload.DeliveryId)`, **always releasing** `deps.ReleaseDedupLock(payload.OrderId)` in a `finally` block before writing to the settlement ledger or responding to the webhook!
   - On `AlreadyProcessed`: acknowledge the duplicate delivery via `await deps.AckAsync()` (propagating `ClientDisconnected`) and return `WebhookError.DuplicateSkipped`. Do **NOT** call `RecordSettlementAsync`!
   - On `DbUnavailable`: propagate `WebhookError.DbUnavailable`.
3. **Append-Only Settlement Write (with Bounded Retry & Compensation):**
   - Call `await deps.RecordSettlementAsync(payload.DeliveryId, payload.OrderId, payload.SettledCents)` with up to **2 total attempts** on `DbUnavailable` (without holding `dedup_lock`).
   - If `RecordSettlementAsync` fails with `DbUnavailable` after 2 attempts:
     - Compensate by releasing the dedup claim via `await deps.ReleaseClaimAsync(payload.DeliveryId)` (under `dedup_lock` released in `finally`, retrying up to **2 total attempts** on `DbUnavailable`).
     - If `ReleaseClaimAsync` still fails with `DbUnavailable`, propagate `WebhookError.DbUnavailable`.
     - Otherwise reject the webhook via `await deps.RejectAsync()` (propagating `ClientDisconnected`) and return `WebhookError.RejectedWebhook`.
4. **Acknowledge Webhook (Zero Silent Drops):**
   - After `RecordSettlementAsync` succeeds, call `await deps.AckAsync()` (propagating `ClientDisconnected`) and return `WebhookError.None`.
5. **Concurrency Safety:** Concurrent duplicate webhook deliveries for the same `OrderId` / `DeliveryId` must produce at most one settlement ledger write (`at_most_one_settlement`) and never silently drop a delivery (`NoSilentDrop`).
