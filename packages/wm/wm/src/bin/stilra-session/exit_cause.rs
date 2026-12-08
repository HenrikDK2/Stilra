//! Why the compositor died by SIGKILL when nobody asked it to stop.
use std::{
    fs,
    path::{Path, PathBuf},
};

const SIGKILL: i32 = 9;

#[derive(Debug, PartialEq, Eq)]
pub enum Cause {
    /// The session cgroup's `oom_kill` counter grew while the compositor ran.
    OutOfMemory,
    /// No OOM kill was counted: RLIMIT_RTTIME on a realtime thread, or another process.
    RealtimeLimitOrExternal,
}

impl Cause {
    pub fn hint(&self) -> &'static str {
        match self {
            Self::OutOfMemory => "cgroup oom_kill counter increased: killed by the OOM killer",
            Self::RealtimeLimitOrExternal => {
                "possible RLIMIT_RTTIME (realtime main thread ran too long without blocking) \
                 or an external kill; no OOM kill was counted in the session cgroup"
            }
        }
    }
}

/// The `oom_kill` counter in the text of a cgroup v2 `memory.events` file.
pub fn oom_kills(events: &str) -> Option<u64> {
    events
        .lines()
        .find_map(|line| line.strip_prefix("oom_kill "))
        .and_then(|value| value.trim().parse().ok())
}

pub fn classify(before: Option<u64>, after: Option<u64>) -> Cause {
    match (before, after) {
        (Some(before), Some(after)) if after > before => Cause::OutOfMemory,
        _ => Cause::RealtimeLimitOrExternal,
    }
}

/// Whether the exit needs a cause hint and a crash log: SIGKILL with no shutdown requested.
pub fn unexpected_kill(signal: Option<i32>, stop_requested: bool) -> bool {
    signal == Some(SIGKILL) && !stop_requested
}

/// `memory.events` of the cgroup named by the contents of `/proc/self/cgroup`.
fn events_path(proc_cgroup: &str) -> Option<PathBuf> {
    let path = proc_cgroup
        .lines()
        .find_map(|line| line.strip_prefix("0::"))?;

    let relative = path.trim().trim_start_matches('/');

    Some(
        Path::new("/sys/fs/cgroup")
            .join(relative)
            .join("memory.events"),
    )
}

/// The OOM-kill counter of this process's cgroup, sampled before the compositor starts.
pub struct Watch {
    path: Option<PathBuf>,
    before: Option<u64>,
}

impl Watch {
    pub fn start() -> Self {
        let path = fs::read_to_string("/proc/self/cgroup")
            .ok()
            .and_then(|text| events_path(&text));
        let before = path.as_deref().and_then(read);

        Self { path, before }
    }

    pub fn cause(&self) -> Cause {
        classify(self.before, self.path.as_deref().and_then(read))
    }
}

fn read(path: &std::path::Path) -> Option<u64> {
    oom_kills(&fs::read_to_string(path).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oom_kill_counter_is_parsed() {
        let events = "low 0\nhigh 0\nmax 3\noom 2\noom_kill 1\noom_group_kill 0\n";
        assert_eq!(oom_kills(events), Some(1));
        assert_eq!(oom_kills("low 0\n"), None);
    }

    #[test]
    fn counter_growth_means_oom() {
        assert_eq!(classify(Some(1), Some(2)), Cause::OutOfMemory);
        assert_eq!(classify(Some(2), Some(2)), Cause::RealtimeLimitOrExternal);
        assert_eq!(classify(None, Some(2)), Cause::RealtimeLimitOrExternal);
        assert_eq!(classify(Some(0), None), Cause::RealtimeLimitOrExternal);
    }

    #[test]
    fn only_unrequested_sigkill_needs_a_crash_log() {
        assert!(unexpected_kill(Some(9), false));
        assert!(!unexpected_kill(Some(9), true));
        assert!(!unexpected_kill(Some(15), false));
        assert!(!unexpected_kill(None, false));
    }

    #[test]
    fn cgroup_path_comes_from_the_v2_entry() {
        let text = "12:cpu:/legacy\n0::/user.slice/session-3.scope\n";
        assert_eq!(
            events_path(text),
            Some(PathBuf::from(
                "/sys/fs/cgroup/user.slice/session-3.scope/memory.events"
            ))
        );
        assert_eq!(events_path("1:name=systemd:/x\n"), None);
    }
}
