//! Whole-session recording (`STILRA_PROFILE=1`): a lane that fills seals its block and hands it
//! to a writer thread, which sleeps on a condition variable (no timer) until enough has queued,
//! then appends one zstd segment under `~/.local/state/stilra/profiles/session-<boot>-<pid>/`.
use super::Sample;
use std::{
    fs, io,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering::*},
    },
};

pub(super) mod capture;
mod segment;
mod status;

pub use status::{link_segments, write_status};

const GIB: u64 = 1 << 30;
/// Components other than the wm record far less; their disk share is capped lower.
const OTHER_MAX_BYTES: u64 = 256 << 20;
/// Decoded samples a dump keeps in memory (about the old 128 MiB ring); older segments stay
/// on disk and travel in the zip as compressed files.
const DECODE_BUDGET: usize = 1_300_000;
/// Queued bytes beyond this many flush thresholds mean the disk cannot keep up: drop blocks.
const BACKLOG: usize = 64;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static MAX_BYTES: AtomicU64 = AtomicU64::new(2 * GIB);
static SHARED: OnceLock<Shared> = OnceLock::new();

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    flush_bytes: usize,
    cap_bytes: u64,
}

#[derive(Default)]
struct State {
    dir: PathBuf,
    /// Sealed, not yet on disk; the first `inflight` are being written right now.
    blocks: Vec<Arc<Vec<Sample>>>,
    inflight: usize,
    queued_bytes: usize,
    inflight_bytes: usize,
    segments: Vec<Segment>,
    disk_bytes: u64,
    next_seq: u64,
    generation: u64,
    pruned_segments: u64,
    pruned_bytes: u64,
    pruned_before_ns: u64,
    dropped_blocks: u64,
    dropped_samples: u64,
}

#[derive(Clone)]
struct Segment {
    path: PathBuf,
    bytes: u64,
    first_ns: u64,
    last_ns: u64,
    samples: usize,
}

/// Whether sealed blocks are going to disk.
pub(super) fn active() -> bool {
    ACTIVE.load(Relaxed)
}

/// Disk cap for this process's segments (`profile-session-max`); takes effect on the next write.
pub fn set_max_bytes(bytes: u64) {
    MAX_BYTES.store(bytes.max(1 << 20), Relaxed);
}

/// Lane bytes plus the flush threshold make up the RAM buffer: ~4 MiB in the wm, 1 MiB elsewhere.
pub(super) fn ram_budget(control_thread: bool) -> (usize, usize) {
    let total = if control_thread { 4 << 20 } else { 1 << 20 };
    (total / 4 * 3, total / 4)
}

fn session_dir() -> Option<PathBuf> {
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    let boot: String = boot
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(8)
        .collect();
    let root = stilra_os::xdg::state_home()?.join("stilra/profiles");

    Some(root.join(format!("session-{boot}-{}", std::process::id())))
}

/// Delete leftovers of finished processes after a day; keep recent ones for crash analysis.
fn remove_stale(root: &Path) {
    let day = std::time::Duration::from_secs(86_400);

    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|name| {
            name.strip_prefix("session-")?
                .rsplit('-')
                .next()?
                .parse::<u32>()
                .ok()
        }) else {
            continue;
        };
        let age = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.elapsed().ok());

        if age.is_some_and(|age| age > day) && !Path::new(&format!("/proc/{pid}")).exists() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Switch to disk-backed recording when `STILRA_PROFILE=1` or the settings ask. Call before the
/// lanes exist.
pub(super) fn prepare(control_thread: bool) -> bool {
    if !capture::wanted() {
        return false;
    }

    if SHARED.get().is_some() {
        reset();
        return active();
    }

    let Some(dir) = session_dir() else {
        return false;
    };

    if let Some(root) = dir.parent() {
        remove_stale(root);
    }

    if fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .is_err()
    {
        return false;
    }

    let (_, flush_bytes) = ram_budget(control_thread);

    let cap_bytes = if control_thread {
        u64::MAX
    } else {
        OTHER_MAX_BYTES
    };
    SHARED.get_or_init(|| Shared {
        state: Mutex::new(State {
            dir,
            ..State::default()
        }),
        wake: Condvar::new(),
        flush_bytes,
        cap_bytes,
    });

    let spawned = std::thread::Builder::new()
        .name("profile-session".into())
        .spawn(|| writer(SHARED.get().unwrap()));
    ACTIVE.store(spawned.is_ok(), Relaxed);

    active()
}

/// Forget everything recorded so far (a new recording replaces the old one).
fn reset() {
    let Some(shared) = SHARED.get() else {
        return;
    };

    let mut state = shared.state.lock().unwrap();
    let generation = state.generation.wrapping_add(1);

    for segment in state.segments.drain(..) {
        let _ = fs::remove_file(segment.path);
    }

    let _ = fs::remove_file(state.dir.join("pruned.json"));
    *state = State {
        dir: std::mem::take(&mut state.dir),
        generation,
        ..State::default()
    };
}

