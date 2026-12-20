//! Allocation-free parsers for the procfs files the resource sampler reads.
use std::{fs::File, io::Read, io::Write, path::Path};

/// Fixed-capacity name for a process, engine or memory region.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Tag {
    bytes: [u8; 24],
    len: u8,
}

impl Tag {
    pub(super) const EMPTY: Self = Self {
        bytes: [0; 24],
        len: 0,
    };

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

    pub(super) fn exact(text: &[u8]) -> Option<Self> {
        (text.len() <= 24).then(|| Self::new(text))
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
    pub(super) pss_valid: bool,
    pub(super) split_valid: bool,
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
    // PERF: switch counts are the last two lines of /proc/pid/status; reverse-scan and stop early.
    let (mut voluntary, mut involuntary) = (None, None);

    for line in bytes.rsplit(|byte| *byte == b'\n') {
        if voluntary.is_none()
            && let Some(found) = value(line, b"voluntary_ctxt_switches:")
        {
            voluntary = Some(found);
        } else if involuntary.is_none()
            && let Some(found) = value(line, b"nonvoluntary_ctxt_switches:")
        {
            involuntary = Some(found);
        }

        if voluntary.is_some() && involuntary.is_some() {
            break;
        }
    }

    (voluntary.unwrap_or(0), involuntary.unwrap_or(0))
}

/// Resident KiB from `/proc/PID/statm` (second field, in pages).
pub(super) fn statm_rss_kib(bytes: &[u8]) -> u64 {
    bytes.split(|byte| *byte == b' ').nth(1).map_or(0, number) * 4
}

pub(super) fn rollup(bytes: &[u8]) -> Rollup {
    // PERF: smaps_rollup fields appear near the top; stop scanning once all 5 are read.
    let mut rollup = Rollup::default();
    let mut found = 0u8;

    for line in bytes.split(|byte| *byte == b'\n') {
        for (bit, (key, slot)) in [
            (&b"Rss:"[..], &mut rollup.rss),
            (b"Pss:", &mut rollup.pss),
            (b"Pss_Anon:", &mut rollup.anon),
            (b"Pss_File:", &mut rollup.file),
            (b"Pss_Shmem:", &mut rollup.shmem),
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(bytes) = line.strip_prefix(key)
                && let Some(digits) = bytes.strip_suffix(b" kB")
                && let Ok(text) = std::str::from_utf8(digits)
                && let Ok(val) = text.trim_ascii().parse::<u64>()
            {
                *slot = val;
                found |= 1 << bit;
                break;
            }
        }
        if found == 0b1_1111 {
            break;
        }
    }

    rollup.pss_valid = found & 0b10 != 0;
    rollup.split_valid = found & 0b1_1100 == 0b1_1100;
    rollup
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_parses_tail_fields_and_handles_missing() {
        let status = b"Name:\ttest\nThreads:\t1\nvoluntary_ctxt_switches:\t42\nnonvoluntary_ctxt_switches:\t7\n";
        assert_eq!(switches(status), (42, 7));
        assert_eq!(switches(b"Name:\ttest\n"), (0, 0));
    }

    #[test]
    fn rollup_requires_a_valid_pss_measurement() {
        assert!(!rollup(b"Rss: 10 kB\n").pss_valid);
        assert!(!rollup(b"Pss: ? kB\n").pss_valid);
        assert!(!rollup(b"Pss: 1").pss_valid);
        assert!(rollup(b"Pss: 0 kB\n").pss_valid);
    }

    #[test]
    fn rollup_parses_all_five_fields_and_stops_early() {
        let smaps = b"0000-ffff ---p 00000000 00:00 0 [rollup]\nRss:                 100 kB\nPss:                  80 kB\nPss_Anon:             50 kB\nPss_File:             20 kB\nPss_Shmem:            10 kB\nSwap:                  4 kB\n";
        let r = rollup(smaps);
        assert_eq!(
            (r.rss, r.pss, r.anon, r.file, r.shmem),
            (100, 80, 50, 20, 10)
        );
    }
}
