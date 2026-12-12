use super::{Counters, Key, Process, Scope};
use std::{borrow::Cow, collections::HashSet, fs::File, io::Read, os::fd::AsRawFd, path::Path};
use stilra_desktop::Applications;

/// Use launcher metadata only as a display heuristic, never for authorization.
pub(super) fn applications() -> HashSet<String> {
    let mut names = HashSet::new();
    for entry in Applications::installed().visible() {
        let command = entry.command(&[]);
        let executable = command
            .as_ref()
            .and_then(|words| Path::new(words.first()?).file_name()?.to_str());
        let wrapped = executable.map(|name| format!(".{name}-wrapped"));
        for name in [
            executable,
            wrapped.as_deref(),
            entry.startup_wm_class.as_deref(),
            entry.id.rsplit('.').next(),
        ]
        .into_iter()
        .flatten()
        {
            // Linux task names are truncated to TASK_COMM_LEN - 1 bytes.
            names.insert(
                String::from_utf8_lossy(&name.as_bytes()[..name.len().min(15)])
                    .to_ascii_lowercase(),
            );
        }
    }
    names
}

pub(super) fn read(
    pid: u32,
    owner: u32,
    applications: &HashSet<String>,
    buffer: &mut Vec<u8>,
) -> Option<(Process, Counters)> {
    let directory = File::open(format!("/proc/{pid}")).ok()?;
    // Pin the proc directory across reads. If the task exits, a recycled PID
    // cannot supply another process's UID or counters for this observation.
    let path = format!("/proc/self/fd/{}", directory.as_raw_fd());
    let path = Path::new(&path);
    let (uid, memory) = owner_and_memory(&contents(path, "status", buffer)?)?;
    let bytes = if uid == owner || owner == 0 {
        contents(path, "io", buffer).and_then(|text| io_bytes(&text))
    } else {
        None
    };
    let text = contents(path, "stat", buffer)?;
    let stat = parse_stat(&text)?;
    if stat.key.pid != pid {
        return None;
    }
    let scope = if uid != owner || pid == 1 || stat.kernel {
        Scope::System
    } else if pid == std::process::id() || applications.contains(&stat.name.to_ascii_lowercase()) {
        Scope::Application
    } else {
        Scope::Background
    };
    let counters = Counters {
        ticks: stat.ticks,
        bytes,
    };
    let row = Process {
        key: stat.key,
        uid,
        name: stat
            .name
            .chars()
            .map(|ch| match ch {
                // A task controls comm. Keep it on one line and prevent it
                // from reordering the PID or other adjacent detail text.
                '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => ' ',
                ch if ch.is_control() => ' ',
                ch => ch,
            })
            .collect(),
        status: state_label(stat.state),
        nice: stat.nice,
        threads: stat.threads,
        cpu: None,
        memory,
        disk: None,
        network: None,
        scope,
    };
    Some((row, counters))
}

fn contents<'a>(path: &Path, file: &str, buffer: &'a mut Vec<u8>) -> Option<Cow<'a, str>> {
    buffer.clear();
    File::open(path.join(file)).ok()?.read_to_end(buffer).ok()?;
    Some(String::from_utf8_lossy(buffer))
}

struct Stat<'a> {
    key: Key,
    name: &'a str,
    kernel: bool,
    state: char,
    nice: i32,
    threads: u32,
    ticks: u64,
}

/// Parse the same process identity during sampling and before acting on a task.
pub fn stat_identity(stat: &str) -> Option<(Key, &str, char)> {
    let info = parse_stat(stat)?;
    Some((info.key, info.name, info.state))
}

