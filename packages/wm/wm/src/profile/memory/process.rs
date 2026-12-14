//! Small frozen process observations, independent of trace and sampled-heap copies.
use std::io::{self, Write};
use stilra_sys::time::monotonic_ns;
use stilra_sys_profiling::heap_profile::{self, AllocatorStats};

#[derive(Clone, Copy)]
pub(in crate::profile) struct Window {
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

pub(in crate::profile) fn kib(rollup: &str, key: &str) -> Option<u64> {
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

pub(in crate::profile) struct BeforeCopy {
    pid: u32,
    process_start_ticks: Option<u64>,
    window: Window,
    rollup: [Option<u64>; ROLLUP.len()],
    allocator: Option<AllocatorStats>,
}

impl BeforeCopy {
    pub fn read() -> Self {
        let start = monotonic_ns();
        let pid = std::process::id();
        let process_start_ticks = crate::profile::surfaces::owner_start_ticks(pid);
        let allocator = heap_profile::allocator_stats();
        let text = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
        Self {
            pid,
            process_start_ticks,
            window: Window::since(start),
            rollup: ROLLUP.map(|(_, key)| kib(&text, key)),
            allocator,
        }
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

pub(super) fn write_allocator(
    out: &mut impl Write,
    stats: Option<AllocatorStats>,
) -> io::Result<()> {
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

pub(in crate::profile) fn write_windows(
    out: &mut impl Write,
    windows: &[(&str, Option<Window>)],
) -> io::Result<()> {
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
