//! A recording whose expensive half runs off the control thread.
use super::{
    CONTROL, PRODUCER, Producer, RINGS, Sample, Snapshot, UNREGISTERED_DROPS, enabled, visit_lanes,
    with_local,
};

use std::sync::atomic::Ordering::Relaxed;
use stilra_sys::time::monotonic_ns;

/// A recording whose expensive half (copying the shared lanes and sorting) is still to run.
///
/// The calling (control) thread copies only the lanes it owns; [`Pending::finish`] runs on any
/// thread and yields exactly the [`Snapshot`] the direct calls would have returned.
pub struct Pending {
    state: PendingState,
    dropped: usize,
    overwritten: usize,
}

enum PendingState {
    /// Recording was live: local lanes copied, shared lanes still to read.
    Live {
        samples: Vec<Sample>,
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
        match self.state {
            PendingState::Stopped { snapshot, cutoff } => snapshot.since(cutoff),
            PendingState::Live {
                mut samples,
                started_ns,
                ended_ns,
                copy_ns,
            } => {
                let begun = monotonic_ns();

                for ring in RINGS.get().into_iter().flatten() {
                    let lane = ring.samples.lock().unwrap();
                    samples.extend(
                        lane.samples
                            .iter()
                            .filter(|sample| (started_ns..ended_ns).contains(&sample.timestamp_ns))
                            .copied(),
                    );
                }

                samples.extend(super::session::collect(started_ns, ended_ns));
                samples.sort_by_key(|sample| sample.timestamp_ns);
                // A block sealed while the lanes were copied appears in both places.
                samples.dedup_by(|b, a| {
                    (a.timestamp_ns, a.thread, a.name, a.args, a.duration_ns)
                        == (b.timestamp_ns, b.thread, b.name, b.args, b.duration_ns)
                });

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

pub(super) fn collect_local(started_ns: u64) -> Pending {
    let ended_ns = monotonic_ns();
    let mut samples = Vec::new();
    let mut overwritten = 0usize;

    with_local(|lanes| {
        for lane in lanes.borrow().iter() {
            samples.extend(
                lane.samples
                    .iter()
                    .filter(|sample| (started_ns..ended_ns).contains(&sample.timestamp_ns))
                    .copied(),
            );
        }
    });
    visit_lanes(|lane| overwritten = overwritten.saturating_add(lane.overwritten));

    Pending {
        state: PendingState::Live {
            samples,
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
        collect_local(cutoff.max(control.started_ns))
    } else {
        Pending {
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
mod tests {
    use super::*;

    #[test]
    fn stopped_cutoffs_keep_ties_in_order_and_share_only_untrimmed_storage() {
        let sample = |timestamp_ns, id| Sample {
            name: "test",
            timestamp_ns,
            duration_ns: None,
            args: [id, 0, 0, 0],
            thread: 1,
            counter: false,
        };
        let recording = Pending {
            state: PendingState::Live {
                samples: vec![sample(7, 3), sample(2, 1), sample(7, 2), sample(9, 4)],
                started_ns: 1,
                ended_ns: 10,
                copy_ns: 0,
            },
            dropped: 5,
            overwritten: 6,
        }
        .finish();
        let cutoff = |cutoff| {
            Pending {
                state: PendingState::Stopped {
                    snapshot: recording.clone(),
                    cutoff,
                },
                dropped: 5,
                overwritten: 6,
            }
            .finish()
        };
        let suffix = cutoff(7);
        let ids: Vec<_> = suffix.samples().iter().map(|event| event.args[0]).collect();

        assert_eq!(ids, [3, 2, 4]);
        assert_eq!(suffix.started_ns, 7);
        assert_eq!(suffix.ended_ns, 10);
        assert_eq!((suffix.dropped(), suffix.overwritten()), (5, 6));
        assert_eq!(recording.samples().len(), 4);
        assert!(cutoff(10).samples().is_empty());
        assert!(std::ptr::eq(cutoff(2).samples(), recording.samples()));
        assert!(!std::ptr::eq(suffix.samples(), &recording.samples()[1..]));
    }
}
