//! Profiler memory gauges of the KMS dumb buffers.
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Bytes of mapped KMS dumb buffers alive in this process (profiler memory gauge).
pub(crate) static DUMB_BYTES: AtomicUsize = AtomicUsize::new(0);

/// Bytes of the dumb buffers painted at least once. A driver backs a dumb buffer with
/// pages when it is first written or scanned out, so buffers that only stand by for a
/// lost or refused GPU frame count in `DUMB_BYTES` but not here.
pub(crate) static DUMB_PAINTED_BYTES: AtomicUsize = AtomicUsize::new(0);

/// Counts one dumb buffer's size in `DUMB_BYTES` while it lives, and in
/// `DUMB_PAINTED_BYTES` from its first paint.
pub(super) struct DumbGauge {
    bytes: usize,
    painted: bool,
}

impl DumbGauge {
    pub(super) fn new(bytes: u64) -> Self {
        let bytes = bytes as usize;
        DUMB_BYTES.fetch_add(bytes, Relaxed);

        Self {
            bytes,
            painted: false,
        }
    }

    pub(super) fn painted(&mut self) {
        if !std::mem::replace(&mut self.painted, true) {
            DUMB_PAINTED_BYTES.fetch_add(self.bytes, Relaxed);
        }
    }
}

impl Drop for DumbGauge {
    fn drop(&mut self) {
        DUMB_BYTES.fetch_sub(self.bytes, Relaxed);

        if self.painted {
            DUMB_PAINTED_BYTES.fetch_sub(self.bytes, Relaxed);
        }
    }
}
