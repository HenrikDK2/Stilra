//! Per-process memory of a sandbox: the rows of the RAM bench (`smaps_rollup` and `status`).
//!
//! Row keys match the retired `bench_proc_memory.py` so old snapshots stay comparable:
//! `pid name arguments state pss private_dirty uss rss peak_rss anon_pss file_pss shmem_pss
//! heap_pss drm_fdinfo`; a process that denies `smaps_rollup` carries `rss peak_rss smaps`.

use crate::sandbox::processes_in;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Processes the bench reports (everything else in the sandbox is harness plumbing).
pub const COMPONENTS: &[&str] = &[
    "wm",
    "wm-portal",
    "wallpaper",
    "panel",
    "osd",
    "lock",
    "stilra-greeter",
    "stilra-polkit",
    "stilra-session",
    "stilra-notify",
    "files",
    "screenshot",
    "foot",
    "Xwayland",
    "dbus-daemon",
    "pipewire",
    "wireplumber",
    "xdg-desktop-portal",
    "xdg-permission-store",
];

/// One component process, sizes in kB.
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub pid: u32,
    pub name: String,
    pub arguments: Vec<String>,
    pub state: String,
    pub pss: u64,
    pub private_dirty: u64,
    pub uss: u64,
    pub rss: u64,
    pub peak_rss: u64,
    pub anon_pss: u64,
    pub file_pss: u64,
    pub shmem_pss: u64,
    pub heap_pss: u64,
    /// Set when `smaps_rollup` was unreadable (credential agents disable it).
    pub smaps_denied: bool,
}

/// `Key: value kB` lines of a `/proc` file as a map.
pub fn fields(path: &Path) -> std::io::Result<BTreeMap<String, u64>> {
    let text = fs::read_to_string(path)?;

    Ok(text
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            let number = value.split_whitespace().next()?.parse().ok()?;
            Some((key.to_owned(), number))
        })
        .collect())
}

/// `Pss` summed over the `[heap]` mapping of `smaps`.
fn heap_pss(pid: u32) -> u64 {
    let text = fs::read_to_string(format!("/proc/{pid}/smaps")).unwrap_or_default();
    let mut in_heap = false;
    let mut total = 0;

    for line in text.lines() {
        let header = line
            .split_whitespace()
            .next()
            .is_some_and(|first| first.contains('-') && !first.ends_with(':'));

        if header {
            in_heap = line.ends_with("[heap]");
        } else if in_heap && line.starts_with("Pss:") {
            total += line
                .split_whitespace()
                .nth(1)
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0);
        }
    }

    total
}

fn row(pid: u32, detailed: bool) -> Option<Row> {
    let proc = format!("/proc/{pid}");
    let status = fields(Path::new(&format!("{proc}/status"))).ok()?;
    let cmdline = fs::read(format!("{proc}/cmdline")).ok()?;
    let mut argv = cmdline.split(|byte| *byte == 0);
    let first = String::from_utf8_lossy(argv.next()?).into_owned();
    let name = Path::new(&first)
        .file_name()?
        .to_string_lossy()
        .trim_start_matches('.')
        .trim_end_matches("-wrapped")
        .to_owned();

    if !COMPONENTS.contains(&name.as_str()) || !status.contains_key("VmRSS") {
        return None;
    }

    let stat = fs::read_to_string(format!("{proc}/stat")).ok()?;
    let state = stat
        .rsplit_once(')')?
        .1
        .split_whitespace()
        .next()?
        .to_owned();
    let arguments = argv
        .filter(|arg| !arg.is_empty())
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect();
    let mut row = Row {
        pid,
        name,
        arguments,
        state,
        rss: status["VmRSS"],
        peak_rss: status.get("VmHWM").copied().unwrap_or(0),
        ..Row::default()
    };

    match fields(Path::new(&format!("{proc}/smaps_rollup"))) {
        Ok(rollup) => {
            let get = |key: &str| rollup.get(key).copied().unwrap_or(0);
            row.rss = get("Rss");
            row.pss = get("Pss");
            row.private_dirty = get("Private_Dirty");
            row.uss = get("Private_Clean") + get("Private_Dirty");
            row.anon_pss = get("Pss_Anon");
            row.file_pss = get("Pss_File");
            row.shmem_pss = get("Pss_Shmem");

            if detailed {
                row.heap_pss = heap_pss(pid);
            }
        }
        Err(_) => row.smaps_denied = true,
    }

    Some(row)
}

/// Component rows of the sandbox in pid namespace `namespace`, sorted by name then pid.
pub fn snapshot(namespace: u64, detailed: bool) -> Vec<Row> {
    let mut rows: Vec<Row> = processes_in(namespace)
        .into_iter()
        .filter_map(|pid| row(pid, detailed))
        .collect();
    rows.sort_by(|left, right| (&left.name, left.pid).cmp(&(&right.name, right.pid)));

    rows
}

/// Peak of each size over a run of cheap samples, per process.
pub fn record_peak(peaks: &mut BTreeMap<u32, Row>, rows: &[Row]) {
    for sample in rows {
        let peak = peaks.entry(sample.pid).or_insert_with(|| Row {
            pid: sample.pid,
            name: sample.name.clone(),
            arguments: sample.arguments.clone(),
            ..Row::default()
        });
        peak.pss = peak.pss.max(sample.pss);
        peak.private_dirty = peak.private_dirty.max(sample.private_dirty);
        peak.uss = peak.uss.max(sample.uss);
        peak.rss = peak.rss.max(sample.rss);
        peak.peak_rss = peak.peak_rss.max(sample.peak_rss);
    }
}
