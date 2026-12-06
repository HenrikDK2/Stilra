use super::Sample;
use std::sync::{
    Arc, LazyLock, Mutex, OnceLock,
    atomic::{AtomicBool, AtomicUsize, Ordering::*},
};

const LANES: usize = 16;
const EVENTS_PER_LANE: usize = 32_768;
static EPOCH: AtomicUsize = AtomicUsize::new(0);
static RINGS: OnceLock<[Ring; LANES]> = OnceLock::new();
static CONTROL: LazyLock<Mutex<Control>> = LazyLock::new(|| Mutex::new(Control::default()));
static UNREGISTERED_DROPS: AtomicUsize = AtomicUsize::new(0);
static NEXT_THREAD: AtomicUsize = AtomicUsize::new(1);

struct Ring {
    samples: Mutex<Lane>,
    claimed: AtomicBool,
}

struct Lane {
    samples: Vec<Sample>,
    overwritten: usize,
    next: usize,
}

impl Lane {
    fn push(&mut self, sample: Sample) {
        if self.samples.len() < EVENTS_PER_LANE {
            self.samples.push(sample);
        } else {
            self.samples[self.next] = sample;
            self.next = (self.next + 1) % EVENTS_PER_LANE;
            self.overwritten = self.overwritten.saturating_add(1);
        }
    }

    fn clear(&mut self) {
        self.samples.clear();
        self.next = 0;
        self.overwritten = 0;
    }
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
    overwritten: usize,
}

impl Snapshot {
    /// Samples sorted by monotonic timestamp.
    pub fn samples(&self) -> &[Sample] {
        &self.samples
    }

    /// Samples lost because all producer lanes were in use.
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// Older observations replaced by newer samples in the rolling buffer.
    pub fn overwritten(&self) -> usize {
        self.overwritten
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
    control.snapshot = Snapshot::default();
    EPOCH.store(0, SeqCst);
    let rings = RINGS.get_or_init(|| {
        std::array::from_fn(|_| Ring {
            samples: Mutex::new(Lane {
                samples: Vec::with_capacity(EVENTS_PER_LANE),
                overwritten: 0,
                next: 0,
            }),
            claimed: AtomicBool::new(false),
        })
    });

    for ring in rings {
        ring.samples.lock().unwrap().clear();
    }

    UNREGISTERED_DROPS.store(0, Relaxed);
    control.epoch = control.epoch.wrapping_add(1).max(1);
    EPOCH.store(control.epoch, SeqCst);
}

/// Stop accepting observations and return the most recent recording.
pub fn stop() -> Snapshot {
    let mut control = CONTROL.lock().unwrap();

    if EPOCH.swap(0, SeqCst) != 0 {
        control.snapshot = collect();
    }

    control.snapshot.clone()
}

/// Copy the retained observations while leaving recording active.
pub fn snapshot() -> Snapshot {
    let control = CONTROL.lock().unwrap();

    if enabled() {
        collect()
    } else {
        control.snapshot.clone()
    }
}

fn collect() -> Snapshot {
    let mut samples = Vec::new();
    let mut overwritten = 0usize;

    for ring in RINGS.get().unwrap() {
        let lane = ring.samples.lock().unwrap();
        samples.extend_from_slice(&lane.samples);
        overwritten = overwritten.saturating_add(lane.overwritten);
    }

    samples.sort_by_key(|sample| sample.timestamp_ns);

    Snapshot {
        samples: samples.into(),
        dropped: UNREGISTERED_DROPS.load(Relaxed),
        overwritten,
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
            let mut lane = producer.ring.samples.lock().unwrap();

            if EPOCH.load(Relaxed) == epoch {
                lane.push(Sample {
                    name,
                    timestamp_ns,
                    duration_ns,
                    args,
                    thread: producer.thread,
                    counter,
                });
            }
        } else if EPOCH.load(SeqCst) == epoch {
            UNREGISTERED_DROPS.fetch_add(1, Relaxed);
        }
    });
}
