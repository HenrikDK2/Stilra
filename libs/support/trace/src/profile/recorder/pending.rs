//! A recording whose expensive half runs off the control thread.
use super::lane::Frozen;
use super::{
    CONTROL, PRODUCER, Producer, RINGS, Sample, Snapshot, UNREGISTERED_DROPS, enabled, with_local,
};

mod merge;
#[cfg(test)]
use super::Lane;
pub(super) use merge::append_window;
#[cfg(test)]
use merge::{copy_private, sort_events, take_private};

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::Relaxed},
};
use stilra_sys::time::monotonic_ns;

/// A recording whose expensive half (copying the shared lanes and sorting) is still to run.
///
/// The control thread pins frozen lanes and copies remaining tails; [`Pending::finish`] runs on any
/// thread and yields exactly the [`Snapshot`] the direct calls would have returned.
pub struct Pending {
    state: PendingState,
    _reader: ReadsRings,
    replay: super::session::Replay,
    dropped: usize,
    overwritten: usize,
}

enum PendingState {
    /// Recording was live: mutable tails copied and immutable chunks retained.
    Live {
        samples: Vec<Sample>,
        /// Private-lane events moved out of the lanes at the dump, filtered on finish.
        frozen: Vec<Arc<Frozen>>,
        workers: Vec<Arc<Frozen>>,
        worker_tails: Vec<Sample>,
        // Whole-lane copies are filtered on the dump thread. Intervals
        // backfilled after this prefix belong even outside the window.
        unfiltered: usize,
        started_ns: u64,
        ended_ns: u64,
        copy_ns: u64,
    },
    /// Recording had stopped: read its segments and trim it to `cutoff` on finish.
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

    /// [`finish`](Self::finish) without decoding the segments a spilling recording wrote: a
    /// stopped recording would otherwise stay in memory whole until the next start.
    pub(super) fn finish_in_memory(self) -> Snapshot {
        self.finish_with(false)
    }

    fn finish_with(self, from_disk: bool) -> Snapshot {
        match self.state {
            PendingState::Stopped { snapshot, cutoff } => {
                replay_stopped(snapshot, cutoff, self.replay)
            }
            PendingState::Live {
                mut samples,
                frozen,
                workers,
                worker_tails,
                unfiltered,
                started_ns,
                ended_ns,
                copy_ns,
            } => {
                let begun = monotonic_ns();
                let window = started_ns..ended_ns;
                if unfiltered > 0 {
                    samples
                        .extract_if(..unfiltered, |sample| {
                            !window.contains(&sample.timestamp_ns)
                        })
                        .for_each(drop);
                }

                let live = samples.len();
                let extra = frozen
                    .iter()
                    .chain(&workers)
                    .map(|chunk| chunk.count_where(|at| window.contains(&at)))
                    .sum::<usize>()
                    + worker_tails.len();
                samples.reserve_exact(extra);
                for chunk in frozen {
                    chunk.append_window(&mut samples, &window);
                }

                // Stable sort preserves capture order only when the older chunks come first.
                samples.rotate_left(live);
                for chunk in workers {
                    chunk.append_window(&mut samples, &window);
                }

                samples.extend(worker_tails);

                let missing = if from_disk {
                    super::session::append_to(self.replay, &mut samples, &window)
                } else {
                    0
                };

                Snapshot {
                    samples: Arc::new(in_order(samples)),
                    dropped: self.dropped.saturating_add(missing),
                    overwritten: self.overwritten,
                    started_ns,
                    ended_ns,
                    copy_ns: copy_ns.saturating_add(monotonic_ns().saturating_sub(begun)),
                }
            }
        }
    }
}

/// Sort collected events, dropping what was collected twice.
fn in_order(mut samples: Vec<Sample>) -> Box<[Sample]> {
    merge::sort_events(&mut samples);
    // A block sealed while the lanes were copied appears in both places.
    samples.dedup_by(|b, a| {
        (a.timestamp_ns, a.thread, a.name, a.args, a.duration_ns)
            == (b.timestamp_ns, b.thread, b.name, b.args, b.duration_ns)
    });

    let samples = samples.into_boxed_slice();
    // opt-switch: owner=lead since=2026-12-16
    if stilra_sys::opt!("profile-dump-trim") {
        stilra_sys::opt_active!("profile-dump-trim");
        // PERF: box first so freed merge slack is returned to the OS by malloc_trim.
        stilra_sys::memory::release_unused_heap();
    }

    samples
}

/// The events of a stopped recording from `cutoff` on, those in its segments included.
pub(super) fn stopped(snapshot: Snapshot, cutoff: u64) -> Snapshot {
    replay_stopped(snapshot, cutoff, super::session::replay().0)
}

fn replay_stopped(snapshot: Snapshot, cutoff: u64, replay: super::session::Replay) -> Snapshot {
    if !super::session::capture::outlives_stop() {
        return snapshot.since(cutoff);
    }

    let begun = monotonic_ns();
    let window = snapshot.started_ns.max(cutoff).min(snapshot.ended_ns)..snapshot.ended_ns;
    let mut samples = Vec::new();
    append_window(&mut samples, &snapshot.samples, &window);
    let missing = super::session::append_to(replay, &mut samples, &window);

    Snapshot {
        samples: Arc::new(in_order(samples)),
        started_ns: window.start,
        dropped: snapshot.dropped.saturating_add(missing),
        copy_ns: snapshot
            .copy_ns
            .saturating_add(monotonic_ns().saturating_sub(begun)),
        ..snapshot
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

pub(super) fn collect_local(started_ns: u64, defer_filter: bool) -> Pending {
    let ended_ns = monotonic_ns();
    let started_ns = started_ns.min(ended_ns);
    let mut samples = Vec::new();
    let mut overwritten = 0usize;
    let mut unfiltered = 0;
    let mut frozen = Vec::new();

    with_local(|lanes| {
        overwritten = lanes.borrow().iter().map(|lane| lane.overwritten).sum();
        if !enabled() {
            samples = merge::take_private(&mut *lanes.borrow_mut(), started_ns..ended_ns);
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
        samples = merge::copy_private(&*lanes, &(started_ns..ended_ns), defer_filter);
        if defer_filter {
            unfiltered = samples.len();
        }
    });
    // Pin each worker generation while sampling its loss counter. Sealing lanes
    // and lanes with all frozen slots busy need an owned copy instead.
    let mut workers = Vec::new();
    let mut worker_tails = Vec::new();
    for ring in RINGS.get().into_iter().flatten() {
        let mut lane = ring.samples.lock().unwrap();
        overwritten = overwritten.saturating_add(lane.overwritten);
        if !lane.freeze() {
            lane.samples
                .append_window(&mut worker_tails, &(started_ns..ended_ns));
        }

        workers.extend(lane.frozen.iter().cloned());
    }

    let (replay, lost) = super::session::replay();
    Pending {
        replay,
        _reader: ReadsRings::new(),
        state: PendingState::Live {
            samples,
            frozen,
            workers,
            worker_tails,
            unfiltered,
            started_ns,
            ended_ns,
            copy_ns: monotonic_ns().saturating_sub(ended_ns),
        },
        dropped: UNREGISTERED_DROPS.load(Relaxed).saturating_add(lost),
        overwritten,
    }
}

/// Like [`snapshot`], with immutable chunks retained and mutable tails copied before returning.
pub fn snapshot_deferred() -> Pending {
    deferred(0)
}

/// Like [`snapshot_since`], with immutable chunks retained and mutable tails copied before returning.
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
            replay: super::session::replay().0,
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
mod tests;
