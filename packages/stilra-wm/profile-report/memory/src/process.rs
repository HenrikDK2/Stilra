//! Small frozen process observations, independent of trace and sampled-heap copies.
use std::io::{self, Write};
use stilra_sys::time::monotonic_ns;
use stilra_sys_profiling::heap_profile::{self, AllocatorStats};

#[derive(Clone, Copy)]
pub struct Window {
    pub start_ns: u64,
    pub end_ns: u64,
}

impl Window {
    pub fn since(start_ns: u64) -> Self {
        Self {
            start_ns,
            end_ns: monotonic_ns(),
        }
    }

    pub fn write(self, out: &mut impl Write) -> io::Result<()> {
        write!(
            out,
            r#"{{"sample_start_ns":{},"sample_end_ns":{}}}"#,
            self.start_ns, self.end_ns
        )
    }
}

pub fn kib(rollup: &str, key: &str) -> Option<u64> {
    rollup.lines().find_map(|line| {
        line.strip_prefix(key)?
            .strip_prefix(':')?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    })
}

const ROLLUP: [(&str, &str); 7] = [
    ("rss_kib", "Rss"),
    ("pss_kib", "Pss"),
    ("pss_anon_kib", "Pss_Anon"),
    ("pss_file_kib", "Pss_File"),
    ("pss_shmem_kib", "Pss_Shmem"),
    ("swap_kib", "Swap"),
    ("swap_pss_kib", "SwapPss"),
];

pub struct BeforeCopy {
    pid: u32,
    process_start_ticks: Option<u64>,
    window: Window,
    rollup: [Option<u64>; ROLLUP.len()],
    allocator: Option<AllocatorStats>,
}

impl BeforeCopy {
    pub fn read() -> Self {
        let start = monotonic_ns();
        let mut before = Self::read_without_rollup();
        let text = super::read_proc("/proc/self/smaps_rollup");
        before.rollup = ROLLUP.map(|(_, key)| kib(&text, key));
        before.window = Window::since(start);
        before
    }

    /// Identity and allocator totals only; [`BeforeCopy::rollup_from_smaps`] adds the rollup.
    pub(super) fn read_without_rollup() -> Self {
        let start = monotonic_ns();
        let pid = std::process::id();
        Self {
            pid,
            process_start_ticks: wm_profile_probe::surfaces::owner_start_ticks(pid),
            allocator: heap_profile::allocator_stats(),
            window: Window::since(start),
            rollup: [None; ROLLUP.len()],
        }
    }

    /// The rollup as the sum of every mapping in `smaps`, which is what `smaps_rollup` reports
    /// (per-mapping Pss rounds down, so Pss totals may read up to 1 KiB per mapping lower).
    /// Saves the second page-table walk; the window becomes the smaps read's.
    pub(super) fn rollup_from_smaps(&mut self, smaps: &str, window: Window) {
        fn finish(sums: &mut [Option<u64>], seen: [bool; ROLLUP.len()]) {
            for (sum, present) in sums.iter_mut().zip(seen) {
                if !present {
                    *sum = None;
                }
            }
        }
        let mut sums = [Some(0_u64); ROLLUP.len()];
        let mut seen = [false; ROLLUP.len()];
        let mut started = false;
        for line in smaps.lines() {
            // Counter lines start upper case, mapping headers with a hex address.
            if !line.starts_with(|first: char| first.is_ascii_uppercase())
                && line
                    .split_whitespace()
                    .next()
                    .is_some_and(|range| range.contains('-') && !range.contains(':'))
            {
                if started {
                    finish(&mut sums, seen);
                }

                started = true;
                seen.fill(false);
                continue;
            }

            let Some((key, rest)) = line.split_once(':') else {
                continue;
            };
            let Some(slot) = ROLLUP.iter().position(|(_, name)| *name == key) else {
                continue;
            };

            let mut fields = rest.split_whitespace();
            let value = fields
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|_| fields.next() == Some("kB") && !seen[slot]);
            sums[slot] = sums[slot].zip(value).and_then(|(a, b)| a.checked_add(b));
            seen[slot] = true;
        }

        finish(&mut sums, seen);
        self.rollup = sums;
        self.window = window;
    }

    pub fn write_identity(&self, out: &mut impl Write) -> io::Result<()> {
        write!(
            out,
            r#", "schema_version":1,"pid":{},"process_start_ticks":"#,
            self.pid
        )?;
        match self.process_start_ticks {
            Some(start) => write!(out, "{start}")?,
            None => out.write_all(b"null")?,
        }
        out.write_all(br#", "clock_domain":"linux-clock-monotonic""#)
    }

    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        write!(
            out,
            r#"{{"sample_start_ns":{},"sample_end_ns":{},"heap":"#,
            self.window.start_ns, self.window.end_ns
        )?;
        rollup_values(out, &self.rollup)?;
        out.write_all(br#","allocator":"#)?;
        write_allocator(out, self.allocator)?;
        out.write_all(b"}")
    }
}

fn rollup_values(out: &mut impl Write, values: &[Option<u64>; ROLLUP.len()]) -> io::Result<()> {
    out.write_all(b"{")?;
    for (index, ((name, _), value)) in ROLLUP.iter().zip(values).enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }
        write!(out, r#""{name}":"#)?;
        match value {
            Some(value) => write!(out, "{value}")?,
            None => out.write_all(b"null")?,
        }
    }
    out.write_all(b"}")
}

pub(super) fn write_rollup(out: &mut impl Write, text: &str) -> io::Result<()> {
    rollup_values(out, &ROLLUP.map(|(_, key)| kib(text, key)))
}

pub fn write_allocator(out: &mut impl Write, stats: Option<AllocatorStats>) -> io::Result<()> {
    match stats {
        Some(stats) => write!(
            out,
            concat!(
                r#"{{"system_bytes":{},"in_use_bytes":{},"free_bytes":{},"#,
                r#""mapped_bytes":{},"releasable_bytes":{}}}"#
            ),
            stats.system, stats.in_use, stats.free, stats.mapped, stats.releasable
        ),
        None => out.write_all(b"null"),
    }
}

pub fn write_windows(out: &mut impl Write, windows: &[(&str, Option<Window>)]) -> io::Result<()> {
    out.write_all(br#", "observation_windows":{"#)?;
    for (index, (name, window)) in windows.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }
        stilra_trace::profile::json_string(out, name)?;
        out.write_all(b":")?;
        match window {
            Some(window) => window.write(out)?,
            None => out.write_all(b"null")?,
        }
    }
    out.write_all(b"}")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    #[test]
    fn missing_rollup_fields_remain_unknown_beside_observed_zero() {
        let mut out = Vec::new();
        super::write_rollup(&mut out, "Rss: 12 kB\nPss: 0 kB\nSwapPss: unavailable\n").unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            concat!(
                r#"{"rss_kib":12,"pss_kib":0,"pss_anon_kib":null,"pss_file_kib":null,"#,
                r#""pss_shmem_kib":null,"swap_kib":null,"swap_pss_kib":null}"#
            )
        );
    }
}
