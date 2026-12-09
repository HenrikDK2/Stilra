//! Allocation-free parsers for the procfs files the resource sampler reads.
use std::{fs::File, io::Read, io::Write, path::Path};

/// Fixed-capacity name for a process, engine or memory region.
#[derive(Clone, Copy, Default)]
pub(super) struct Tag {
    bytes: [u8; 24],
    len: u8,
}

impl Tag {
    pub(super) fn new(text: &[u8]) -> Self {
        let len = text.len().min(24);
        let mut bytes = [0; 24];
        bytes[..len].copy_from_slice(&text[..len]);

        Self {
            bytes,
            len: len as u8,
        }
    }

    pub(super) fn as_bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }
}

/// Fields of `/proc/PID/stat` this sampler keeps.
#[derive(Clone, Copy, Default)]
pub(super) struct Stat {
    pub(super) name: Tag,
    pub(super) started: u64,
    pub(super) utime: u64,
    pub(super) stime: u64,
    pub(super) minor_faults: u64,
    pub(super) major_faults: u64,
    pub(super) threads: u32,
}

/// Fields of `/proc/PID/smaps_rollup` in KiB.
#[derive(Clone, Copy, Default)]
pub(super) struct Rollup {
    pub(super) rss: u64,
    pub(super) pss: u64,
    pub(super) anon: u64,
    pub(super) file: u64,
    pub(super) shmem: u64,
}

/// Read a whole small file into `buffer`, returning the bytes read.
pub(super) fn read<'a>(path: &Path, buffer: &'a mut [u8]) -> &'a [u8] {
    let Ok(mut file) = File::open(path) else {
        return &[];
    };

    let mut used = 0;

    while used < buffer.len() {
        match file.read(&mut buffer[used..]) {
            Ok(0) | Err(_) => break,
            Ok(count) => used += count,
        }
    }

    &buffer[..used]
}

/// CPU nanoseconds this thread has run, from `/proc/thread-self/schedstat`.
pub(super) fn thread_cpu_ns() -> u64 {
    let mut buffer = [0; 128];
    let text = read(Path::new("/proc/thread-self/schedstat"), &mut buffer);

    text.split(|byte| *byte == b' ').next().map_or(0, |digits| {
        std::str::from_utf8(digits)
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or(0)
    })
}

/// Build `/proc/{pid}/{tail}` in caller storage.
pub(super) fn path<'a>(storage: &'a mut [u8; 96], args: std::fmt::Arguments) -> &'a Path {
    use std::os::unix::ffi::OsStrExt;
    let mut cursor = &mut storage[..];
    let _ = cursor.write_fmt(args);
    let left = cursor.len();

    Path::new(std::ffi::OsStr::from_bytes(&storage[..96 - left]))
}

fn number(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .skip_while(|byte| !byte.is_ascii_digit())
        .take_while(|byte| byte.is_ascii_digit())
        .fold(0, |total, digit| {
            total.wrapping_mul(10).wrapping_add(u64::from(digit - b'0'))
        })
}

/// Parse `/proc/PID/stat`; the name may contain spaces and parentheses.
pub(super) fn stat(bytes: &[u8]) -> Option<Stat> {
    let open = bytes.iter().position(|byte| *byte == b'(')?;
    let close = bytes.iter().rposition(|byte| *byte == b')')?;
    let mut fields = bytes.get(close + 2..)?.split(|byte| *byte == b' ');
    let mut field = |skip: usize| fields.nth(skip).map(number);
    // After the name: state is field 3 (index 0). Faults are fields 10 and 12.
    field(6)?;
    let minor_faults = field(0)?;
    field(0)?;
    let major_faults = field(0)?;
    field(0)?;
    let utime = field(0)?;
    let stime = field(0)?;
    let threads = field(4)? as u32;
    let started = field(1)?;

    Some(Stat {
        name: Tag::new(bytes.get(open + 1..close)?),
        started,
        utime,
        stime,
        minor_faults,
        major_faults,
        threads,
    })
}

fn value(line: &[u8], key: &[u8]) -> Option<u64> {
    line.strip_prefix(key).map(number)
}

/// Voluntary and involuntary context switches from `/proc/PID/task/TID/status`.
pub(super) fn switches(bytes: &[u8]) -> (u64, u64) {
    let (mut voluntary, mut involuntary) = (0, 0);

    for line in bytes.split(|byte| *byte == b'\n') {
        voluntary = value(line, b"voluntary_ctxt_switches:").unwrap_or(voluntary);
        involuntary = value(line, b"nonvoluntary_ctxt_switches:").unwrap_or(involuntary);
    }

    (voluntary, involuntary)
}

/// Resident KiB from `/proc/PID/statm` (second field, in pages).
pub(super) fn statm_rss_kib(bytes: &[u8]) -> u64 {
    bytes.split(|byte| *byte == b' ').nth(1).map_or(0, number) * 4
}

pub(super) fn rollup(bytes: &[u8]) -> Rollup {
    let mut rollup = Rollup::default();

    for line in bytes.split(|byte| *byte == b'\n') {
        for (key, slot) in [
            (&b"Rss:"[..], &mut rollup.rss),
            (b"Pss:", &mut rollup.pss),
            (b"Pss_Anon:", &mut rollup.anon),
            (b"Pss_File:", &mut rollup.file),
            (b"Pss_Shmem:", &mut rollup.shmem),
        ] {
            if let Some(found) = value(line, key) {
                *slot = found;
            }
        }
    }

    rollup
}

/// Split a DRM fdinfo line into key, value and unit.
pub(super) fn drm_line(line: &[u8]) -> Option<(&[u8], u64, &[u8])> {
    let colon = line.iter().position(|byte| *byte == b':')?;
    let rest = &line[colon + 1..];
    let unit = rest
        .rsplit(|byte| byte.is_ascii_whitespace())
        .next()
        .filter(|unit| !unit.is_empty() && !unit[0].is_ascii_digit())
        .unwrap_or(&[]);

    Some((&line[..colon], number(rest), unit))
}

pub(super) fn drm_bytes(value: u64, unit: &[u8]) -> u64 {
    match unit {
        b"KiB" => value * 1024,
        b"MiB" => value * 1024 * 1024,
        _ => value,
    }
}
