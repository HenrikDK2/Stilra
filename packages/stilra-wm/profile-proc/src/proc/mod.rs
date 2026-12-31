//! Best-effort Linux process counters, keyed by PID and start tick.
//!
//! `samples.jsonl` rows are a contract with libs/support/trace `profile/resources/export.rs`:
//! keys and their order are part of the capture format.

pub mod cache;
mod gpu;
pub mod memory;
pub mod read;
mod smaps;

use crate::json::{Dict, Value};
use crate::obj;
use crate::session::Session;
use read::{PROC, counters, decimal, details, entries, name_of, system};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// Session process names whose PIDs identify builds in the logs.
/// Linux cuts comm to 15 bytes, so long names appear truncated.
const STILRA: [&str; 12] = [
    "stilra-wm",
    "stilra-session",
    "stilra-panel",
    "stilra-files",
    "stilra-wallpape",
    "stilra-portal",
    "stilra-osd",
    "stilra-lock",
    "stilra-screensh",
    "stilra-greeter",
    "stilra-polkit",
    "lookapp",
];

/// Keep process identities and session membership across samples.
pub struct Sampler<'a> {
    session: &'a Session,
    marker: Vec<u8>,
    wm_pid: i64,
    /// PID → (start tick, carries this display's `WAYLAND_DISPLAY`).
    members: HashMap<i64, (i64, bool)>,
    tracked: HashSet<(i64, i64)>,
    collector_pid: i64,
    pub sampled_pids: crate::metadata::Identities,
}

fn started(stat: &Dict) -> i64 {
    stat.get("started").map_or(0, Value::i)
}

impl<'a> Sampler<'a> {
    pub fn new(session: &'a Session, wm_pid: i64) -> Self {
        Self {
            session,
            marker: format!("WAYLAND_DISPLAY={}", session.display).into_bytes(),
            wm_pid,
            members: HashMap::new(),
            tracked: HashSet::new(),
            collector_pid: i64::from(std::process::id()),
            sampled_pids: crate::metadata::Identities::new(wm_pid),
        }
    }

    pub fn wm_pid(&self) -> i64 {
        self.wm_pid
    }
    fn matches(&mut self, path: &Path, pid: i64, started: i64) -> bool {
        if pid == self.wm_pid {
            return true;
        }

        if let Some((tick, matches)) = self.members.get(&pid)
            && *tick == started
        {
            return *matches;
        }

        let Ok(environ) = std::fs::read(path.join("environ")) else {
            return false;
        };

        let matches = {
            environ
                .split(|byte| *byte == 0)
                .any(|entry| entry == self.marker.as_slice())
        };
        self.members.insert(pid, (started, matches));

        matches
    }

    /// One `samples.jsonl` row: system counters and every session process.
    pub fn sample(&mut self) -> io::Result<Value> {
        self.sample_at(cache::Sample::Boundary)
    }

    pub fn sample_at(&mut self, kind: cache::Sample) -> io::Result<Value> {
        let now = stilra_sys::time::monotonic_ns();
        self.session.sample_memory()?;
        let mut selected = HashSet::new();
        let mut candidates: HashMap<i64, (PathBuf, Dict)> = HashMap::new();
        let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
        let endpoints = self.session.components();
        let wm = counters(&Path::new(PROC).join(self.wm_pid.to_string()));
        let launcher_pid = wm.map(|stat| stat.get("parent_pid").map_or(0, Value::i));
        let uid = crate::host::uid();

        for path in entries(Path::new(PROC)) {
            if !decimal(&name_of(&path))
                || !std::fs::metadata(&path).is_ok_and(|metadata| metadata.uid() == uid)
            {
                continue;
            }

            let Some(stat) = counters(&path) else {
                continue;
            };

            let Ok(pid) = name_of(&path).parse::<i64>() else {
                continue;
            };

            if pid == self.collector_pid {
                continue;
            }

            children
                .entry(stat.get("parent_pid").map_or(0, Value::i))
                .or_default()
                .push(pid);
            let launcher = Some(pid) == launcher_pid
                && stat.get("name").and_then(Value::as_str) == Some("stilra-session");
            let tick = started(&stat);

            if launcher
                || endpoints.contains_key(&pid)
                || self.tracked.contains(&(pid, tick))
                || self.matches(&path, pid, tick)
            {
                selected.insert(pid);
            }

            candidates.insert(pid, (path, stat));
        }

        self.members.retain(|pid, _| candidates.contains_key(pid));
        let mut ordered: Vec<i64> = selected.iter().copied().collect();
        ordered.sort_unstable();
        let mut queue: VecDeque<i64> = ordered.into();
        let mut processes = Vec::new();

        // A worker launched by a session process need not inherit WAYLAND_DISPLAY.
        while let Some(pid) = queue.pop_front() {
            let (path, stat) = &candidates[&pid];
            let row = details(path, stat);
            let tick = started(stat);

            if counters(path).is_none_or(|latest| started(&latest) != tick) {
                continue;
            }

            processes.push(row);
            let name = stat.get("name").and_then(Value::as_str).unwrap_or("");

            if pid == self.wm_pid
                || endpoints.contains_key(&pid)
                || STILRA.contains(&stilra_score::binary(name))
            {
                self.sampled_pids.record(name_of(path), tick);
            }

            for child in children.get(&pid).into_iter().flatten() {
                if !selected.contains(child) && started(&candidates[child].1) >= tick {
                    selected.insert(*child);
                    queue.push_back(*child);
                }
            }
        }

        self.tracked = processes
            .iter()
            .map(|row| (row["pid"].i(), row["started"].i()))
            .collect();

        let mut system = system();
        system.set(
            "cache_bytes",
            kind.bytes(|| cache::stilra_cache().and_then(|path| cache::dir_bytes(&path))),
        );
        let end = stilra_sys::time::monotonic_ns();
        Ok(obj! {
            "mono_ns" => now, "system" => system, "processes" => processes,
            "sample_end_mono_ns" => end,
        })
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn retry_membership_and_measure_empty_descriptors() {
    let stage =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".member-").unwrap();
    let path = stage.path();
    let session = Session::with("wl".into(), "/tmp".into()).unwrap();
    let mut sampler = Sampler::new(&session, 1);
    assert!(!sampler.matches(path, 2, 7));
    std::fs::write(path.join("environ"), b"WAYLAND_DISPLAY=wl\0").unwrap();
    assert!(sampler.matches(path, 2, 7));
    assert!(details(path, &Dict::new())["fds"].is_null());
    std::fs::create_dir(path.join("fd")).unwrap();
    assert_eq!(details(path, &Dict::new())["fds"], Value::Int(0));
}
