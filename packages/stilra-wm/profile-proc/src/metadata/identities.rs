//! Correlate diagnostics with sampled process lifetimes, including processes
//! that have already exited when the report is assembled.
use crate::proc::read::{PROC, counters};
use std::{collections::HashMap, path::Path};

pub struct Identities {
    wm: String,
    boot: Option<u64>,
    starts: HashMap<String, Option<u64>>,
}

impl Identities {
    pub fn new(wm: i64) -> Self {
        // procfs publishes boot time in whole wall seconds. Round process
        // start down too so early startup rows are never lost to rounding.
        let boot = std::fs::read_to_string("/proc/stat").ok().and_then(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("btime ")?.parse().ok())
        });
        let wm = wm.to_string();
        let ticks = counters(&Path::new(PROC).join(&wm)).and_then(|s| s.get("started")?.as_i64());
        let mut ids = Self {
            wm: wm.clone(),
            boot,
            starts: HashMap::new(),
        };
        ids.record(wm, ticks.unwrap_or(0));
        ids
    }
    pub fn record(&mut self, pid: String, ticks: i64) {
        let since = self
            .boot
            .and_then(|boot| boot.checked_add(u64::try_from(ticks / crate::host::TICKS).ok()?));
        self.starts.insert(pid, since);
    }
    pub fn accepts(&self, pid: &str, component: &str, stamp: &str) -> bool {
        let Some(start) = self.starts.get(pid) else {
            return false;
        };
        if (component == "wm") != (pid == self.wm) {
            return false;
        }

        let wall = stamp
            .strip_prefix("wall=")
            .and_then(|s| s.split('.').next()?.parse::<u64>().ok());
        match (start, wall) {
            (Some(since), Some(at)) => at >= *since,
            _ => true,
        }
    }

    #[cfg(test)]
    pub(super) fn fixture() -> Self {
        Self {
            wm: "10".into(),
            boot: Some(100),
            starts: HashMap::from([("10".into(), None)]),
        }
    }
}

#[test]
fn lifetime_and_role_filter_retained_rows_when_startup_has_rotated_away() {
    let mut ids = Identities::fixture();
    ids.record("10".into(), 200 * crate::host::TICKS);
    ids.record("11".into(), 201 * crate::host::TICKS);
    assert!(!ids.accepts("10", "wm", "wall=299.99"));
    assert!(ids.accepts("10", "wm", "wall=300.01"));
    assert!(!ids.accepts("10", "files", "wall=301"));
    assert!(!ids.accepts("11", "wm", "wall=301"));
    assert!(ids.accepts("11", "files", "wall=301"));
    assert!(!ids.accepts("11", "files", "wall=300"));
}
