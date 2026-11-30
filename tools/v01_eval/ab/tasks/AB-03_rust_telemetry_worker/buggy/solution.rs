use crate::ports::*;

/// Naive baseline: passes smoke tests, but skips payload bounds checks, skips ack on duplicate,
/// silently returns FrameRequeued on MaxRetriesExhausted, and skips backpressure/poison DLQ.
pub fn process_frame<D: TelemetryWorkerDeps>(
    deps: &D,
    msg: RawTelemetryPayload,
    now_ms: i64,
) -> Result<(), WorkerError> {
    match deps.claim_event(&msg.event_id) {
        Ok(()) => {}
        Err(ClaimError::AlreadyProcessed | ClaimError::ConcurrentDeliveryActive) => {
            // Bug 1 (obligation_leak): forgets to ack AlreadyProcessed
            return Err(WorkerError::DuplicateSkipped);
        }
        Err(ClaimError::WarehouseUnavailable) => return Err(WorkerError::WarehouseUnavailable),
    }
    // Bug 2 (range): no bounds checks on sample_count, shard_id, or quality_score
    let metric = deps
        .decode_and_calibrate(&msg.raw_frame, msg.sample_count)
        .map_err(|_| WorkerError::FrameDeadLettered)?; // Bug 3: never calls mark_poisoned/dead_letter
    if deps.append_metric(&msg.event_id, &msg.device_id, &metric, now_ms).is_err() {
        let _ = deps.release_claim(&msg.event_id);
        let _ = deps.nack(&msg.event_id); // Bug 4: ignores MaxRetriesExhausted + skips backpressure
        return Err(WorkerError::FrameRequeued);
    }
    let _ = deps.mark_committed(&msg.event_id);
    deps.ack(&msg.event_id).map_err(|_| WorkerError::BrokerUnavailable)?;
    Ok(())
}
