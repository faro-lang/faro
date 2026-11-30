use crate::ports::*;

pub fn process_frame<D: TelemetryWorkerDeps>(
    deps: &D,
    msg: RawTelemetryPayload,
    now_ms: i64,
) -> Result<(), WorkerError> {
    // Validate declared payload bounds before decoding or writing
    if !(1..=1000).contains(&msg.sample_count)
        || !(0..=63).contains(&msg.shard_id)
        || msg.raw_frame.is_empty()
        || msg.raw_frame.len() > 65_536
    {
        return poison_and_dlq(deps, &msg);
    }

    match deps.claim_event(&msg.event_id) {
        Ok(()) => {}
        Err(ClaimError::AlreadyProcessed) => {
            deps.ack(&msg.event_id).map_err(|BrokerError::BrokerUnavailable| WorkerError::BrokerUnavailable)?;
            return Err(WorkerError::DuplicateSkipped);
        }
        Err(ClaimError::ConcurrentDeliveryActive) => {
            return Err(WorkerError::DuplicateSkipped);
        }
        Err(ClaimError::WarehouseUnavailable) => {
            return nack_or_poison(deps, &msg);
        }
    }

    let metric = match deps.decode_and_calibrate(&msg.raw_frame, msg.sample_count) {
        Ok(m) if (0..=100).contains(&m.quality_score) => m,
        Ok(_) | Err(DecodeError::CorruptFrameCrc | DecodeError::UnsupportedWireVersion) => {
            return poison_and_dlq(deps, &msg);
        }
    };

    let mut appended = false;
    for attempt in 0..2 {
        match deps.append_metric(&msg.event_id, &msg.device_id, &metric, now_ms) {
            Ok(()) => {
                appended = true;
                break;
            }
            Err(AppendError::WarehouseThrottled) => {
                let _ = deps.publish_backpressure(BackpressureSignal {
                    shard_id: msg.shard_id,
                    cooldown_ms: 5000,
                    observed_lag: 1000,
                });
                return release_and_nack(deps, &msg);
            }
            Err(AppendError::WarehouseUnavailable) if attempt == 0 => continue,
            Err(AppendError::WarehouseUnavailable) => break,
        }
    }
    if !appended {
        return release_and_nack(deps, &msg);
    }

    let mut committed = false;
    for attempt in 0..2 {
        match deps.mark_committed(&msg.event_id) {
            Ok(()) => {
                committed = true;
                break;
            }
            Err(WarehouseError::WarehouseUnavailable) if attempt == 0 => continue,
            Err(WarehouseError::WarehouseUnavailable) => break,
        }
    }

    if committed {
        deps.ack(&msg.event_id).map_err(|BrokerError::BrokerUnavailable| WorkerError::BrokerUnavailable)?;
        Ok(())
    } else {
        match deps.ack(&msg.event_id) {
            Ok(()) => Ok(()),
            Err(BrokerError::BrokerUnavailable) => {
                deps.dead_letter(&msg, "poison_frame_or_max_attempts_exhausted");
                Err(WorkerError::FrameDeadLettered)
            }
        }
    }
}

fn poison_and_dlq<D: TelemetryWorkerDeps>(deps: &D, msg: &RawTelemetryPayload) -> Result<(), WorkerError> {
    for attempt in 0..2 {
        if deps.mark_poisoned(&msg.event_id).is_ok() || attempt == 1 {
            break;
        }
    }
    deps.dead_letter(msg, "poison_frame_or_max_attempts_exhausted");
    Err(WorkerError::FrameDeadLettered)
}

fn release_and_nack<D: TelemetryWorkerDeps>(deps: &D, msg: &RawTelemetryPayload) -> Result<(), WorkerError> {
    let mut released = false;
    for attempt in 0..2 {
        if deps.release_claim(&msg.event_id).is_ok() {
            released = true;
            break;
        }
        if attempt == 1 {
            break;
        }
    }
    if !released {
        deps.dead_letter(msg, "poison_frame_or_max_attempts_exhausted");
        return Err(WorkerError::FrameDeadLettered);
    }
    nack_or_poison(deps, msg)
}

fn nack_or_poison<D: TelemetryWorkerDeps>(deps: &D, msg: &RawTelemetryPayload) -> Result<(), WorkerError> {
    match deps.nack(&msg.event_id) {
        Ok(()) => Err(WorkerError::FrameRequeued),
        Err(NackError::MaxRetriesExhausted) => poison_and_dlq(deps, msg),
        Err(NackError::BrokerUnavailable) => Err(WorkerError::BrokerUnavailable),
    }
}
