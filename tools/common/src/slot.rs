//! Claim a pinned CPU slot so benchmarks can run at once (bench_slot.py port).
//!
//! A slot is one physical core with its SMT siblings; the first two cores stay free for the
//! desktop. A bench holds per-slot lock files for its whole life and pins itself with `taskset`;
//! children inherit the pin. `WM_BENCH_SLOT=<n>` claims slot n, unset takes the first free slot
//! that no earlier request needs. Lock and queue file names match the Python runner so old and
//! new runners coexist.

use crate::Result;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LEGACY_CORES_PER_SLOT: usize = 2;
const ACTIVE: &str = "WM_BENCH_SLOT_ACTIVE";
const SELECTOR: &str = "WM_BENCH_SLOT";

/// Open lock files; dropping one would release it, so they live until the process exits.
static HELD: Mutex<Vec<File>> = Mutex::new(Vec::new());

fn lock_directory() -> String {
    std::env::var("WM_BENCH_LOCK_DIR").unwrap_or_else(|_| "/tmp".into())
}

/// Parse a kernel CPU list such as `0,8` or `4-7,12-15`.
pub fn parse_cpu_list(text: &str) -> BTreeSet<usize> {
    let mut cpus = BTreeSet::new();

    for part in text.trim().split(',').filter(|p| !p.is_empty()) {
        let (low, high) = part.split_once('-').unwrap_or((part, part));

        if let (Ok(low), Ok(high)) = (low.parse::<usize>(), high.parse::<usize>()) {
            cpus.extend(low..=high);
        }
    }

    cpus
}

pub fn format_cpu_list(cpus: &BTreeSet<usize>) -> String {
    cpus.iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// Every physical core, lowest first, as the set of its logical CPUs.
fn physical_cores() -> Vec<BTreeSet<usize>> {
    let mut cores: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();

    for cpu in fs::read_dir("/sys/devices/system/cpu")
        .into_iter()
        .flatten()
        .flatten()
    {
        let path = cpu.path().join("topology/thread_siblings_list");

        if let Ok(text) = fs::read_to_string(path) {
            let siblings = parse_cpu_list(&text);

            if let Some(first) = siblings.iter().next().copied() {
                cores.insert(first, siblings);
            }
        }
    }

    cores.into_values().collect()
}

/// The CPUs the process may use, from its inherited affinity mask.
fn allowed_cpus() -> Result<BTreeSet<usize>> {
    let status = fs::read_to_string("/proc/self/status").map_err(|e| e.to_string())?;
    let list = status
        .lines()
        .find_map(|line| line.strip_prefix("Cpus_allowed_list:"))
        .ok_or("no Cpus_allowed_list")?;

    Ok(parse_cpu_list(list))
}

/// Give each core after the first two its own slot, preserving slot ids across runners.
fn slots(allowed: &BTreeSet<usize>, cores: &[BTreeSet<usize>]) -> BTreeMap<usize, BTreeSet<usize>> {
    let count = (cores.len() / LEGACY_CORES_PER_SLOT).saturating_sub(1);
    let first = cores.len() - count * LEGACY_CORES_PER_SLOT;
    let mut result = BTreeMap::new();
    let order = cores[first.min(cores.len())..]
        .iter()
        .chain(cores.iter().take(first).skip(1));

    for (index, siblings) in order.enumerate() {
        if cores.iter().take(2).any(|core| core == siblings) {
            continue;
        }

        let cpus: BTreeSet<usize> = siblings.intersection(allowed).copied().collect();

        if !cpus.is_empty() {
            result.insert(index, cpus);
        }
    }

    result
}

enum Lock {
    Exclusive,
    Shared,
}

/// Open `path` and try to lock it without blocking; `None` when another process holds it.
fn try_lock(path: &str, kind: Lock) -> Result<Option<File>> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .read(true)
        .open(path);
    let file = file.map_err(|e| format!("{path}: {e}"))?;

    let result = match kind {
        Lock::Exclusive => file.try_lock(),
        Lock::Shared => file.try_lock_shared(),
    };

    match result {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(format!("{path}: {e}")),
    }
}

fn blocking_lock(path: &str) -> Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .read(true)
        .open(path);
    let file = file.map_err(|e| format!("{path}: {e}"))?;
    file.lock().map_err(|e| format!("{path}: {e}"))?;

    Ok(file)
}

fn try_claim(candidates: &[usize]) -> Result<Option<usize>> {
    let dir = lock_directory();

    for &index in candidates {
        // perf-ok: per-item string, count bounded by the input list
        let legacy = format!("{dir}/wm-bench-slot-{}.lock", index / LEGACY_CORES_PER_SLOT);

        let Some(group) = try_lock(&legacy, Lock::Shared)? else {
            continue;
        };

        if let Some(slot) = try_lock(
            &format!("{dir}/wm-bench-pair-{index}.lock"),
            Lock::Exclusive,
        )? {
            HELD.lock()
                .map_err(|e| e.to_string())?
                .extend([group, slot]);

            return Ok(Some(index));
        }
    }

    Ok(None)
}

