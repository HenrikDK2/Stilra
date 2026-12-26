//! Stopped recording snapshot with gated heap release outside the control lock.
use super::{MIB, Sample};
use std::sync::Arc;

#[cfg(test)]
use std::cell::Cell;

#[cfg(test)]
thread_local! {
    static TRIM_EVENTS: Cell<(usize, Option<bool>)> = const { Cell::new((0, None)) };
    static CONTROL_HELD: Cell<bool> = const { Cell::new(false) };
}

#[cfg(test)]
pub(super) struct ControlHeldGuard(bool);

#[cfg(test)]
impl ControlHeldGuard {
    pub(super) fn enter() -> Self {
        let prev = CONTROL_HELD.replace(true);
        Self(prev)
    }
}

#[cfg(test)]
impl Drop for ControlHeldGuard {
    fn drop(&mut self) {
        CONTROL_HELD.set(self.0);
    }
}

/// A stopped recording. Repeated stops return the same recording until start.
///
/// ```text
/// stilra_trace::profile::start();
/// stilra_trace::instant!("ready");
/// assert_eq!(stilra_trace::profile::stop().samples()[0].name, "ready");
/// ```
#[derive(Clone, Default)]
pub struct Snapshot {
    // Keep the sorted allocation. Converting a Vec to Arc<[Sample]> copies every event.
    pub(super) samples: Arc<Box<[Sample]>>,
    pub(super) dropped: usize,
    pub(super) overwritten: usize,
    pub(super) started_ns: u64,
    pub(super) ended_ns: u64,
    pub(super) copy_ns: u64,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        // PERF: return large (>=1 MiB) snapshot sample buffers to the OS on last drop
        // so profiler dump spikes do not remain resident in glibc heap arenas.
        let bytes = self.samples.len().saturating_mul(size_of::<Sample>());
        if bytes >= MIB && Arc::strong_count(&self.samples) == 1 {
            self.samples = Arc::default();
            // opt-switch: owner=lead since=2026-12-16
            if stilra_sys::opt!("profile-dump-trim") {
                stilra_sys::opt_active!("profile-dump-trim");
                #[cfg(test)]
                TRIM_EVENTS.with(|cell| {
                    let (count, _) = cell.get();
                    cell.set((count + 1, Some(!CONTROL_HELD.get())));
                });
                stilra_sys::memory::release_unused_heap();
            }
        }
    }
}

impl Snapshot {
    /// Samples sorted by monotonic timestamp.
    pub fn samples(&self) -> &[Sample] {
        &self.samples
    }

    pub(super) fn since(mut self, cutoff: u64) -> Self {
        let first = self
            .samples
            .partition_point(|sample| sample.timestamp_ns < cutoff);
        // Share an unchanged recording. A trimmed one must not pin the discarded
        // prefix after the control thread starts another recording.
        if first != 0 {
            self.samples = Arc::new(self.samples[first..].into());
        }

        self.started_ns = self.started_ns.max(cutoff).min(self.ended_ns);
        self
    }

    /// Samples lost because all producer lanes were in use.
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// Older observations replaced by newer samples in the rolling buffer.
    pub fn overwritten(&self) -> usize {
        self.overwritten
    }

    pub(in crate::profile) fn window(&self) -> (u64, u64, u64) {
        (self.started_ns, self.ended_ns, self.copy_ns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::recorder::{CONTROL, begin, stop};
    use stilra_sys::opt::with_opt;

    fn make_snapshot(count: usize) -> Snapshot {
        let samples: Vec<Sample> = (0..count)
            .map(|id| Sample {
                name: "test",
                timestamp_ns: id as u64 + 1,
                duration_ns: None,
                args: [id as u64, 0, 0, 0],
                thread: 1,
                counter: false,
            })
            .collect();
        Snapshot {
            samples: Arc::new(samples.into_boxed_slice()),
            dropped: 0,
            overwritten: 0,
            started_ns: 1,
            ended_ns: count as u64 + 2,
            copy_ns: 0,
        }
    }

    fn reset_trim_events() {
        TRIM_EVENTS.set((0, None));
    }

    #[test]
    fn snapshot_drop_trims_only_large_last_ref_when_opt_enabled() {
        let large_count = (MIB / size_of::<Sample>()) + 16;

        // Opt disabled: never calls release_unused_heap even for last large ref.
        reset_trim_events();
        with_opt("profile-dump-trim", false, || {
            let snap = make_snapshot(large_count);
            drop(snap);
        });
        assert_eq!(TRIM_EVENTS.get(), (0, None));

        // Small snapshot (< 1 MiB): never trims even when opt is enabled.
        reset_trim_events();
        with_opt("profile-dump-trim", true, || {
            let snap = make_snapshot(8);
            drop(snap);
        });
        assert_eq!(TRIM_EVENTS.get(), (0, None));

        // Large snapshot with a clone alive: trims only when the final handle drops.
        reset_trim_events();
        with_opt("profile-dump-trim", true, || {
            let snap = make_snapshot(large_count);
            let weak = Arc::downgrade(&snap.samples);
            let cloned = snap.clone();
            drop(snap);
            assert_eq!(TRIM_EVENTS.get(), (0, None));
            assert!(weak.upgrade().is_some());
            drop(cloned);
            assert!(weak.upgrade().is_none());
        });
        assert_eq!(TRIM_EVENTS.get(), (1, Some(true)));
    }

    #[test]
    fn begin_and_stop_drop_replaced_large_snapshot_outside_control_lock() {
        let _guard = crate::profile::CPU_TEST_LOCK.lock().unwrap();
        let large_count = (MIB / size_of::<Sample>()) + 16;

        // Test begin() drops previous large snapshot after releasing CONTROL lock.
        reset_trim_events();
        with_opt("profile-dump-trim", true, || {
            {
                let mut control = CONTROL.lock().unwrap();
                control.snapshot = make_snapshot(large_count);
            }
            begin();
            let _ = stop();
        });
        assert_eq!(TRIM_EVENTS.get(), (1, Some(true)));

        // Test stop() drops previous large snapshot after releasing CONTROL lock.
        reset_trim_events();
        with_opt("profile-dump-trim", true, || {
            begin();
            {
                let mut control = CONTROL.lock().unwrap();
                control.snapshot = make_snapshot(large_count);
            }
            let _ = stop();
        });
        assert_eq!(TRIM_EVENTS.get(), (1, Some(true)));
    }
}