fn parse_stat(text: &str) -> Option<Stat<'_>> {
    // proc_pid_stat(5): comm can itself contain spaces, ')' and newlines.
    let (pid, rest) = text.split_once(" (")?;
    let (name, rest) = rest.rsplit_once(") ")?;
    let mut fields = rest.split_ascii_whitespace();
    let state = fields.next()?.parse().ok()?; // 3
    let flags: u64 = fields.nth(5)?.parse().ok()?; // 9
    let user: u64 = fields.nth(4)?.parse().ok()?; // 14
    let system = fields.next()?.parse().ok()?; // 15
    let nice = fields.nth(3)?.parse().ok()?; // 19
    let threads = fields.next()?.parse().ok()?; // 20
    let start_ticks = fields.nth(1)?.parse().ok()?; // 22
    Some(Stat {
        key: Key {
            pid: pid.parse().ok()?,
            start_ticks,
        },
        name,
        kernel: flags & 0x0020_0000 != 0, // PF_KTHREAD
        state,
        nice,
        threads,
        ticks: user.checked_add(system)?,
    })
}

fn state_label(state: char) -> &'static str {
    match state {
        'R' => "Running",
        'S' => "Sleeping",
        'D' => "Waiting",
        'T' => "Suspended",
        't' => "Tracing stop",
        'Z' => "Zombie",
        'X' | 'x' => "Dead",
        'I' => "Idle",
        'P' => "Parked",
        _ => "Unknown",
    }
}

fn owner_and_memory(text: &str) -> Option<(u32, u64)> {
    let mut uid = None;
    for line in text.lines() {
        if let Some(values) = line.strip_prefix("Uid:") {
            uid = values.split_ascii_whitespace().nth(1)?.parse().ok();
        }
        if let Some(value) = line.strip_prefix("VmRSS:") {
            return Some((uid?, super::system::kilobytes(value)?));
        }
    }
    // Tasks without an mm (kernel threads and zombies) have no VmRSS.
    Some((uid?, 0))
}

fn io_bytes(text: &str) -> Option<u64> {
    let count = |key| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.trim().parse::<u64>().ok())
    };
    count("read_bytes:")?.checked_add(count("write_bytes:")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_parentheses_and_newlines_preserve_identity_and_ticks() {
        let line = "42 (a) b (c\n)) T 1 2 3 4 5 0 7 8 9 10 101 20 30 40 19 -1 9 0 12345 0";
        let info = parse_stat(line).unwrap();
        assert_eq!(info.name, "a) b (c\n)");
        assert_eq!(info.ticks, 121);
        assert_eq!(info.threads, 9);
        assert_eq!(info.nice, -1);
        assert_eq!(info.state, 'T');
        assert_eq!(
            info.key,
            Key {
                pid: 42,
                start_ticks: 12345
            }
        );
        assert!(stat_identity("42 (exited) Z 0").is_none());
    }

    #[test]
    fn pinned_directory_observation_agrees_with_the_live_process_identity() {
        let pid = std::process::id();
        let uid = stilra_sys::peercred::effective_uid();
        let (row, _) = read(pid, uid, &HashSet::new(), &mut vec![]).unwrap();
        let bytes = std::fs::read("/proc/self/stat").unwrap();
        let stat = String::from_utf8_lossy(&bytes);
        let (key, _, _) = stat_identity(&stat).unwrap();
        assert_eq!(row.key, key);
        assert_eq!(row.uid, uid);
        assert_eq!(row.scope, Scope::Application);
        assert!(row.threads > 0);
        assert_eq!(row.network, None);
    }

    #[test]
    fn missing_process_and_partial_io_are_unavailable() {
        assert!(read(u32::MAX, 0, &HashSet::new(), &mut vec![]).is_none());
        assert_eq!(io_bytes("read_bytes: 64\n"), None);
        assert_eq!(
            io_bytes("rchar: 200\nread_bytes: 64\nwrite_bytes: 128\ncancelled_write_bytes: 10"),
            Some(192)
        );
    }

    #[test]
    fn process_status_uses_effective_owner_and_rss_only() {
        let text = "Uid:\t1 2 3 4\nVmSize: 400 kB\nVmRSS: 4 kB\nRssAnon: 2 kB";
        assert_eq!(owner_and_memory(text), Some((2, 4096)));
        assert_eq!(owner_and_memory("VmRSS: 48 kB"), None);
    }
}
