//! Proprietary NVIDIA exposes no standard device-wide utilization in DRM.
//! One optional read-only query covers all cards. Poll on the refresh worker
//! so neither a slow command nor an absent driver holds up the next snapshot.
use super::{GpuSample, Path};
use std::{
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use stilra_sys::time::monotonic_ns;
use stilra_sys_proc::process_output::run_timeout;

const INTERVAL_NS: u64 = 4_000_000_000;
const QUERY: &str = "--query-gpu=pci.bus_id,name,utilization.gpu,utilization.memory,memory.used,memory.total,temperature.gpu,clocks.current.graphics,clocks.current.memory,power.draw";

#[derive(Default)]
pub(super) struct Query {
    state: Arc<Mutex<State>>,
    started: Option<u64>,
    latest: String,
}

#[derive(Default)]
struct State {
    pending: Option<Job>,
    closed: bool,
}

struct Job {
    cancel: Arc<AtomicBool>,
    worker: JoinHandle<Option<String>>,
}

impl Job {
    fn start(command: Command) -> Option<Self> {
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let worker = thread::Builder::new()
            .name("task-gpu".into())
            .spawn(move || {
                // The UI can pause indefinitely. Always drain and reap independently
                // of the next sample, with a bounded capture and a deadline.
                let (status, bytes) = run_timeout(
                    command,
                    Duration::from_secs(2),
                    || stop.load(Ordering::Relaxed),
                    64 * 1024,
                )
                .ok()?;
                if !status.success() || stop.load(Ordering::Relaxed) {
                    return None;
                }
                String::from_utf8(bytes).ok()
            })
            .ok()?;
        Some(Self { cancel, worker })
    }
}

struct Shutdown(Arc<Mutex<State>>);

impl Drop for Shutdown {
    fn drop(&mut self) {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state.closed = true;
        if let Some(job) = state.pending.take() {
            job.cancel.store(true, Ordering::Relaxed);
            if job.worker.join().is_err() {
                stilra_log::warn!("task-gpu", "nvidia-smi worker panicked during shutdown");
            }
        }
    }
}

impl Query {
    pub(super) fn shutdown_guard(&self) -> impl Drop + use<> {
        Shutdown(self.state.clone())
    }

    pub(super) fn sample(&mut self, cards: &mut [GpuSample], asleep: bool) {
        let _stall = stilra_log::StallGuard::start("task-gpu", "nvidia_sample", 250);
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.closed {
            return;
        }
        let inactive = asleep || !cards.iter().any(|card| card.driver == "nvidia");
        if let Some(job) = state.pending.take() {
            if inactive {
                job.cancel.store(true, Ordering::Relaxed);
            }
            if job.worker.is_finished() {
                let result = job.worker.join().ok().flatten();
                self.latest = result
                    .filter(|_| !job.cancel.load(Ordering::Relaxed))
                    .unwrap_or_default();
            } else {
                state.pending = Some(job);
            }
        }
        if inactive {
            self.latest.clear();
            return;
        }
        let now = monotonic_ns();
        let elapsed = self
            .started
            .map_or(u64::MAX, |start| now.saturating_sub(start));
        if elapsed >= INTERVAL_NS && state.pending.is_none() {
            self.started = Some(now);
            state.pending = command(cards).and_then(Job::start);
            if state.pending.is_none() || elapsed > INTERVAL_NS * 2 {
                self.latest.clear();
            }
        }
        apply(&self.latest, cards);
    }
}

fn nvidia_ids(cards: &[GpuSample]) -> std::collections::HashSet<&str> {
    cards
        .iter()
        .filter(|card| card.driver == "nvidia")
        .map(|card| card.id.as_str())
        .collect()
}

fn command(cards: &[GpuSample]) -> Option<Command> {
    let binary = [
        "/run/current-system/sw/bin/nvidia-smi",
        "/run/opengl-driver/bin/nvidia-smi",
        "/usr/bin/nvidia-smi",
    ]
    .into_iter()
    .find(|binary| Path::new(binary).is_file())?;
    // NVML initialization may touch other GPUs. Also skip the query when
    // the kernel driver owns an adapter without a known active DRM node.
    let ids = nvidia_ids(cards);
    for entry in std::fs::read_dir("/proc/driver/nvidia/gpus").ok()? {
        let name = entry.ok()?.file_name();
        if !ids.contains(name.to_str()?) {
            return None;
        }
    }
    let mut command = Command::new(binary);
    command
        .args([QUERY, "--format=csv,noheader,nounits"])
        .env("LC_ALL", "C");
    Some(command)
}

fn apply(text: &str, cards: &mut [GpuSample]) {
    for line in text.lines() {
        let values = line.split(',').map(str::trim).collect::<Vec<_>>();
        let [
            id,
            name,
            busy,
            controller,
            used,
            total,
            temperature,
            clock,
            memory_clock,
            watts,
        ] = values.as_slice()
        else {
            continue;
        };
        // nvidia-smi pads the PCI domain to eight hex digits, sysfs to four.
        let id = id
            .strip_prefix("0000")
            .filter(|_| id.len() == 16)
            .unwrap_or(id);
        let Some(card) = cards
            .iter_mut()
            .find(|card| card.driver == "nvidia" && id.eq_ignore_ascii_case(&card.id))
        else {
            continue;
        };
        if !name.is_empty() && *name != "[N/A]" {
            card.name = (*name).to_owned();
        }
        card.utilization = scalar(busy).filter(|v| *v <= 100.0).or(card.utilization);
        card.engine(
            "Memory controller",
            scalar(controller).filter(|v| *v <= 100.0),
        );
        card.vram_used = bytes(used).or(card.vram_used);
        card.vram_total = bytes(total).filter(|v| *v != 0).or(card.vram_total);
        card.temperature = card.temperature.or_else(|| scalar(temperature));
        card.mhz = card.mhz.or_else(|| scalar(clock));
        card.memory_mhz = card.memory_mhz.or_else(|| scalar(memory_clock));
        card.watts = card.watts.or_else(|| scalar(watts));
    }
}

fn scalar(value: &str) -> Option<f64> {
    value
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
}

fn bytes(value: &str) -> Option<u64> {
    value.parse::<u64>().ok()?.checked_mul(1024 * 1024)
}

#[test]
fn matches_pci_domains_and_handles_missing_fields_without_losing_other_cards() {
    let card = |id: &str| GpuSample {
        id: id.into(),
        driver: "nvidia".into(),
        ..GpuSample::default()
    };
    let mut cards = [card("0000:03:00.0"), card("0000:0a:00.0")];
    apply(
        "00000000:0A:00.0, NVIDIA B, 39, 12, 1500, 16384, 48, 1700, 4500, 102.5\n00000000:03:00.0, NVIDIA A, [N/A], 101, 0, N/A, NaN, 0, -1, inf",
        &mut cards,
    );
    assert_eq!(cards[0].utilization, None);
    assert!(cards[0].engines.is_empty());
    assert_eq!(cards[0].vram_used, Some(0));
    assert_eq!(cards[0].vram_total, None);
    assert_eq!(cards[0].watts, None);
    assert_eq!(cards[1].utilization, Some(39.0));
    assert_eq!(cards[1].vram_total, Some(16 << 30));
    assert_eq!(cards[1].watts, Some(102.5));
    assert_eq!(cards[1].engines[0].1, Some(12.0));
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn command_is_reaped_without_another_poll() {
    let mut command = Command::new("sh");
    command.args(["-c", "printf ready"]);
    let job = Job::start(command).unwrap();
    assert_eq!(job.worker.join().unwrap().as_deref(), Some("ready"));
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn closing_the_window_cancels_the_helper_and_blocks_late_requests() {
    let query = Query::default();
    let guard = query.shutdown_guard();
    let mut command = Command::new("sleep");
    command.arg("30");
    query.state.lock().unwrap().pending = Some(Job::start(command).unwrap());
    drop(guard);
    let state = query.state.lock().unwrap();
    assert!(state.closed);
    assert!(state.pending.is_none());
}

#[test]
fn only_known_nvidia_slots_are_safe_to_query() {
    let cards = [
        ("nvidia", "A"),
        ("amdgpu", "B"),
        ("nvidia", "C"),
        ("nvidia", "A"),
    ]
    .map(|(driver, id)| GpuSample {
        driver: driver.into(),
        id: id.into(),
        ..Default::default()
    });
    let ids = nvidia_ids(&cards);
    assert_eq!(ids, std::collections::HashSet::from(["A", "C"]));
    assert!(!ids.contains("B") && !ids.contains("a"));
}
