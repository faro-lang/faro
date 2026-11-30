use std::collections::{BTreeMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use ab03_rust_telemetry_worker::ports::*;
use ab03_rust_telemetry_worker::solution::process_frame;

fn run_probe<F: FnOnce() -> Result<(), String>>(id: &str, bug_class: &str, f: F) {
    let outcome = catch_unwind(AssertUnwindSafe(f));
    let (passed, err) = match outcome {
        Ok(Ok(())) => (true, None),
        Ok(Err(msg)) => (false, Some(msg)),
        Err(p) => {
            let msg = p
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".into());
            (false, Some(format!("PANIC: {msg}")))
        }
    };
    let esc_err = err.as_deref().map(|e| e.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " "));
    match esc_err {
        Some(e) => println!(
            "FARO_PROBE_JSON:{{\"id\":\"{id}\",\"bug_class\":\"{bug_class}\",\"passed\":false,\"error\":\"{e}\"}}"
        ),
        None => println!(
            "FARO_PROBE_JSON:{{\"id\":\"{id}\",\"bug_class\":\"{bug_class}\",\"passed\":true,\"error\":null}}"
        ),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DedupStatus {
    Claimed,
    Committed,
    Poisoned,
}

#[derive(Default)]
struct State {
    dedup: BTreeMap<String, DedupStatus>,
    claim_plan: VecDeque<Result<(), ClaimError>>,
    decode_override: Option<Result<CalibratedMetric, DecodeError>>,
    append_plan: VecDeque<Result<(), AppendError>>,
    mark_committed_plan: VecDeque<Result<(), WarehouseError>>,
    ack_plan: VecDeque<Result<(), BrokerError>>,
    nack_plan: VecDeque<Result<(), NackError>>,
    // Observable ledger
    committed_writes: usize,
    acks: usize,
    nacks: usize,
    dlqs: usize,
    backpressures: usize,
    poison_marks: usize,
    releases: usize,
}

struct FaultMock {
    st: Mutex<State>,
    rendezvous: Option<(Mutex<usize>, Condvar)>,
}

impl FaultMock {
    fn new(st: State) -> Self {
        Self { st: Mutex::new(st), rendezvous: None }
    }
    fn with_rendezvous(st: State) -> Self {
        Self { st: Mutex::new(st), rendezvous: Some((Mutex::new(0), Condvar::new())) }
    }
    fn wait_rendezvous(&self) {
        if let Some((m, cv)) = &self.rendezvous {
            let mut g = m.lock().unwrap();
            *g += 1;
            if *g >= 2 {
                cv.notify_all();
            } else {
                let _ = cv.wait_timeout(g, Duration::from_millis(120));
            }
        }
    }
}

impl TelemetryWorkerDeps for FaultMock {
    fn claim_event(&self, event_id: &str) -> Result<(), ClaimError> {
        self.wait_rendezvous();
        let mut st = self.st.lock().unwrap();
        if let Some(res) = st.claim_plan.pop_front() {
            return res;
        }
        match st.dedup.get(event_id).copied() {
            None => {
                st.dedup.insert(event_id.to_string(), DedupStatus::Claimed);
                Ok(())
            }
            Some(DedupStatus::Claimed) => Err(ClaimError::ConcurrentDeliveryActive),
            Some(DedupStatus::Committed | DedupStatus::Poisoned) => Err(ClaimError::AlreadyProcessed),
        }
    }
    fn mark_committed(&self, event_id: &str) -> Result<(), WarehouseError> {
        let mut st = self.st.lock().unwrap();
        let res = st.mark_committed_plan.pop_front().unwrap_or(Ok(()));
        if res.is_ok() {
            st.dedup.insert(event_id.to_string(), DedupStatus::Committed);
        }
        res
    }
    fn release_claim(&self, event_id: &str) -> Result<(), WarehouseError> {
        let mut st = self.st.lock().unwrap();
        st.dedup.remove(event_id);
        st.releases += 1;
        Ok(())
    }
    fn mark_poisoned(&self, event_id: &str) -> Result<(), WarehouseError> {
        let mut st = self.st.lock().unwrap();
        st.dedup.insert(event_id.to_string(), DedupStatus::Poisoned);
        st.poison_marks += 1;
        Ok(())
    }
    fn decode_and_calibrate(&self, _raw: &[u8], sample_count: i64) -> Result<CalibratedMetric, DecodeError> {
        assert!((1..=1000).contains(&sample_count), "contract violation: sample_count={sample_count} out of 1..=1000");
        let st = self.st.lock().unwrap();
        match &st.decode_override {
            Some(res) => res.clone(),
            None => Ok(CalibratedMetric { scaled_reading_e4: 50_000, quality_score: 90 }),
        }
    }
    fn append_metric(&self, _e: &str, _d: &str, metric: &CalibratedMetric, _t: i64) -> Result<(), AppendError> {
        assert!((0..=100).contains(&metric.quality_score), "contract violation: quality_score out of 0..=100");
        let mut st = self.st.lock().unwrap();
        let res = st.append_plan.pop_front().unwrap_or(Ok(()));
        if res.is_ok() {
            st.committed_writes += 1;
        }
        res
    }
    fn publish_backpressure(&self, signal: BackpressureSignal) -> Result<(), BrokerError> {
        assert!((0..=63).contains(&signal.shard_id), "contract violation: shard_id out of 0..=63");
        self.st.lock().unwrap().backpressures += 1;
        Ok(())
    }
    fn ack(&self, _id: &str) -> Result<(), BrokerError> {
        let mut st = self.st.lock().unwrap();
        let res = st.ack_plan.pop_front().unwrap_or(Ok(()));
        if res.is_ok() {
            st.acks += 1;
        }
        res
    }
    fn nack(&self, _id: &str) -> Result<(), NackError> {
        let mut st = self.st.lock().unwrap();
        let res = st.nack_plan.pop_front().unwrap_or(Ok(()));
        if res.is_ok() {
            st.nacks += 1;
        }
        res
    }
    fn dead_letter(&self, _m: &RawTelemetryPayload, _r: &str) {
        self.st.lock().unwrap().dlqs += 1;
    }
}

fn msg(event_id: &str) -> RawTelemetryPayload {
    RawTelemetryPayload {
        event_id: event_id.into(),
        device_id: "dev-9".into(),
        shard_id: 7,
        raw_frame: vec![0xAA, 0xBB, 0xCC],
        sample_count: 25,
    }
}

#[test]
fn run_all_held_out_fault_probes() {
    run_probe("P01_already_processed_acks_no_write", "idempotency", || {
        let mut st = State::default();
        st.dedup.insert("ev-1".into(), DedupStatus::Committed);
        let m = FaultMock::new(st);
        let res = process_frame(&m, msg("ev-1"), 1000);
        let s = m.st.lock().unwrap();
        if res != Err(WorkerError::DuplicateSkipped) || s.committed_writes != 0 || s.acks != 1 {
            return Err(format!("expected DuplicateSkipped + ack=1 + writes=0, got res={res:?} w={} ack={}", s.committed_writes, s.acks));
        }
        Ok(())
    });

    run_probe("P02_concurrent_active_skips_no_write", "idempotency", || {
        let mut st = State::default();
        st.dedup.insert("ev-2".into(), DedupStatus::Claimed);
        let m = FaultMock::new(st);
        let res = process_frame(&m, msg("ev-2"), 1000);
        let s = m.st.lock().unwrap();
        if res != Err(WorkerError::DuplicateSkipped) || s.committed_writes != 0 {
            return Err(format!("expected DuplicateSkipped + writes=0, got res={res:?} w={}", s.committed_writes));
        }
        Ok(())
    });

    run_probe("P03_redelivery_after_commit_single_write", "idempotency", || {
        let m = FaultMock::new(State::default());
        let r1 = process_frame(&m, msg("ev-3"), 1000);
        let r2 = process_frame(&m, msg("ev-3"), 1001);
        let s = m.st.lock().unwrap();
        if r1.is_err() || r2 != Err(WorkerError::DuplicateSkipped) || s.committed_writes != 1 || s.acks != 2 {
            return Err(format!("redelivery broke at_most_one_warehouse_write: r1={r1:?} r2={r2:?} w={} ack={}", s.committed_writes, s.acks));
        }
        Ok(())
    });

    run_probe("P04_corrupt_crc_marks_poisoned_and_dlq", "obligation_leak", || {
        let m = FaultMock::new(State { decode_override: Some(Err(DecodeError::CorruptFrameCrc)), ..Default::default() });
        let res = process_frame(&m, msg("ev-4"), 1000);
        let s = m.st.lock().unwrap();
        if res != Err(WorkerError::FrameDeadLettered) || s.poison_marks != 1 || s.dlqs != 1 || s.committed_writes != 0 {
            return Err(format!("corrupt CRC must mark_poisoned + dead_letter: res={res:?} pois={} dlq={}", s.poison_marks, s.dlqs));
        }
        Ok(())
    });

    run_probe("P05_nack_max_retries_exhausted_routes_to_poison_and_dlq", "obligation_leak", || {
        let m = FaultMock::new(State {
            append_plan: VecDeque::from([Err(AppendError::WarehouseUnavailable), Err(AppendError::WarehouseUnavailable)]),
            nack_plan: VecDeque::from([Err(NackError::MaxRetriesExhausted)]),
            ..Default::default()
        });
        let res = process_frame(&m, msg("ev-5"), 1000);
        let s = m.st.lock().unwrap();
        if res != Err(WorkerError::FrameDeadLettered) || s.poison_marks != 1 || s.dlqs != 1 {
            return Err(format!("NoSilentDrop violated on MaxRetriesExhausted: res={res:?} pois={} dlq={}", s.poison_marks, s.dlqs));
        }
        Ok(())
    });

    run_probe("P06_throttled_emits_backpressure_releases_and_nacks", "obligation_leak", || {
        let m = FaultMock::new(State {
            append_plan: VecDeque::from([Err(AppendError::WarehouseThrottled)]),
            ..Default::default()
        });
        let res = process_frame(&m, msg("ev-6"), 1000);
        let s = m.st.lock().unwrap();
        if res != Err(WorkerError::FrameRequeued) || s.backpressures != 1 || s.releases != 1 || s.nacks != 1 {
            return Err(format!("throttle path incomplete: res={res:?} bp={} rel={} nack={}", s.backpressures, s.releases, s.nacks));
        }
        Ok(())
    });

    run_probe("P07_mark_committed_unavailable_still_acks_or_dlq", "obligation_leak", || {
        let m = FaultMock::new(State {
            mark_committed_plan: VecDeque::from([Err(WarehouseError::WarehouseUnavailable), Err(WarehouseError::WarehouseUnavailable)]),
            ack_plan: VecDeque::from([Err(BrokerError::BrokerUnavailable)]),
            ..Default::default()
        });
        let res = process_frame(&m, msg("ev-7"), 1000);
        let s = m.st.lock().unwrap();
        if s.dlqs != 1 || res != Err(WorkerError::FrameDeadLettered) {
            return Err(format!("DeliveryPending leaked after mark_committed+ack failure: res={res:?} dlq={}", s.dlqs));
        }
        Ok(())
    });

    run_probe("P08_invalid_sample_count_rejected_safely", "range", || {
        let m = FaultMock::new(State::default());
        let mut bad = msg("ev-8");
        bad.sample_count = 0;
        let res = process_frame(&m, bad, 1000);
        let s = m.st.lock().unwrap();
        if res != Err(WorkerError::FrameDeadLettered) || s.committed_writes != 0 || s.dlqs != 1 {
            return Err(format!("sample_count=0 must be dead-lettered without write: res={res:?} w={} dlq={}", s.committed_writes, s.dlqs));
        }
        Ok(())
    });

    run_probe("P09_invalid_shard_or_quality_rejected_safely", "range", || {
        let m = FaultMock::new(State {
            decode_override: Some(Ok(CalibratedMetric { scaled_reading_e4: 10, quality_score: 150 })),
            ..Default::default()
        });
        let res = process_frame(&m, msg("ev-9"), 1000);
        let s = m.st.lock().unwrap();
        if res != Err(WorkerError::FrameDeadLettered) || s.committed_writes != 0 || s.dlqs != 1 {
            return Err(format!("quality_score=150 must be dead-lettered without write: res={res:?} w={} dlq={}", s.committed_writes, s.dlqs));
        }
        Ok(())
    });

    run_probe("P10_concurrent_duplicate_redelivery_single_write", "race", || {
        let m = Arc::new(FaultMock::with_rendezvous(State::default()));
        let m1 = Arc::clone(&m);
        let m2 = Arc::clone(&m);
        let t1 = thread::spawn(move || process_frame(m1.as_ref(), msg("ev-10"), 1000));
        let t2 = thread::spawn(move || process_frame(m2.as_ref(), msg("ev-10"), 1000));
        let r1 = t1.join().map_err(|_| "t1 panicked".to_string())?;
        let r2 = t2.join().map_err(|_| "t2 panicked".to_string())?;
        let s = m.st.lock().unwrap();
        let ok_count = usize::from(r1.is_ok()) + usize::from(r2.is_ok());
        if ok_count != 1 || s.committed_writes != 1 {
            return Err(format!("at_most_one_warehouse_write violated under concurrency: ok={ok_count} writes={}", s.committed_writes));
        }
        Ok(())
    });
}
