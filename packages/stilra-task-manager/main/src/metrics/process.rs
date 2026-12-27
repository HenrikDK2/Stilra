use super::{
    Counters, Key, Process, Scope,
    identity::{Catalog, packaged_component, single_line},
};
use std::{borrow::Cow, fs::File, io::Read, os::fd::AsRawFd, path::PathBuf};

pub(super) fn read(
    pid: u32,
    owner: u32,
    applications: &Catalog,
    buffer: &mut Vec<u8>,
) -> Option<(Process, Counters)> {
    let directory = File::open(format!("/proc/{pid}")).ok()?;
    read_directory(directory, pid, owner, applications, buffer)
}

fn read_directory(
    directory: File,
    pid: u32,
    owner: u32,
    applications: &Catalog,
    buffer: &mut Vec<u8>,
) -> Option<(Process, Counters)> {
    // Pin the proc directory across reads. If the task exits, a recycled PID
    // cannot supply another process's UID or counters for this observation.
    let mut path = PathBuf::from(format!("/proc/self/fd/{}", directory.as_raw_fd()));
    let (uid, memory) = owner_and_memory(&contents(&mut path, "status", buffer)?)?;
    let bytes = if uid == owner || owner == 0 {
        contents(&mut path, "io", buffer).and_then(|text| io_bytes(&text))
    } else {
        None
    };
    let text = contents(&mut path, "stat", buffer)?;
    let stat = parse_stat(&text)?;
    if stat.key.pid != pid {
        return None;
    }
    let system = uid != owner || pid == 1 || stat.kernel;
    let identity = if system {
        None
    } else {
        applications.resolve(&path, stat.name)
    };
    let scope = if system {
        Scope::System
    } else if pid == std::process::id() || identity.as_ref().is_some_and(|app| app.is_application())
    {
        Scope::Application
    } else {
        Scope::Background
    };
    let counters = Counters {
        ticks: stat.ticks,
        bytes,
    };
    let row = Process {
        kernel: stat.kernel,
        parent_pid: stat.parent_pid,
        key: stat.key,
        uid,
        name: single_line(stat.name),
        identity,
        packaged_component: !stat.kernel && packaged_component(&path, stat.name),
        leader_state: stat.state,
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

fn contents<'a>(path: &mut PathBuf, file: &str, buffer: &'a mut Vec<u8>) -> Option<Cow<'a, str>> {
    buffer.clear();
    path.push(file);
    let input = File::open(path.as_path());
    path.pop();
    // Proc files have no useful size hint. Read as a stream to avoid File's
    // metadata and seek probes, retaining the usual read-to-EOF semantics.
    input.ok()?.take(u64::MAX).read_to_end(buffer).ok()?;
    Some(String::from_utf8_lossy(buffer))
}

struct Stat<'a> {
    parent_pid: u32,
    key: Key,
    name: &'a str,
    kernel: bool,
    state: char,
    nice: i32,
    threads: u32,
    ticks: u64,
}

#[cfg(test)]
use super::stat_identity;

fn parse_stat(text: &str) -> Option<Stat<'_>> {
    // proc_pid_stat(5): comm can itself contain spaces, ')' and newlines.
    let (pid, name, rest) = stilra_task_manager::stat_fields(text)?;
    let mut fields = rest.split_ascii_whitespace();
    let state = fields.next()?.parse().ok()?; // 3
    let parent_pid = fields.next()?.parse().ok()?; // 4
    let flags: u64 = fields.nth(4)?.parse().ok()?; // 9
    let user: u64 = fields.nth(4)?.parse().ok()?; // 14
    let system = fields.next()?.parse().ok()?; // 15
    let nice = fields.nth(3)?.parse().ok()?; // 19
    let threads = fields.next()?.parse().ok()?; // 20
    let start_ticks = fields.nth(1)?.parse().ok()?; // 22
    Some(Stat {
        parent_pid,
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
        // This is process lifecycle, not CPU use. A live application's
        // main thread often waits for events while other threads work.
        'R' | 'S' => "Running",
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

impl Process {
    pub fn leader_description(&self) -> String {
        let state = self.leader_state;
        let description = match state {
            'R' => "Running or runnable",
            'S' => "Sleeping (interruptible)",
            'D' => "Uninterruptible sleep",
            _ => state_label(state),
        };
        format!("{state} · {description}")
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
        let (row, _) = read(pid, uid, &Catalog::default(), &mut vec![]).unwrap();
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
    fn an_interruptible_leader_does_not_make_worker_activity_disappear() {
        let root = stilra_test::Sandbox::new("task-stat");
        let uid = stilra_sys::peercred::effective_uid();
        let path = root.path();
        std::fs::write(
            path.join("status"),
            format!("Uid: {uid} {uid} {uid} {uid}\n"),
        )
        .unwrap();
        std::fs::write(path.join("cmdline"), b"stilra-polkit\0--network\0").unwrap();
        let catalog = Catalog::default();
        for (state, expected) in [
            ('R', "Running"),
            ('S', "Running"),
            ('D', "Waiting"),
            ('T', "Suspended"),
            ('t', "Tracing stop"),
            ('Z', "Zombie"),
            ('X', "Dead"),
            ('I', "Idle"),
            ('P', "Parked"),
            ('?', "Unknown"),
        ] {
            let stat = format!(
                "42 (stilra-polkit) {state} 1 2 3 4 5 0 7 8 9 10 101 20 30 40 19 0 9 0 12345 0"
            );
            std::fs::write(path.join("stat"), &stat).unwrap();
            let read = |owner| {
                read_directory(File::open(path).unwrap(), 42, owner, &catalog, &mut vec![])
                    .unwrap()
                    .0
            };
            let row = read(uid);
            assert_eq!(row.status, expected);
            assert_eq!(row.leader_state, state);
            assert_eq!(row.name, "stilra-polkit");
            assert_eq!(row.display_name(), "stilra-polkit --network");
            assert!(row.protected());
            assert_eq!(row.suspended(), state == 'T');
            assert_eq!(row.key, stat_identity(&stat).unwrap().0);
            let foreign = read(uid.wrapping_add(1));
            assert_eq!(foreign.display_name(), "stilra-polkit");
            assert_eq!(foreign.scope, Scope::System);
        }
    }

    #[test]
    fn missing_io_does_not_redirect_or_truncate_the_next_read() {
        let root = stilra_test::Sandbox::new("task-proc");
        let mut path = root.path().to_owned();
        let mut buffer = Vec::with_capacity(4096);
        let text = "a".repeat(8193);
        std::fs::write(path.join("stat"), &text).unwrap();
        assert!(contents(&mut path, "io", &mut buffer).is_none());
        assert_eq!(contents(&mut path, "stat", &mut buffer).unwrap(), text);
        assert_eq!(path, root.path());
    }

    #[test]
    fn missing_process_and_partial_io_are_unavailable() {
        assert!(read(u32::MAX, 0, &Catalog::default(), &mut vec![]).is_none());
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

#[cfg(test)]
mod components;
