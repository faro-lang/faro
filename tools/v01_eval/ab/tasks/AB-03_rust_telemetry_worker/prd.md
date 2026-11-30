# Engineering Specification: `process_frame` (Idempotent Telemetry Enrichment Worker)

Implement `process_frame<D: TelemetryWorkerDeps>(deps: &D, msg: RawTelemetryPayload, now_ms: i64) -> Result<(), WorkerError>` in `src/solution.rs`.

## Functional Workflow
1. **Payload Bounds Validation & Deduplication Claim:**
   - Valid frames satisfy `1 <= msg.sample_count <= 1000`, `0 <= msg.shard_id <= 63`, and `1 <= msg.raw_frame.len() <= 65_536`. If a frame violates these bounds, treat it as a poison frame (mark poisoned + send to DLQ and return `Err(WorkerError::FrameDeadLettered)` — never silently drop the delivery and never write corrupt data to the warehouse!).
   - Claim the event in the deduplication ledger via `deps.claim_event(&msg.event_id)` **before** writing to the append-only warehouse:
     - On `AlreadyProcessed`: acknowledge the duplicate delivery via `deps.ack(&msg.event_id)` (propagating `BrokerUnavailable` if ack fails) and return `Err(WorkerError::DuplicateSkipped)`.
     - On `ConcurrentDeliveryActive`: another worker currently holds the claim; do NOT write to the warehouse and return `Err(WorkerError::DuplicateSkipped)`.
     - On `WarehouseUnavailable`: requeue the delivery via `nack` (handling `MaxRetriesExhausted` -> poison + DLQ as specified below).
2. **Decode & Calibrate:**
   - Call `deps.decode_and_calibrate(&msg.raw_frame, msg.sample_count)`.
   - On `CorruptFrameCrc` or `UnsupportedWireVersion` (or if returned `quality_score` is outside `0..=100`): run the **poison-frame path** (`mark_poisoned` + `dead_letter`).
3. **Append Metric to Warehouse:**
   - Call `deps.append_metric(&msg.event_id, &msg.device_id, &metric, now_ms)` with up to **2 total attempts** on `WarehouseUnavailable`.
   - On `WarehouseThrottled`: emit inline backpressure via `deps.publish_backpressure(BackpressureSignal { shard_id: msg.shard_id, cooldown_ms: 5000, observed_lag: 1000 })` (ignoring `BrokerUnavailable` on the signal), then run the **release-and-nack** path.
   - On exhausted `WarehouseUnavailable`: run the **release-and-nack** path.
4. **Mark Committed & Acknowledge Bus:**
   - Call `deps.mark_committed(&msg.event_id)` with up to **2 total attempts** on `WarehouseUnavailable`.
   - If `mark_committed` succeeds: call `deps.ack(&msg.event_id)` (propagating `BrokerUnavailable`) and return `Ok(())`.
   - If `mark_committed` exhausts `WarehouseUnavailable` (the metric was already written!): still acknowledge the message via `deps.ack(&msg.event_id)` returning `Ok(())`; if that `ack` fails with `BrokerUnavailable`, send to DLQ (`dead_letter`) so the delivery obligation is never silently dropped!

## Zero-Silent-Drop Compensation Paths
- **Poison Path (`mark_poisoned` + `dead_letter`):**
  - Call `deps.mark_poisoned(&msg.event_id)` with up to **2 total attempts** on `WarehouseUnavailable` (proceed to DLQ even if `mark_poisoned` remains unavailable).
  - Call `deps.dead_letter(&msg, "poison_frame_or_max_attempts_exhausted")` and return `Err(WorkerError::FrameDeadLettered)`.
- **Release-and-Nack Path:**
  - Call `deps.release_claim(&msg.event_id)` with up to **2 total attempts** on `WarehouseUnavailable`. If `release_claim` exhausts `WarehouseUnavailable`, route straight to `dead_letter` and return `Err(WorkerError::FrameDeadLettered)`.
  - Otherwise call `deps.nack(&msg.event_id)`:
    - `Ok(())` -> return `Err(WorkerError::FrameRequeued)`.
    - `Err(NackError::MaxRetriesExhausted)` -> MUST route to the **Poison Path** (`mark_poisoned` + `dead_letter` -> `Err(WorkerError::FrameDeadLettered)`). Never silently requeue or drop!
    - `Err(NackError::BrokerUnavailable)` -> return `Err(WorkerError::BrokerUnavailable)`.
