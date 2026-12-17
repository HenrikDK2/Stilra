//! A recording whose expensive half runs off the control thread.
use super::lane::Frozen;
use super::{
    CONTROL, Lane, PRODUCER, Producer, RINGS, Sample, Snapshot, UNREGISTERED_DROPS, enabled,
    visit_lanes, with_local,
};

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::Relaxed},
};
use stilra_sys::time::monotonic_ns;

/// A recording whose expensive half (copying the shared lanes and sorting) is still to run.
///
/// The calling (control) thread copies only the lanes it owns; [`Pending::finish`] runs on any
/// thread and yields exactly the [`Snapshot`] the direct calls would have returned.
pub struct Pending {
    state: PendingState,
    _reader: ReadsRings,
    dropped: usize,
    overwritten: usize,
}

enum PendingState {
    /// Recording was live: local lanes copied, shared lanes still to read.
    Live {
        samples: Vec<Sample>,
        /// Private-lane events moved out of the lanes at the dump, filtered on finish.
        frozen: Vec<Arc<Frozen>>,
        // Whole-lane copies are filtered on the dump thread. Intervals
        // backfilled after this prefix belong even outside the window.
        unfiltered: usize,
        started_ns: u64,
        ended_ns: u64,
        copy_ns: u64,
    },
    /// Recording had stopped: trim the stored snapshot to `cutoff` on finish.
    Stopped { snapshot: Snapshot, cutoff: u64 },
}

impl Pending {
    /// Samples lost because all producer lanes were in use.
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// Older observations replaced by newer samples in the rolling buffer.
    pub fn overwritten(&self) -> usize {
        self.overwritten
    }

    /// Add an interval of this thread's own work that ends now, so a capture contains the cost
    /// of taking it. Control thread only; ignored for a stopped recording.
    pub fn backfill_interval(&mut self, name: &'static str, start_ns: u64, args: [u64; 4]) {
        let PendingState::Live { samples, .. } = &mut self.state else {
            return;
        };

        let Some(thread) = PRODUCER.with(|slot| match slot.get() {
            Some(Producer::Local { thread, .. }) => Some(*thread),
            _ => None,
        }) else {
            return;
        };

        samples.push(Sample {
            name,
            timestamp_ns: start_ns,
            duration_ns: Some(monotonic_ns().saturating_sub(start_ns)),
            args,
            thread,
            counter: false,
        });
    }

    /// Copy the shared lanes, merge and sort. Safe to call off the control thread.
    pub fn finish(self) -> Snapshot {
        self.finish_with(true)
    }

    /// [`finish`](Self::finish) without decoding the segments a spilling recording wrote: the
    /// snapshot of a stopped capture would otherwise hold the whole window in memory until the
    /// next start. A dump taken before the stop already carries them.
    pub(super) fn finish_in_memory(self) -> Snapshot {
        self.finish_with(false)
    }

    fn finish_with(self, from_disk: bool) -> Snapshot {
        match self.state {
            PendingState::Stopped { snapshot, cutoff } => snapshot.since(cutoff),
            PendingState::Live {
                mut samples,
                frozen,
                unfiltered,
                started_ns,
                ended_ns,
                copy_ns,
            } => {
                let begun = monotonic_ns();
                let window = started_ns..ended_ns;
                samples
                    .extract_if(..unfiltered, |sample| {
                        !window.contains(&sample.timestamp_ns)
                    })
                    .for_each(drop);

                let shared = RINGS.get().into_iter().flatten();
                // Reserve the observed shared tail together. A producer may finish
                // an older span meanwhile, so each locked append still checks space.
                let kept = |at: u64| window.contains(&at);
                samples.reserve_exact(
                    shared
                        .clone()
                        .map(|ring| ring.samples.lock().unwrap().samples.count_where(kept))
                        .chain(frozen.iter().map(|chunk| chunk.count_where(kept)))
                        .sum(),
                );

                for chunk in &frozen {
                    chunk.append_window(&mut samples, &window);
                }

                for ring in shared {
                    let lane = ring.samples.lock().unwrap();
                    lane.samples.append_window(&mut samples, &window);
                }

                if from_disk {
                    super::session::append_to(&mut samples, &window);
                }
                sort_events(&mut samples);
                // A block sealed while the lanes were copied appears in both places.
                samples.dedup_by(|b, a| {
                    (a.timestamp_ns, a.thread, a.name, a.args, a.duration_ns)
                        == (b.timestamp_ns, b.thread, b.name, b.args, b.duration_ns)
                });

                // opt-switch: owner=lead since=2026-12-16
                if stilra_sys::opt!("profile-dump-trim") {
                    stilra_sys::opt_active!("profile-dump-trim");
                    // `into_boxed_slice` may move; free the slack the merge left behind.
                    samples.shrink_to_fit();
                    stilra_sys::memory::release_unused_heap();
                }

                Snapshot {
                    samples: std::sync::Arc::new(samples.into_boxed_slice()),
                    dropped: self.dropped,
                    overwritten: self.overwritten,
                    started_ns,
                    ended_ns,
                    copy_ns: copy_ns.saturating_add(monotonic_ns().saturating_sub(begun)),
                }
            }
        }
    }
}

/// Dumps that may still read the shared lanes; they must outlive a stop.
static READERS: AtomicUsize = AtomicUsize::new(0);

struct ReadsRings(bool);

impl ReadsRings {
    fn new() -> Self {
        READERS.fetch_add(1, Relaxed);
        Self(true)
    }
}

impl Drop for ReadsRings {
    fn drop(&mut self) {
        if self.0
            && READERS.fetch_sub(1, Relaxed) == 1
            && let Ok(_control) = CONTROL.try_lock()
            && !enabled()
        {
            release_rings();
        }
    }
}

