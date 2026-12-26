//! CPU and wakeups of the panel and its fixture daemons per phase, read from procfs at the phase
//! edges like the compositor's own CPU. Wakeups sum voluntary context switches across threads
//! with matching identities at both edges.

use super::Phase;
use crate::proc::{Switches, process_cpu_time};
use std::fs;

pub(super) type Peers = Vec<(&'static str, u32)>;

pub(super) struct Counters {
    cpu_ns: Option<u64>,
    switches: Option<Switches>,
}

/// One process's use during a phase; `None` when a counter was unavailable at either edge.
pub(super) struct Use {
    pub name: &'static str,
    pub cpu_ns: Option<u64>,
    pub wakeups: Option<i64>,
}

pub(super) fn read(peers: &Peers) -> Vec<Counters> {
    peers
        .iter()
        .map(|(_, pid)| Counters {
            cpu_ns: process_cpu_time(*pid).ok(),
            switches: Switches::read(*pid).ok(),
        })
        .collect()
}

pub(super) fn used(peers: &Peers, before: &[Counters], after: &[Counters]) -> Vec<Use> {
    peers
        .iter()
        .zip(before.iter().zip(after))
        .map(|((name, _), (before, after))| Use {
            name,
            cpu_ns: after
                .cpu_ns
                .zip(before.cpu_ns)
                .and_then(|(a, b)| a.checked_sub(b)),
            wakeups: after
                .switches
                .as_ref()
                .zip(before.switches.as_ref())
                .and_then(|(a, b)| a.since(b)),
        })
        .collect()
}

/// The child of `parent` whose command name is `name`: the panel the compositor launched.
pub(super) fn child(parent: u32, name: &str) -> Option<u32> {
    fs::read_dir("/proc").ok()?.flatten().find_map(|entry| {
        let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
        let stat = fs::read_to_string(entry.path().join("stat")).ok()?;
        let (command, rest) = stat.split_once(" (")?.1.rsplit_once(") ")?;
        let owner: u32 = rest.split_whitespace().nth(1)?.parse().ok()?;

        (owner == parent && command == name).then_some(pid)
    })
}

/// Markdown rows below the phase table; empty without any peer.
pub(super) fn table(phases: &[Phase]) -> Vec<String> {
    if phases.iter().all(|phase| phase.peers.is_empty()) {
        return Vec::new();
    }
    let mut rows = vec![
        "\nPanel and fixture daemons per phase. Wakeups are voluntary context switches. A dash means unavailable.\n".into(),
        "| phase | process | CPU s | % core | wakeups/s |".into(),
        "|---|---|---:|---:|---:|".into(),
    ];

    for phase in phases {
        let wall = (phase.window.end - phase.window.start) as f64 / 1e9;

        for peer in &phase.peers {
            let cpu = peer.cpu_ns.map(|ns| ns as f64 / 1e9);
            rows.push(format!(
                "| {} | {} | {} | {} | {} |",
                phase.name,
                peer.name,
                cpu.map_or("-".into(), |s| format!("{s:.2}")),
                cpu.map_or("-".into(), |s| format!("{:.1}", 100.0 * s / wall)),
                peer.wakeups
                    .map_or("-".into(), |n| format!("{:.1}", n as f64 / wall))
            ));
        }
    }

    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_lookup_matches_parent_and_command_name() {
        // The command name is the executable's file name; a link gives this test its own.
        let scratch = crate::fixture_io::Scratch::new("peers-").unwrap();
        let probe = scratch.path().join("peerprobe");
        let sleep = std::env::var_os("PATH")
            .and_then(|paths| {
                std::env::split_paths(&paths)
                    .map(|dir| dir.join("sleep"))
                    .find(|candidate| candidate.is_file())
            })
            .expect("sleep is on PATH");
        std::os::unix::fs::symlink(sleep, &probe).unwrap();
        let me = std::process::id();
        let mut sleeper = std::process::Command::new(&probe).arg("5").spawn().unwrap();
        let comm = format!("/proc/{}/comm", sleeper.id());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        let ready = loop {
            if fs::read_to_string(&comm).is_ok_and(|name| name.trim() == "peerprobe") {
                break true;
            }
            if std::time::Instant::now() >= deadline {
                break false;
            }

            std::thread::sleep(std::time::Duration::from_millis(1));
        };

        let found = child(me, "peerprobe");
        let missing = child(me, "no-such-command");
        let _ = sleeper.kill();
        let _ = sleeper.wait();
        assert!(ready, "fixture did not publish its executable name");
        assert_eq!(found, Some(sleeper.id()));
        assert_eq!(missing, None);
    }

    #[test]
    fn deltas_are_per_process_and_missing_edges_stay_unavailable() {
        let peers: Peers = vec![("a", 1), ("b", 2)];
        let counters = |cpu| Counters {
            cpu_ns: cpu,
            switches: None,
        };
        let before = [counters(Some(10)), counters(None)];
        let after = [counters(Some(40)), counters(Some(7))];
        let used = used(&peers, &before, &after);
        assert_eq!((used[0].cpu_ns, used[0].wakeups), (Some(30), None));
        assert_eq!((used[1].cpu_ns, used[1].wakeups), (None, None));
    }
}
