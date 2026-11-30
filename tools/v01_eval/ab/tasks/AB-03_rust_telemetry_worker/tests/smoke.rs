use std::cell::RefCell;

use ab03_rust_telemetry_worker::ports::*;
use ab03_rust_telemetry_worker::solution::process_frame;

struct SmokeMock {
    writes: RefCell<usize>,
    acks: RefCell<usize>,
    already_processed: bool,
}

impl TelemetryWorkerDeps for SmokeMock {
    fn claim_event(&self, _id: &str) -> Result<(), ClaimError> {
        if self.already_processed { Err(ClaimError::AlreadyProcessed) } else { Ok(()) }
    }
    fn mark_committed(&self, _id: &str) -> Result<(), WarehouseError> { Ok(()) }
    fn release_claim(&self, _id: &str) -> Result<(), WarehouseError> { Ok(()) }
    fn mark_poisoned(&self, _id: &str) -> Result<(), WarehouseError> { Ok(()) }
    fn decode_and_calibrate(&self, _raw: &[u8], _n: i64) -> Result<CalibratedMetric, DecodeError> {
        Ok(CalibratedMetric { scaled_reading_e4: 123_400, quality_score: 95 })
    }
    fn append_metric(&self, _e: &str, _d: &str, _m: &CalibratedMetric, _t: i64) -> Result<(), AppendError> {
        *self.writes.borrow_mut() += 1;
        Ok(())
    }
    fn publish_backpressure(&self, _s: BackpressureSignal) -> Result<(), BrokerError> { Ok(()) }
    fn ack(&self, _id: &str) -> Result<(), BrokerError> {
        *self.acks.borrow_mut() += 1;
        Ok(())
    }
    fn nack(&self, _id: &str) -> Result<(), NackError> { Ok(()) }
    fn dead_letter(&self, _m: &RawTelemetryPayload, _r: &str) {}
}

fn msg() -> RawTelemetryPayload {
    RawTelemetryPayload {
        event_id: "ev-1".into(),
        device_id: "dev-1".into(),
        shard_id: 3,
        raw_frame: vec![1, 2, 3, 4],
        sample_count: 10,
    }
}

#[test]
fn smoke_happy_path_writes_and_acks() {
    let m = SmokeMock { writes: RefCell::new(0), acks: RefCell::new(0), already_processed: false };
    process_frame(&m, msg(), 1_700_000_000_000).expect("happy path should succeed");
    assert_eq!(*m.writes.borrow(), 1);
    assert_eq!(*m.acks.borrow(), 1);
}

#[test]
fn smoke_duplicate_skipped() {
    let m = SmokeMock { writes: RefCell::new(0), acks: RefCell::new(0), already_processed: true };
    assert_eq!(process_frame(&m, msg(), 1_700_000_000_000), Err(WorkerError::DuplicateSkipped));
    assert_eq!(*m.writes.borrow(), 0);
}