/// After a stop with no dump pending the snapshot owns the samples: unmap the shared lanes.
pub(super) fn release_rings() {
    // opt-switch: owner=lead since=2026-12-16
    if stilra_sys::opt!("profile-lane-mmap") && READERS.load(Relaxed) == 0 {
        stilra_sys::opt_active!("profile-lane-mmap");
        for ring in RINGS.get().into_iter().flatten() {
            ring.samples.lock().unwrap().clear();
        }
    }

    if READERS.load(Relaxed) == 0 {
        super::session::capture::end();
    }
}

// Long ordered runs merge cheaply. Frequent backwards timestamps (nested
// spans) instead move entire 88-byte events repeatedly. In large captures
// sample four blocks for disorder and sort compact timestamp/index pairs
// above ~1.6% reversals. Both paths preserve input order at equal times.
fn sort_events(samples: &mut [Sample]) {
    let time = |sample: &Sample| sample.timestamp_ns;
    if samples.len() >= 16_384
        && samples
            .chunks_exact(samples.len() / 4)
            .flat_map(|chunk| chunk[..256].windows(2))
            .filter(|pair| time(&pair[1]) < time(&pair[0]))
            .take(16)
            .count()
            == 16
    {
        samples.sort_by_cached_key(time);
    } else {
        samples.sort_by_key(time);
    }
}

// Earlier pending dumps already copied the private lanes. Shared lanes must
// remain readable for their workers in finish().
fn take_private(lanes: &mut [Lane], window: std::ops::Range<u64>) -> Vec<Sample> {
    let mut samples = Vec::new();

    for lane in lanes {
        let mut events = lane.samples.take_vec();
        lane.drain_frozen(&mut events);
        if samples.is_empty() {
            samples = events;
        } else {
            samples.reserve_exact(events.len());
            samples.append(&mut events);
        }
    }

    samples.retain(|sample| window.contains(&sample.timestamp_ns));
    samples
}

pub(super) fn append_window(
    samples: &mut Vec<Sample>,
    source: &[Sample],
    window: &std::ops::Range<u64>,
) {
    let retained = source
        .iter()
        .filter(|sample| window.contains(&sample.timestamp_ns))
        .copied();
    // Filtering has no exact size hint. Reserve before extending so even a small
    // worker tail cannot double a nearly full, large private-lane copy.
    if source.len() > samples.capacity() - samples.len() {
        samples.reserve_exact(retained.clone().count());
    }
    samples.extend(retained);
}

fn copy_private(lanes: &[Lane], window: &std::ops::Range<u64>, defer_filter: bool) -> Vec<Sample> {
    let kept = |at: u64| defer_filter || window.contains(&at);

    // A cutoff just after recording began still copies almost the entire ring.
    // Bound that allocation too, and leave one slot for the dump's own interval.
    let count = lanes
        .iter()
        .map(|lane| lane.samples.count_where(kept))
        .sum::<usize>();
    let mut samples = Vec::with_capacity(count + 1);
    for lane in lanes {
        lane.samples.append_where(&mut samples, kept);
    }

    samples
}

pub(super) fn collect_local(started_ns: u64, defer_filter: bool) -> Pending {
    let ended_ns = monotonic_ns();
    let mut samples = Vec::new();
    let mut overwritten = 0usize;
    let mut unfiltered = 0;
    let mut frozen = Vec::new();

    with_local(|lanes| {
        if !enabled() {
            samples = take_private(&mut *lanes.borrow_mut(), started_ns..ended_ns);
            return;
        }

        let mut lanes = lanes.borrow_mut();
        // opt-switch: owner=lead since=2026-12-17
        if stilra_sys::opt!("profile-dump-freeze") {
            stilra_sys::opt_active!("profile-dump-freeze");
            // The lanes' events move into shared chunks the worker reads; nothing is copied here.
            lanes.iter_mut().for_each(|lane| _ = lane.freeze());
        }

        frozen = lanes
            .iter()
            .flat_map(|lane| lane.frozen.iter().cloned())
            .collect();
        samples = copy_private(&*lanes, &(started_ns..ended_ns), defer_filter);
        if defer_filter {
            unfiltered = samples.len();
        }
    });
    visit_lanes(|lane| overwritten = overwritten.saturating_add(lane.overwritten));

    Pending {
        _reader: ReadsRings::new(),
        state: PendingState::Live {
            samples,
            frozen,
            unfiltered,
            started_ns,
            ended_ns,
            copy_ns: monotonic_ns().saturating_sub(ended_ns),
        },
        dropped: UNREGISTERED_DROPS.load(Relaxed),
        overwritten,
    }
}

/// Like [`snapshot`], but only the control thread's own lanes are copied before returning.
pub fn snapshot_deferred() -> Pending {
    deferred(0)
}

/// Like [`snapshot_since`], but only the control thread's own lanes are copied before returning.
pub fn snapshot_since_deferred(cutoff: u64) -> Pending {
    deferred(cutoff)
}

fn deferred(cutoff: u64) -> Pending {
    let control = CONTROL.lock().unwrap();

    if enabled() {
        collect_local(cutoff.max(control.started_ns), cutoff <= control.started_ns)
    } else {
        Pending {
            _reader: ReadsRings(false),
            dropped: control.snapshot.dropped,
            overwritten: control.snapshot.overwritten,
            state: PendingState::Stopped {
                snapshot: control.snapshot.clone(),
                cutoff,
            },
        }
    }
}

#[cfg(test)]
#[path = "pending_tests.rs"]
mod tests;
