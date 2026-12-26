//! Whole-session recording (`STILRA_PROFILE=1`): a lane that fills seals its block and hands it
//! to a writer thread, which sleeps on a condition variable (no timer) until enough has queued,
//! then appends one zstd segment under `~/.local/state/stilra/profiles/session-<boot>-<pid>/`.
use super::Sample;
use std::{
    fs,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering::*},
    },
};

pub(super) mod capture;
mod dump;
mod segment;
mod status;
#[cfg(test)]
mod tests;

pub(super) use dump::{Replay, append_to, replay};
use dump::{prune, write_atomic};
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
    marker_dirty: bool,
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
    let root = stilra_os_api::xdg::state_home()?.join("stilra/profiles");

    Some(root.join(format!("session-{boot}-{}", std::process::id())))
}

/// Delete leftovers of finished processes after a day; keep recent ones for crash analysis.
fn session_pid(name: &str) -> Option<u32> {
    let (boot, pid) = name.strip_prefix("session-")?.split_once('-')?;
    if boot.len() != 8
        || !boot
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || pid.starts_with('0')
        || !pid.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    pid.parse().ok()
}

fn remove_stale(root: &Path) -> std::io::Result<()> {
    let day = std::time::Duration::from_secs(86_400);
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let Some(pid) = entry.file_name().to_str().and_then(session_pid) else {
            continue;
        };

        if entry.file_type()?.is_dir()
            && entry
                .metadata()?
                .modified()?
                .elapsed()
                .is_ok_and(|age| age > day)
            && !Path::new(&format!("/proc/{pid}")).try_exists()?
        {
            fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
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
        eprintln!("profile session unavailable: missing boot ID or state home");
        return false;
    };

    if let Some(root) = dir.parent()
        && let Err(e) = remove_stale(root)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("profile cleanup: {e}");
    }

    if let Err(error) = fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
    {
        eprintln!("profile session {}: {error}", dir.display());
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
        .spawn(|| writer(SHARED.get().expect("set above")));
    ACTIVE.store(spawned.is_ok(), Relaxed);
    if let Err(error) = spawned {
        eprintln!("profile writer: {error}");
    }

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
        cleanup(&segment.path);
    }

    cleanup(&state.dir.join("pruned.json"));
    *state = State {
        dir: std::mem::take(&mut state.dir),
        generation,
        // Pending dumps may still refer to files from the generation just retired.
        next_seq: state.next_seq,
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

    if state.queued_bytes.saturating_add(bytes) > shared.flush_bytes * BACKLOG {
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

fn cleanup(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("remove {}: {error}", path.display());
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
            cleanup(&path);
            continue;
        }

        state.blocks.drain(..count);
        state.queued_bytes -= size;
        state.inflight = 0;
        state.inflight_bytes = 0;

        if let Err(error) = written {
            failed(&mut state, count, samples.len(), &error);
        } else {
            state.disk_bytes += bytes.len() as u64;
            state.segments.push(Segment {
                path,
                bytes: bytes.len() as u64,
                first_ns: samples.first().map_or(0, |sample| sample.timestamp_ns),
                last_ns: samples.last().map_or(0, |sample| sample.timestamp_ns),
                samples: samples.len(),
            });
            if let Err(error) = prune(&mut state, MAX_BYTES.load(Relaxed).min(shared.cap_bytes)) {
                eprintln!("prune profile: {error}");
            }
        }
    }
}

fn failed(state: &mut State, blocks: usize, samples: usize, error: &std::io::Error) {
    state.dropped_blocks += blocks as u64;
    state.dropped_samples += samples as u64;
    eprintln!("profile segment write: {error}; lost {samples} samples");
}
