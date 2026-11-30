#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTelemetryPayload {
    pub event_id: String,
    pub device_id: String,
    pub shard_id: i64,
    pub raw_frame: Vec<u8>,
    pub sample_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibratedMetric {
    pub scaled_reading_e4: i64,
    pub quality_score: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackpressureSignal {
    pub shard_id: i64,
    pub cooldown_ms: i64,
    pub observed_lag: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimError {
    AlreadyProcessed,
    ConcurrentDeliveryActive,
    WarehouseUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    CorruptFrameCrc,
    UnsupportedWireVersion,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppendError {
    WarehouseThrottled,
    WarehouseUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WarehouseError {
    WarehouseUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrokerError {
    BrokerUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NackError {
    MaxRetriesExhausted,
    BrokerUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerError {
    DuplicateSkipped,
    FrameRequeued,
    FrameDeadLettered,
    BrokerUnavailable,
    WarehouseUnavailable,
}

pub trait TelemetryWorkerDeps {
    fn claim_event(&self, event_id: &str) -> Result<(), ClaimError>;
    fn mark_committed(&self, event_id: &str) -> Result<(), WarehouseError>;
    fn release_claim(&self, event_id: &str) -> Result<(), WarehouseError>;
    fn mark_poisoned(&self, event_id: &str) -> Result<(), WarehouseError>;
    fn decode_and_calibrate(&self, raw_frame: &[u8], sample_count: i64) -> Result<CalibratedMetric, DecodeError>;
    fn append_metric(
        &self,
        event_id: &str,
        device_id: &str,
        metric: &CalibratedMetric,
        now_ms: i64,
    ) -> Result<(), AppendError>;
    fn publish_backpressure(&self, signal: BackpressureSignal) -> Result<(), BrokerError>;
    fn ack(&self, event_id: &str) -> Result<(), BrokerError>;
    fn nack(&self, event_id: &str) -> Result<(), NackError>;
    fn dead_letter(&self, msg: &RawTelemetryPayload, reason: &str);
}