/// A lane filled up: queue its block and wake the writer once enough has accumulated.
pub(super) fn submit(block: Vec<Sample>) {
    let Some(shared) = SHARED.get() else {
        return;
    };

    let bytes = block.len() * size_of::<Sample>();
    let mut state = shared.state.lock().unwrap();

    if state.queued_bytes > shared.flush_bytes * BACKLOG {
        state.dropped_blocks += 1;
        state.dropped_samples += block.len() as u64;
        return;
    }

    state.queued_bytes += bytes;
    state.blocks.push(Arc::new(block));

    if state.queued_bytes - state.inflight_bytes >= shared.flush_bytes {
        shared.wake.notify_one();
    }
}

fn writer(shared: &'static Shared) {
    loop {
        let (blocks, dir, seq, generation) = {
            let mut state = shared.state.lock().unwrap();

            while state.queued_bytes - state.inflight_bytes < shared.flush_bytes {
                state = shared.wake.wait(state).unwrap();
            }

            state.inflight = state.blocks.len();
            state.inflight_bytes = state.queued_bytes;
            state.next_seq += 1;
            (
                state.blocks.clone(),
                state.dir.clone(),
                state.next_seq,
                state.generation,
            )
        };

        let samples = segment::ordered(&blocks);
        let bytes = segment::encode(&samples);
        let path = dir.join(format!("seg-{seq:08}.seg"));
        let written = write_atomic(&path, &bytes);

        let mut state = shared.state.lock().unwrap();
        let (count, size) = (blocks.len(), state.inflight_bytes);

        if state.generation != generation {
            let _ = fs::remove_file(&path);
            continue;
        }

        state.blocks.drain(..count);
        state.queued_bytes -= size;
        state.inflight = 0;
        state.inflight_bytes = 0;

        if written.is_ok() {
            state.disk_bytes += bytes.len() as u64;
            state.segments.push(Segment {
                path,
                bytes: bytes.len() as u64,
                first_ns: samples.first().map_or(0, |sample| sample.timestamp_ns),
                last_ns: samples.last().map_or(0, |sample| sample.timestamp_ns),
                samples: samples.len(),
            });
            prune(&mut state, MAX_BYTES.load(Relaxed).min(shared.cap_bytes));
        }
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, bytes)?;

    fs::rename(&temporary, path)
}

/// Drop the oldest segments over `cap` and leave a marker the report shows.
fn prune(state: &mut State, cap: u64) {
    let mut pruned = false;

    while state.disk_bytes > cap && state.segments.len() > 1 {
        let segment = state.segments.remove(0);
        let _ = fs::remove_file(&segment.path);
        state.disk_bytes -= segment.bytes;
        state.pruned_segments += 1;
        state.pruned_bytes += segment.bytes;
        state.pruned_before_ns = state.pruned_before_ns.max(segment.last_ns);
        pruned = true;
    }

    if pruned {
        let marker = format!(
            "{{\"pruned_segments\":{},\"pruned_bytes\":{},\"pruned_before_ns\":{},\
             \"cap_bytes\":{cap}}}\n",
            state.pruned_segments, state.pruned_bytes, state.pruned_before_ns
        );
        let _ = write_atomic(&state.dir.join("pruned.json"), marker.as_bytes());
    }
}

/// Merge queued blocks and recent segments directly into the dump's sample storage.
pub(super) fn append_to(samples: &mut Vec<Sample>, window: &std::ops::Range<u64>) {
    let Some(shared) = SHARED.get().filter(|_| active()) else {
        return;
    };

    let (blocks, segments) = {
        let state = shared.state.lock().unwrap();
        (state.blocks.clone(), state.segments.clone())
    };

    let queued = blocks
        .iter()
        .flat_map(|block| block.iter().copied())
        .filter(|sample| window.contains(&sample.timestamp_ns));
    let recent = segments
        .iter()
        .rev()
        .filter(|info| info.last_ns >= window.start);

    // Reserve whole segments together using the writer's in-memory counts. Partial
    // windows and files pruned during the dump can change the final size, so each
    // append still checks capacity and only successful reads charge the budget.
    let mut expected = 0;
    let mut reserve = queued.clone().count();
    for info in recent.clone() {
        if expected >= DECODE_BUDGET {
            break;
        }
        expected += info.samples;
        if info.first_ns >= window.start && info.last_ns < window.end {
            reserve += info.samples;
        }
    }
    samples.reserve_exact(reserve);
    samples.extend(queued);

    let mut decoded = 0;
    for info in recent {
        if decoded >= DECODE_BUDGET {
            break;
        }

        let Some(block) = fs::read(&info.path)
            .ok()
            .and_then(|file| segment::decode(&file))
        else {
            continue;
        };
        decoded += block.len();
        super::pending::append_window(samples, &block, window);
    }
}
