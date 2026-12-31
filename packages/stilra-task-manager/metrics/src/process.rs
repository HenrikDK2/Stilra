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
    let (pid, name, rest) = task_core::stat_fields(text)?;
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

    #[inline]
    pub fn protected(&self) -> bool {
        self.scope == Scope::System || task_core::protected(self.key, self.uid, &self.name)
    }

    #[inline]
    pub fn suspended(&self) -> bool {
        self.status == "Suspended"
    }
}

#[inline]
pub fn parse_stat_bench(text: &str) -> Option<(Key, u64, u32)> {
    let stat = parse_stat(text)?;
    Some((stat.key, stat.ticks, stat.threads))
}

#[inline]
pub fn owner_and_memory(text: &str) -> Option<(u32, u64)> {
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

#[inline]
pub fn io_bytes(text: &str) -> Option<u64> {
    let mut read = None;
    let mut write = None;
    for line in text.lines() {
        if read.is_none()
            && let Some(rest) = line.strip_prefix("read_bytes:")
        {
            read = rest.trim().parse::<u64>().ok();
        } else if write.is_none()
            && let Some(rest) = line.strip_prefix("write_bytes:")
        {
            write = rest.trim().parse::<u64>().ok();
        }

        if read.is_some() && write.is_some() {
            break;
        }
    }
    read?.checked_add(write?)
}

pub fn read_directory_process(
    directory: File,
    pid: u32,
    owner: u32,
    applications: &Catalog,
    buffer: &mut Vec<u8>,
) -> Option<Process> {
    read_directory(directory, pid, owner, applications, buffer).map(|(p, _)| p)
}

#[cfg(test)]
mod tests;
