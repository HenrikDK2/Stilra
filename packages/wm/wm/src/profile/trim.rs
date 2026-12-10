//! `trim` control command: release unused heap and report how much RSS was allocator retention.

use std::{fs, io};

use stilra_sys_profiling::heap_profile::{self, AllocatorStats};

const MIB: f64 = 1024.0 * 1024.0;

/// `Rss` and `Anonymous` in bytes from `/proc/self/smaps_rollup`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
struct Usage {
    rss: u64,
    anon: u64,
}

fn parse_rollup(text: &str) -> Usage {
    let mut usage = Usage::default();

    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };

        let bytes = rest
            .trim()
            .strip_suffix("kB")
            .and_then(|value| value.trim().parse::<u64>().ok())
            .map(|value| value * 1024);

        match (key, bytes) {
            ("Rss", Some(bytes)) => usage.rss = bytes,
            ("Anonymous", Some(bytes)) => usage.anon = bytes,
            _ => {}
        }
    }

    usage
}

fn usage() -> io::Result<Usage> {
    Ok(parse_rollup(&fs::read_to_string(
        "/proc/self/smaps_rollup",
    )?))
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / MIB
}

fn change(before: u64, after: u64) -> String {
    format!(
        "{:.1} -> {:.1} MiB ({:+.1})",
        mib(before),
        mib(after),
        mib(after) - mib(before)
    )
}

/// Allocator heap held (obtained from the kernel but not live) and live, in MiB.
fn heap(stats: Option<AllocatorStats>) -> String {
    match stats {
        Some(stats) => format!(
            "{:.1}/{:.1}",
            stats.system.saturating_sub(stats.in_use) as f64 / MIB,
            stats.in_use as f64 / MIB
        ),
        None => String::from("n/a"),
    }
}

fn reply(before: Usage, after: Usage, held_before: &str, held_after: &str) -> String {
    format!(
        "ok rss {}, anon {}, heap held/live MiB {held_before} -> {held_after}",
        change(before.rss, after.rss),
        change(before.anon, after.anon),
    )
}

/// Call `malloc_trim(0)` and describe the change in RSS, anonymous memory and allocator heap.
pub(super) fn run() -> io::Result<String> {
    let before = usage()?;
    let heap_before = heap(heap_profile::allocator_stats());
    stilra_sys::memory::release_unused_heap();
    let after = usage()?;
    let heap_after = heap(heap_profile::allocator_stats());

    Ok(reply(before, after, &heap_before, &heap_after))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollup_fields_are_read_in_bytes() {
        let usage = parse_rollup("Rss:   155340 kB\nPss:  1 kB\nAnonymous:   100 kB\n");
        assert_eq!(
            usage,
            Usage {
                rss: 155_340 * 1024,
                anon: 100 * 1024
            }
        );
    }

    #[test]
    fn reply_shows_negative_release() {
        let before = Usage {
            rss: 152 * 1024 * 1024,
            anon: 100 * 1024 * 1024,
        };

        let after = Usage {
            rss: 150 * 1024 * 1024,
            anon: 98 * 1024 * 1024,
        };

        let text = reply(before, after, "10.0/5.0", "8.0/5.0");
        assert!(
            text.starts_with("ok rss 152.0 -> 150.0 MiB (-2.0), anon "),
            "{text}"
        );
    }
}
