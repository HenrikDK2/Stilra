use super::Sample;
use std::cell::{OnceCell, RefCell};
use std::sync::{
    Arc, LazyLock, Mutex, OnceLock,
    atomic::{AtomicBool, AtomicUsize, Ordering::*},
};

use std::thread::{self, ThreadId};

const LANES: usize = 16;
const EVENTS_PER_LANE: usize = 65_536;
static EPOCH: AtomicUsize = AtomicUsize::new(0);
static RINGS: OnceLock<[Ring; LANES]> = OnceLock::new();
static CONTROL: LazyLock<Mutex<Control>> = LazyLock::new(|| Mutex::new(Control::default()));
static UNREGISTERED_DROPS: AtomicUsize = AtomicUsize::new(0);
static NEXT_THREAD: AtomicUsize = AtomicUsize::new(1);
static CONTROL_THREAD: OnceLock<(ThreadId, usize)> = OnceLock::new();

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
    fn new(capacity: usize) -> Self {
        Self {
            samples: Vec::with_capacity(capacity),
            overwritten: 0,
            next: 0,
        }
    }

    fn push(&mut self, sample: Sample) {
        if self.samples.len() < self.samples.capacity() {
            self.samples.push(sample);
        } else {
            self.samples[self.next] = sample;
            self.next = (self.next + 1) % self.samples.len();
            self.overwritten = self.overwritten.saturating_add(1);
        }
    }

    fn clear(&mut self) {
        self.samples.clear();
        self.next = 0;
        self.overwritten = 0;
    }
}

struct SharedProducer {
    ring: &'static Ring,
    thread: usize,
}

impl Drop for SharedProducer {
    fn drop(&mut self) {
        self.ring.claimed.store(false, Release);
    }
}

enum Producer {
    Local { lane: RefCell<Lane>, thread: usize },
    Shared(SharedProducer),
}

thread_local! {
    static PRODUCER: OnceCell<Producer> = const { OnceCell::new() };
}

/// Keep observations from the calling thread in a private lane.
///
/// Call once before recording. This thread must own subsequent capture controls.
/// Other threads continue to record in shared lanes.
/// ```
/// stilra_trace::profile::register_control_thread(65536.try_into().unwrap());
/// stilra_trace::profile::start();
/// stilra_trace::instant!("ready");
/// assert_eq!(stilra_trace::profile::stop().samples()[0].name, "ready");
/// ```
pub fn register_control_thread(capacity: std::num::NonZeroUsize) {
    assert!(!enabled());
    CONTROL_THREAD
        .set((thread::current().id(), capacity.get()))
        .unwrap();
}

fn with_local(visit: impl FnOnce(&RefCell<Lane>)) {
    if let Some(&(owner, capacity)) = CONTROL_THREAD.get() {
        assert_eq!(owner, thread::current().id());
        PRODUCER.with(|slot| {
            let producer = slot.get_or_init(|| Producer::Local {
                lane: RefCell::new(Lane::new(capacity)),
                thread: NEXT_THREAD.fetch_add(1, Relaxed),
            });

            if let Producer::Local { lane, .. } = producer {
                visit(lane);
            }
        });
    }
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
            samples: Mutex::new(Lane::new(EVENTS_PER_LANE)),
            claimed: AtomicBool::new(false),
        })
    });

    for ring in rings {
        ring.samples.lock().unwrap().clear();
    }

    with_local(|lane| lane.borrow_mut().clear());
    UNREGISTERED_DROPS.store(0, Relaxed);
    control.epoch = control.epoch.wrapping_add(1).max(1);
    EPOCH.store(control.epoch, SeqCst);
}

/// Stop accepting observations and return the most recent recording.
pub fn stop() -> Snapshot {
    let mut control = CONTROL.lock().unwrap();

    if EPOCH.swap(0, SeqCst) != 0 {
        control.snapshot = collect(0);
    }

    control.snapshot.clone()
}

/// Copy the retained observations while leaving recording active.
pub fn snapshot() -> Snapshot {
    let control = CONTROL.lock().unwrap();

    if enabled() {
        collect(0)
    } else {
        control.snapshot.clone()
    }
}

/// Copy observations since a monotonic cutoff while leaving profiling active.
///
/// ```
/// stilra_trace::profile::start();
/// let recording = stilra_trace::profile::snapshot_since(0);
/// assert_eq!(recording.dropped(), 0);
/// ```
pub fn snapshot_since(cutoff: u64) -> Snapshot {
    let control = CONTROL.lock().unwrap();

    if enabled() {
        collect(cutoff)
    } else {
        let mut snapshot = control.snapshot.clone();
        let first = snapshot
            .samples
            .partition_point(|sample| sample.timestamp_ns < cutoff);
        snapshot.samples = snapshot.samples[first..].into();
        snapshot
    }
}

fn collect(cutoff: u64) -> Snapshot {
    let mut samples = Vec::new();
    let mut overwritten = 0usize;

    with_local(|lane| {
        let lane = lane.borrow();
        samples.extend(
            lane.samples
                .iter()
                .filter(|sample| sample.timestamp_ns >= cutoff)
                .copied(),
        );
        overwritten = lane.overwritten;
    });

    for ring in RINGS.get().unwrap() {
        let lane = ring.samples.lock().unwrap();
        samples.extend(
            lane.samples
                .iter()
                .filter(|sample| sample.timestamp_ns >= cutoff)
                .copied(),
        );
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
    Some(Producer::Shared(SharedProducer {
        ring,
        thread: NEXT_THREAD.fetch_add(1, Relaxed),
    }))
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

        let sample = |thread| Sample {
            name,
            timestamp_ns,
            duration_ns,
            args,
            thread,
            counter,
        };

        match producer.get() {
            Some(Producer::Local { lane, thread }) if EPOCH.load(Relaxed) == epoch => {
                lane.borrow_mut().push(sample(*thread));
            }
            Some(Producer::Shared(producer)) => {
                let mut lane = producer.ring.samples.lock().unwrap();

                if EPOCH.load(Relaxed) == epoch {
                    lane.push(sample(producer.thread));
                }
            }
            None if EPOCH.load(SeqCst) == epoch => {
                UNREGISTERED_DROPS.fetch_add(1, Relaxed);
            }
            _ => {}
        }
    });
}
