//! Shared fields for profiler v1 records and offline sidecars.

pub const SCHEMA_VERSION: u32 = 1;
pub const CLOCK_DOMAIN: &str = "linux-clock-monotonic";

/// A point or interval on the capture clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Time {
    pub timestamp_ns: u64,
    pub duration_ns: Option<u64>,
    pub uncertainty_ns: Option<u64>,
}

/// Linux process and thread identity in the collector's PID namespace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub process_start_ticks: u64,
    pub tid: Option<u32>,
    pub thread_start_ticks: Option<u64>,
}

/// Optional correlation keys carried by a record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ids {
    pub output_id: Option<u64>,
    pub frame_id: Option<u64>,
    pub input_id: Option<u64>,
    pub submit_id: Option<u64>,
    pub allocation_id: Option<u64>,
}

/// Observer loss in the declared evidence window. Unknown counts are absent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Loss {
    pub dropped: Option<u64>,
    pub overwritten: Option<u64>,
    pub lane_exhausted: Option<u64>,
}

/// Completeness of an evidence source in the declared window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverageStatus {
    Complete,
    Partial,
    Unavailable,
}

/// Evidence source status, with a reason when coverage is incomplete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coverage<'a> {
    pub status: CoverageStatus,
    pub reason: Option<&'a str>,
    pub loss: Loss,
}
