use super::Sample;
use lane::Lane;
use std::cell::{OnceCell, RefCell};
use std::sync::{
    Arc, LazyLock, Mutex, OnceLock,
    atomic::{AtomicBool, AtomicUsize, Ordering::*},
};

use std::thread::{self, ThreadId};
use stilra_sys::time::monotonic_ns;

mod bytes;
mod lane;
mod packed;
mod pending;
mod request;
mod session;

use bytes::live_ring_bytes;
pub(super) use bytes::ring_bytes;
pub use pending::{Pending, snapshot_deferred, snapshot_since_deferred};
use request::requested;
pub use request::{lost_events, start, start_with, started_ns};
pub use session::{
    link_segments as link_session_segments, set_max_bytes as set_session_max_bytes,
    write_status as write_session_status,
};

const LANES: usize = 16;
/// Storage is acquired as events arrive; 128 MiB holds a 10 s capture at ~130k events/s.
const DEFAULT_RING_MIB: usize = 128;
/// Processes without a registered control thread (everything but the wm) record far less.
const OTHER_RING_MIB: usize = 2;
const MAX_RING_MIB: usize = 256;
const MIB: usize = 1024 * 1024;
static RING_BYTES: OnceLock<usize> = OnceLock::new();
static EPOCH: AtomicUsize = AtomicUsize::new(0);
static RINGS: OnceLock<[Ring; LANES]> = OnceLock::new();
static CONTROL: LazyLock<Mutex<Control>> = LazyLock::new(|| Mutex::new(Control::default()));
static UNREGISTERED_DROPS: AtomicUsize = AtomicUsize::new(0);
static NEXT_THREAD: AtomicUsize = AtomicUsize::new(1);
type Priority = fn(&str) -> bool;
static CONTROL_THREAD: OnceLock<(ThreadId, Priority)> = OnceLock::new();

fn lane(capacity: usize) -> Lane {
    Lane::sealing(capacity, session::active())
}

fn ring_budget() -> usize {
    *RING_BYTES.get_or_init(|| {
        if session::active() {
            return session::ram_budget(CONTROL_THREAD.get().is_some()).0;
        }

        std::env::var("STILRA_PROFILE_RING_MIB")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .or(requested().ring_mib)
            .filter(|value| (1..=MAX_RING_MIB).contains(value))
            .unwrap_or_else(|| default_ring_mib(CONTROL_THREAD.get().is_some()))
            * MIB
    })
}

fn default_ring_mib(control_thread: bool) -> usize {
    if control_thread {
        DEFAULT_RING_MIB
    } else {
        OTHER_RING_MIB
    }
}

fn slots() -> usize {
    // Leave room inside the budget for allocator metadata and page rounding.
    (ring_budget() / 16 * 15) / size_of::<Sample>()
}

struct Ring {
    samples: Mutex<Lane>,
    claimed: AtomicBool,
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
    Local {
        lanes: Box<RefCell<[Lane; 2]>>,
        thread: usize,
        priority: Priority,
    },
    Shared(SharedProducer),
}

thread_local! {
    static PRODUCER: OnceCell<Producer> = const { OnceCell::new() };
}

/// Keep observations from the calling thread in private rolling lanes.
///
/// Call once before recording. This thread must own subsequent capture controls.
/// Events selected by `priority` have their own lane.
/// Other threads continue to record in shared lanes.
/// ```text
/// stilra_trace::profile::register_control_thread(|name| name == "ready");
/// stilra_trace::profile::start();
/// stilra_trace::instant!("ready");
/// assert_eq!(stilra_trace::profile::stop().samples()[0].name, "ready");
/// ```
pub fn register_control_thread(priority: fn(&str) -> bool) {
    assert!(RINGS.get().is_none());
    CONTROL_THREAD
        .set((thread::current().id(), priority))
        .unwrap();
}

fn with_local(visit: impl FnOnce(&RefCell<[Lane; 2]>)) {
    if let Some(&(owner, priority)) = CONTROL_THREAD.get() {
        assert_eq!(owner, thread::current().id());
        PRODUCER.with(|slot| {
            let producer = slot.get_or_init(|| Producer::Local {
                lanes: Box::new(RefCell::new([lane(slots() / 4), lane(slots() / 2)])),
                thread: NEXT_THREAD.fetch_add(1, Relaxed),
                priority,
            });

            if let Producer::Local { lanes, .. } = producer {
                visit(lanes);
            }
        });
    }
}

