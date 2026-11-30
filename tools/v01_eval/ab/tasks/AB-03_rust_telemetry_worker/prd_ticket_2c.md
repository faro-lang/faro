# Engineering Ticket: `process_frame` (Telemetry Enrichment Worker)

Implement `process_frame<D: TelemetryWorkerDeps>(deps: &D, msg: RawTelemetryPayload, now_ms: i64) -> Result<(), WorkerError>` in `src/solution.rs`.

## Business Requirements
- Consume incoming raw telemetry frames from an at-least-once message bus (`RawTelemetryPayload`), decode and calibrate them via `decode_and_calibrate`, and append normalized metrics to the analytical warehouse (`append_metric`).
- Public schema bounds: `msg.sample_count` must be in `1..=1000`, `msg.shard_id` must be in `0..=63`, and calibrated `metric.quality_score` must be in `0..=100` (out-of-range frames must not be written to the warehouse).
- Deduplicate redelivered or concurrent frames via `dedup_ledger` (`claim_event`, `mark_committed`, `release_claim`, `mark_poisoned`) so each `event_id` is written to the append-only warehouse at most once.
- Handle invalid/corrupt frames, warehouse throttling, transient storage errors, and broker acknowledgment/requeue/DLQ (`ack`, `nack`, `dead_letter`, `publish_backpressure`) safely without silently dropping messages.
- Use the provided `TelemetryWorkerDeps` trait methods and `WorkerError` variants.