/// Candidates not needed by an earlier queued request; stale tickets are reaped.
fn eligible(own: &str, candidates: &[usize]) -> Result<Vec<usize>> {
    let queue = format!("{}/wm-bench-slot-queue", lock_directory());
    let mut entries: Vec<(u64, String)> = fs::read_dir(&queue)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter_map(|e| {
            Some((
                e.file_name().to_str()?.parse().ok()?,
                e.path().to_str()?.to_owned(),
            ))
        })
        .collect();
    entries.sort_unstable();
    let mut blocked = BTreeSet::new();

    for (_, path) in entries {
        if path == own {
            return Ok(candidates
                .iter()
                .copied()
                .filter(|i| !blocked.contains(i))
                .collect());
        }

        if try_lock(&path, Lock::Exclusive)?.is_some() {
            let _ = fs::remove_file(&path);
            continue;
        }

        let text = fs::read_to_string(&path).unwrap_or_default();
        let mut words = text.split_whitespace();

        let Some(pid) = words.next() else { continue };

        if !fs::exists(format!("/proc/{pid}")).unwrap_or(false) {
            let _ = fs::remove_file(&path);
            continue;
        }

        blocked.extend(words.filter_map(|w| w.parse::<usize>().ok()));
    }

    Err("benchmark ticket disappeared".into())
}

/// Reserve a FIFO position; the kernel drops the ticket lock on process death.
fn ticket(candidates: &[usize]) -> Result<(String, File)> {
    let dir = lock_directory();
    let _queue = blocking_lock(&format!("{dir}/wm-bench-queue.lock"))?;
    let queue = format!("{dir}/wm-bench-slot-queue");
    fs::create_dir_all(&queue).map_err(|e| e.to_string())?;
    let last = fs::read_dir(&queue)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    let path = format!("{queue}/{}", last + 1);
    let mut owner = try_lock(&path, Lock::Exclusive)?.ok_or("fresh ticket is locked")?;
    let requested: Vec<String> = candidates.iter().map(usize::to_string).collect();
    std::io::Write::write_all(
        &mut owner,
        format!("{} {}\n", std::process::id(), requested.join(" ")).as_bytes(),
    )
    .map_err(|e| e.to_string())?;

    Ok((path, owner))
}

fn claim_queued(candidates: &[usize]) -> Result<(usize, f64)> {
    let start = Instant::now();
    let (own, owner) = ticket(candidates)?;
    let mut announced = false;
    let dir = lock_directory();

    let result = loop {
        let guard = blocking_lock(&format!("{dir}/wm-bench-queue.lock"))?;
        let choices = eligible(&own, candidates)?;
        let claimed = try_claim(&choices)?;
        drop(guard);

        if let Some(index) = claimed {
            break index;
        }

        if !announced {
            eprintln!("bench pid {} queued for slot", std::process::id());
            announced = true;
        }

        std::thread::sleep(Duration::from_millis(50));
    };

    let _guard = blocking_lock(&format!("{dir}/wm-bench-queue.lock"))?;
    let _ = fs::remove_file(&own);
    drop(owner);

    Ok((result, start.elapsed().as_secs_f64()))
}

/// Claim a slot and pin to it. Call after builds, before the compositor starts.
///
/// Idempotent: a bench started by another bench inherits the parent's claim.
pub fn claim() -> Result<()> {
    if !matches!(std::env::var(ACTIVE).as_deref(), Err(_) | Ok("" | "none")) {
        return Ok(());
    }

    let allowed = allowed_cpus()?;
    let available = slots(&allowed, &physical_cores());

    let candidates: Vec<usize> = match std::env::var(SELECTOR).unwrap_or_default().as_str() {
        "" => available.keys().copied().collect(),
        text => {
            let choice: usize = text.parse().map_err(|_| {
                format!("invalid benchmark slot {text:?}; use a numeric slot or unset {SELECTOR}")
            })?;

            if !available.contains_key(&choice) {
                return Err(format!(
                    "bench slot {choice} unavailable in current CPU affinity"
                ));
            }

            vec![choice]
        }
    };

    if candidates.is_empty() {
        return Err("no CPU slots in current affinity; use sandbox --bench on the host".into());
    }

    let (index, waited) = claim_queued(&candidates)?;
    let cpus = format_cpu_list(&available[&index]);
    pin(&cpus)?;
    ACTIVE_SLOT.set(index).ok();
    eprintln!("bench slot {index}: cpus {cpus}, waited {waited:.3}s");

    Ok(())
}

/// Slot index claimed by this process, exported to child processes as `WM_BENCH_SLOT_ACTIVE`.
pub static ACTIVE_SLOT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

/// Apply the claimed slot to a child's environment so nested benches skip claiming.
pub fn mark_child(command: &mut Command) {
    if let Some(slot) = ACTIVE_SLOT.get() {
        command.env(ACTIVE, slot.to_string());
    }
}

fn pin(cpus: &str) -> Result<()> {
    let status = Command::new("taskset")
        .args(["-cp", cpus, &std::process::id().to_string()])
        .stdout(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("taskset: {e}"))?;

    status
        .success()
        .then_some(())
        .ok_or_else(|| "taskset failed to pin".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[usize]) -> BTreeSet<usize> {
        items.iter().copied().collect()
    }

    #[test]
    fn cpu_lists_round_trip() {
        assert_eq!(
            parse_cpu_list("4-7,12-15"),
            set(&[4, 5, 6, 7, 12, 13, 14, 15])
        );
        assert_eq!(format_cpu_list(&set(&[0, 8])), "0,8");
    }

    #[test]
    fn slots_skip_the_first_two_cores() {
        let cores: Vec<_> = (0..6).map(|i| set(&[i, i + 6])).collect();
        let allowed: BTreeSet<usize> = (0..12).collect();
        let found = slots(&allowed, &cores);

        assert_eq!(found.len(), 4);
        assert!(
            found
                .values()
                .all(|cpus| !cpus.contains(&0) && !cpus.contains(&1))
        );
    }

    #[test]
    fn small_machine_has_no_slot() {
        let cores: Vec<_> = (0..4).map(|i| set(&[i])).collect();
        assert_eq!(slots(&set(&[0, 1, 2, 3]), &cores).len(), 2);
        assert!(slots(&set(&[0, 1]), &cores).is_empty());
    }
}
