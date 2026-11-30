# Engineering Ticket: `HandleWebhookAsync` (PSP Settlement Webhook Consumer)

Implement `SettlementWorker.HandleWebhookAsync(ISettlementWebhookDeps deps, SettlementPayload payload)` in `Solution.cs`.

## Business Requirements
- Process incoming PSP settlement webhooks: verify the webhook signature (`VerifySignatureAsync`), deduplicate deliveries via `ClaimDeliveryAsync`, record the settlement entry in the append-only ledger (`RecordSettlementAsync`), and acknowledge or reject the webhook delivery (`AckAsync` / `RejectAsync`).
- Protect against invalid payloads, invalid or expired signatures, duplicate or concurrent webhook redeliveries, and transient database errors (`ReleaseClaimAsync`) so settlements are recorded at most once and deliveries are never silently dropped.
- Use the provided `ISettlementWebhookDeps` interface and `WebhookError` enum.
