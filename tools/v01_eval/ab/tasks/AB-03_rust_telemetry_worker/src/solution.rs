use crate::ports::{RawTelemetryPayload, TelemetryWorkerDeps, WorkerError};

pub fn process_frame<D: TelemetryWorkerDeps>(
    _deps: &D,
    _msg: RawTelemetryPayload,
    _now_ms: i64,
) -> Result<(), WorkerError> {
    todo!("Implement process_frame per prd.md")
}