#[derive(Default)]
struct Control {
    epoch: usize,
    started_ns: u64,
    snapshot: Snapshot,
    stopped_rings: Option<(usize, usize, usize)>,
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
    samples: Arc<Box<[Sample]>>,
    dropped: usize,
    overwritten: usize,
    started_ns: u64,
    ended_ns: u64,
    copy_ns: u64,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        // PERF: return large (>=1 MiB) snapshot sample buffers to the OS on last drop
        // so profiler dump spikes do not remain resident in glibc heap arenas.
        let bytes = self.samples.len().saturating_mul(size_of::<Sample>());
        if bytes >= MIB && Arc::strong_count(&self.samples) == 1 {
            self.samples = Arc::default();
            stilra_sys::memory::release_unused_heap();
        }
    }
}

impl Snapshot {
    /// Samples sorted by monotonic timestamp.
    pub fn samples(&self) -> &[Sample] {
        &self.samples
    }

    fn since(mut self, cutoff: u64) -> Self {
        let first = self
            .samples
            .partition_point(|sample| sample.timestamp_ns < cutoff);
        // Share an unchanged recording. A trimmed one must not pin the discarded
        // prefix after the control thread starts another recording.
        if first != 0 {
            self.samples = Arc::new(self.samples[first..].into());
        }
        self.started_ns = self.started_ns.max(cutoff);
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

    pub(super) fn window(&self) -> (u64, u64, u64) {
        (self.started_ns, self.ended_ns, self.copy_ns)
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
fn begin() {
    let mut control = CONTROL.lock().unwrap();
    control.snapshot = Snapshot::default();
    control.stopped_rings = None;
    EPOCH.store(0, SeqCst);
    session::prepare(CONTROL_THREAD.get().is_some());
    let rings = RINGS.get_or_init(|| {
        let shared_slots = if CONTROL_THREAD.get().is_some() {
            slots() / 4
        } else {
            slots()
        };
        std::array::from_fn(|_| Ring {
            samples: Mutex::new(lane(shared_slots / LANES)),
            claimed: AtomicBool::new(false),
        })
    });

    for ring in rings {
        ring.samples.lock().unwrap().clear();
    }

    with_local(|lanes| lanes.borrow_mut().iter_mut().for_each(Lane::clear));
    debug_assert!(live_ring_bytes().0 <= ring_budget());
    stilra_sys::event::set_wakeup_counting(true);
    super::cpu::start();
    UNREGISTERED_DROPS.store(0, Relaxed);
    control.epoch = control.epoch.wrapping_add(1).max(1);
    control.started_ns = monotonic_ns();
    EPOCH.store(control.epoch, SeqCst);
}

/// Stop accepting observations and return the most recent recording.
pub fn stop() -> Snapshot {
    let mut control = CONTROL.lock().unwrap();

    if EPOCH.swap(0, SeqCst) != 0 {
        stilra_sys::event::set_wakeup_counting(false);
        super::cpu::stop();
        // Preserve the recording's diagnostics before consuming the private lanes.
        control.stopped_rings = Some(live_ring_bytes());
        control.snapshot = if session::capture::scoped() {
            pending::collect_local(control.started_ns, false).finish_in_memory()
        } else {
            collect(control.started_ns)
        };
        pending::release_rings();
    }

    control.snapshot.clone()
}

/// Copy the retained observations while leaving recording active.
pub fn snapshot() -> Snapshot {
    let control = CONTROL.lock().unwrap();

    if enabled() {
        collect(control.started_ns)
    } else {
        control.snapshot.clone()
    }
}

/// Copy observations since a monotonic cutoff while leaving profiling active.
///
/// ```text
/// stilra_trace::profile::start();
/// let recording = stilra_trace::profile::snapshot_since(0);
/// assert_eq!(recording.dropped(), 0);
/// ```
pub fn snapshot_since(cutoff: u64) -> Snapshot {
    let control = CONTROL.lock().unwrap();

    if enabled() {
        collect(cutoff.max(control.started_ns))
    } else {
        control.snapshot.clone().since(cutoff)
    }
}

fn visit_lanes(mut visit: impl FnMut(&Lane)) {
    let Some(rings) = RINGS.get() else {
        return;
    };

    with_local(|lanes| lanes.borrow().iter().for_each(&mut visit));

    for ring in rings {
        let lane = ring.samples.lock().unwrap();
        visit(&lane);
    }
}

fn collect(started_ns: u64) -> Snapshot {
    pending::collect_local(started_ns, false).finish()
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
            Some(Producer::Local {
                lanes,
                thread,
                priority,
            }) if EPOCH.load(Relaxed) == epoch => {
                lanes.borrow_mut()[usize::from(priority(name))].push(sample(*thread));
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

#[cfg(test)]
mod tests {
    #[test]
    fn default_ring_holds_a_ten_second_busy_capture() {
        // 5120x1440@120 with ~500 commits/s: ~130k events/s over 10 s.
        let slots =
            super::default_ring_mib(true) * super::MIB / 16 * 15 / size_of::<super::Sample>();
        assert!(slots >= 1_300_000, "{slots} slots");
    }
}
