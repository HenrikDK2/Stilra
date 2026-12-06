use super::Sample;
use std::{
    sync::{
        Arc, LazyLock, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering::*},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
};

const LANES: usize = 16;
const EVENTS_PER_LANE: usize = 32_768;
static EPOCH: AtomicUsize = AtomicUsize::new(0);
static RINGS: OnceLock<[Ring; LANES]> = OnceLock::new();
static CONTROL: LazyLock<Mutex<Control>> = LazyLock::new(|| Mutex::new(Control::default()));
static UNREGISTERED_DROPS: AtomicUsize = AtomicUsize::new(0);
static NEXT_THREAD: AtomicUsize = AtomicUsize::new(1);

struct Ring {
    queue: SyncSender<Sample>,
    claimed: AtomicBool,
    writing: AtomicBool,
    dropped: AtomicUsize,
}

struct Producer {
    ring: &'static Ring,
    thread: usize,
}

impl Drop for Producer {
    fn drop(&mut self) {
        self.ring.claimed.store(false, Release);
    }
}

thread_local! {
    static PRODUCER: std::cell::OnceCell<Producer> = const { std::cell::OnceCell::new() };
}

#[derive(Default)]
struct Control {
    receivers: Vec<Receiver<Sample>>,
    epoch: usize,
    snapshot: Snapshot,
}

/// A stopped recording. Repeated stops return the same recording until start.
///
/// ```
/// stilra_trace::profile::start();
/// stilra_trace::instant!("ready");
/// assert_eq!(stilra_trace::profile::stop().samples()[0].name, "ready");
/// ```
#[derive(Clone, Default)]
pub struct Snapshot {
    samples: Arc<[Sample]>,
    dropped: usize,
}

impl Snapshot {
    /// Samples sorted by monotonic timestamp.
    pub fn samples(&self) -> &[Sample] {
        &self.samples
    }

    /// Samples lost to full queues or unavailable producer lanes.
    pub fn dropped(&self) -> usize {
        self.dropped
    }
}

#[inline]
pub(super) fn epoch() -> usize {
    EPOCH.load(Relaxed)
}

/// Whether process profiling currently accepts observations.
#[inline]
pub fn enabled() -> bool {
    epoch() != 0
}

/// Start a fresh recording, reserving storage before enabling writers.
pub fn start() {
    let mut control = CONTROL.lock().unwrap();
    control.stop();
    control.snapshot = Snapshot::default();
    RINGS.get_or_init(|| {
        std::array::from_fn(|_| {
            let (queue, receiver) = sync_channel(EVENTS_PER_LANE);
            control.receivers.push(receiver);
            Ring {
                queue,
                claimed: AtomicBool::new(false),
                writing: AtomicBool::new(false),
                dropped: AtomicUsize::new(0),
            }
        })
    });
    control.epoch = control.epoch.wrapping_add(1).max(1);
    EPOCH.store(control.epoch, SeqCst);
}

/// Stop accepting observations and return the most recent recording.
pub fn stop() -> Snapshot {
    let mut control = CONTROL.lock().unwrap();
    control.stop();

    control.snapshot.clone()
}

impl Control {
    fn stop(&mut self) {
        if EPOCH.swap(0, SeqCst) == 0 {
            return;
        }

        let mut samples = Vec::new();
        let mut dropped = UNREGISTERED_DROPS.swap(0, Relaxed);

        for (ring, receiver) in RINGS.get().unwrap().iter().zip(&self.receivers) {
            // A writer either sees the disabled epoch or finishes before we drain.
            while ring.writing.load(SeqCst) {
                thread::yield_now();
            }

            samples.extend(receiver.try_iter());
            dropped += ring.dropped.swap(0, Relaxed);
        }

        samples.sort_unstable_by_key(|sample| sample.timestamp_ns);
        self.snapshot = Snapshot {
            samples: samples.into(),
            dropped,
        };
    }
}

fn claim() -> Option<Producer> {
    let ring = RINGS.get()?.iter().find(|ring| {
        ring.claimed
            .compare_exchange(false, true, Acquire, Relaxed)
            .is_ok()
    })?;
    Some(Producer {
        ring,
        thread: NEXT_THREAD.fetch_add(1, Relaxed),
    })
}

pub(super) fn push(
    epoch: usize,
    name: &'static str,
    timestamp_ns: u64,
    duration_ns: Option<u64>,
    args: [u64; 4],
    counter: bool,
) {
    let _ = PRODUCER.try_with(|producer| {
        if producer.get().is_none()
            && let Some(lane) = claim()
        {
            let _ = producer.set(lane);
        }

        if let Some(producer) = producer.get() {
            let ring = producer.ring;
            ring.writing.store(true, SeqCst);

            if EPOCH.load(SeqCst) == epoch {
                let sample = Sample {
                    name,
                    timestamp_ns,
                    duration_ns,
                    args,
                    thread: producer.thread,
                    counter,
                };

                if ring.queue.try_send(sample).is_err() {
                    ring.dropped.fetch_add(1, Relaxed);
                }
            }

            ring.writing.store(false, SeqCst);
        } else if EPOCH.load(SeqCst) == epoch {
            UNREGISTERED_DROPS.fetch_add(1, Relaxed);
        }
    });
}
