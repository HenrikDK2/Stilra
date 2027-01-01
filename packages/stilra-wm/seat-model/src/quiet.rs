//! Whether objects may have died since the compositor last swept them. No `State`.

/// An idle poll rescans object liveness at least this often, in case a disconnect went unnoticed.
const SAFETY_SWEEP_NS: u64 = 1_000_000_000;

/// Whether objects may have died since the last sweep, and whether the latest
/// client dispatch handled only pure frame-callback requests and commits.
pub struct Cleanup {
    pub destroyed: bool,
    pub scan: QuietScan,
    pub callback_requests: usize,
    pub callbacks_only: bool,
}

impl Default for Cleanup {
    fn default() -> Self {
        Self {
            destroyed: true,
            scan: Default::default(),
            callback_requests: 0,
            callbacks_only: false,
        }
    }
}

/// Decides which empty polls rescan the `object_info` loops of `cleanup_resources`.
#[derive(Default)]
pub struct QuietScan {
    seen: u64,
    last: Option<u64>,
}

impl QuietScan {
    /// Whether an empty poll must scan: a disconnect since the last scan, or the safety sweep.
    #[inline]
    pub fn due(&mut self, now_ns: u64, disconnects: u64) -> bool {
        let due = self
            .last
            .is_none_or(|last| now_ns.saturating_sub(last) >= SAFETY_SWEEP_NS)
            || disconnects != self.seen;

        if due {
            self.seen = disconnects;
            self.last = Some(now_ns);
        }

        due
    }
}
