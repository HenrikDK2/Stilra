//! Finds the processes that carry a collector's marker, from their environment in `/proc`.

use crate::common::Result;
use std::fs::{self, File};
use std::io::{self, Read};
use std::sync::OnceLock;
use std::time::Instant;

pub(super) const OWNER: &str = "STILRA_BENCH_COLLECTOR_OWNER";

#[derive(Clone, Copy)]
pub(super) struct Process {
    pub pid: u32,
    pub started: u64,
}

/// What `/proc` says about one process and the marker.
pub(super) enum Seen {
    Owner(Process),
    /// Being started: the kernel shows no environment or still ours, so it may be an owner.
    Starting,
    Other,
}

/// Looks at one process for the marker entry of its environment.
pub(super) type Look = dyn Fn(u32, &[u8]) -> Seen;

pub(super) struct Scan {
    pub owners: Vec<Process>,
    pub starting: bool,
}

/// Whether the `/proc/PID/stat` of a process without an environment is one of a program that is
/// still being started. The kernel records where the code ends after everything else, the
/// environment included, so a program that runs with an empty one has an end. Kernel threads
/// never get one, and an ended process no longer has one.
pub(super) fn starting(stat: &str) -> bool {
    const KERNEL_THREAD: u32 = 0x0020_0000;
    let Some((_, fields)) = stat.rsplit_once(") ") else {
        return false;
    };
    let fields: Vec<_> = fields.split_whitespace().collect();
    let (Some(state), Some(flags), Some(end)) = (fields.first(), fields.get(6), fields.get(24))
    else {
        return false;
    };
    !matches!(*state, "Z" | "X")
        && flags.parse::<u32>().is_ok_and(|f| f & KERNEL_THREAD == 0)
        && *end == "0"
}

/// What `/proc` says about this process. A child that we start shows the same until the kernel
/// gives it memory of its own, which can be after `spawn` returned.
struct Own {
    environ: Vec<u8>,
    stack: Option<String>,
}

fn own() -> &'static Own {
    static OWN: OnceLock<Own> = OnceLock::new();
    OWN.get_or_init(|| {
        let pid = std::process::id();
        let stat = read(pid, "stat").unwrap_or_default();
        Own {
            environ: read(pid, "environ").unwrap_or_default(),
            stack: stack(&String::from_utf8_lossy(&stat)).map(str::to_owned),
        }
    })
}

/// Where the stack of a program starts, from its `/proc/PID/stat`. The kernel moves it at random
/// for every program.
fn stack(stat: &str) -> Option<&str> {
    stat.rsplit_once(") ")?.1.split_whitespace().nth(25)
}

/// Reads the file `name` of one process in `/proc`.
pub(super) fn read(pid: u32, name: &str) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = File::open(format!("/proc/{pid}/{name}"))?;
    file.take(4 * 1024 * 1024).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(super) fn look(pid: u32, expected: &[u8]) -> Seen {
    look_with(pid, expected, &mut |name| read(pid, name))
}

/// [`look`] through `read`, which returns a file of the process.
pub(super) fn look_with(
    pid: u32,
    expected: &[u8],
    read: &mut dyn FnMut(&str) -> io::Result<Vec<u8>>,
) -> Seen {
    // Environment first: it is the one read every candidate needs, and a zombie has none.
    let Ok(mut bytes) = read("environ") else {
        return Seen::Other;
    };
    let borrowed = pid != std::process::id() && bytes == own().environ;
    if bytes.is_empty() || borrowed {
        let Ok(stat) = read("stat") else {
            return Seen::Other;
        };
        let stat = String::from_utf8_lossy(&stat);
        if starting(&stat) || borrowed && stack(&stat) == own().stack.as_deref() {
            return Seen::Starting;
        }
        // The start may have finished between the two reads.
        bytes = read("environ").unwrap_or_default();
    }
    let marked = |bytes: &[u8]| {
        bytes
            .split(|byte| *byte == 0)
            .any(|value| value == expected)
    };
    if !marked(&bytes) {
        return Seen::Other;
    }
    let stat = read("stat").unwrap_or_default();
    let Some((state, started)) = parse_generation(&String::from_utf8_lossy(&stat)) else {
        return Seen::Other;
    };
    // A match is rare: confirm the same process still carries the marker after its
    // generation was read, so a recycled pid is never signalled.
    match read("environ") {
        Ok(bytes) if bytes.is_empty() && !matches!(state, 'Z' | 'X') => Seen::Starting,
        Ok(bytes) if marked(&bytes) && !matches!(state, 'Z' | 'X') => {
            Seen::Owner(Process { pid, started })
        }
        _ => Seen::Other,
    }
}

pub(super) fn generation(pid: u32) -> Option<(char, u64)> {
    parse_generation(&fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

fn parse_generation(stat: &str) -> Option<(char, u64)> {
    let mut fields = stat.rsplit_once(") ")?.1.split_whitespace();
    let state = fields.next()?.chars().next()?;
    let started = fields.nth(18)?.parse().ok()?;
    Some((state, started))
}

pub(super) fn observation(process: Process) -> Option<[i128; 8]> {
    let file = File::open(format!("/proc/{}/stat", process.pid)).ok()?;
    let mut text = String::new();
    file.take(4096).read_to_string(&mut text).ok()?;
    let fields: Vec<_> = text.rsplit_once(") ")?.1.split_whitespace().collect();
    if fields.get(19)?.parse::<u64>().ok()? != process.started
        || generation(process.pid)?.1 != process.started
    {
        return None;
    }
    Some([
        i128::from(*fields.first()?.as_bytes().first()?),
        fields.get(1)?.parse().ok()?,
        fields.get(2)?.parse().ok()?,
        fields.get(11)?.parse().ok()?,
        fields.get(12)?.parse().ok()?,
        fields.get(13)?.parse().ok()?,
        fields.get(14)?.parse().ok()?,
        fields.get(21)?.parse().ok()?,
    ])
}

pub(super) fn processes(marker: &str, deadline: Instant, look: &Look) -> Result<Scan> {
    let expected = format!("{OWNER}={marker}");
    let mut scan = Scan {
        owners: Vec::new(),
        starting: false,
    };
    for entry in fs::read_dir("/proc").map_err(|e| e.to_string())? {
        if Instant::now() >= deadline {
            return Err("profile helper inventory exceeded cleanup deadline".into());
        }
        let entry = entry.map_err(|e| e.to_string())?;
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
        else {
            continue;
        };
        match look(pid, expected.as_bytes()) {
            Seen::Owner(process) => scan.owners.push(process),
            Seen::Starting => scan.starting = true,
            Seen::Other => {}
        }
    }
    Ok(scan)
}
