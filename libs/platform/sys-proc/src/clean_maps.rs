//! Reclaims clean file-backed mappings using non-destructive `madvise` hints.
//!
//! Ranges parsed from `/proc/self/smaps` are unowned across threads: another thread can
//! unmap or remap an address range into private or anonymous memory before `madvise` runs.
//! Destructive `MADV_DONTNEED` would zero live private memory (UB), so this module only
//! issues non-destructive `MADV_PAGEOUT` (falling back to `MADV_COLD` on `EINVAL` for
//! older kernels), which never discards or alters memory contents.
use std::{fs, io};

/// Non-destructive `madvise` hints from `<asm-generic/mman-common.h>`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Advice {
    Cold = 20,
    Pageout = 21,
}

/// `EINVAL` on Linux.
const EINVAL: i32 = 22;

unsafe extern "C" {
    fn madvise(addr: *mut std::ffi::c_void, len: usize, advice: i32) -> i32;
}

/// One `/proc/self/smaps` entry, reduced to what range selection needs.
#[derive(Default)]
struct Map<'a> {
    start: usize,
    end: usize,
    perms: &'a str,
    inode: u64,
    path: &'a str,
    rss_kib: u64,
    dirty_kib: u64,
    anonymous_kib: u64,
}

impl Map<'_> {
    /// Readable, never writable, backed by a regular file, and holding no dirty or anonymous page.
    fn is_clean_file(&self) -> bool {
        let perms = self.perms.as_bytes();

        self.end > self.start
            && perms.len() >= 2
            && perms[0] == b'r'
            && perms[1] == b'-'
            && self.inode != 0
            && self.path.starts_with('/')
            && !self.path.starts_with("/memfd:")
            && !self.path.starts_with("/dev/")
            && !self.path.ends_with("(deleted)")
            && self.dirty_kib == 0
            && self.anonymous_kib == 0
    }
}

fn parse(smaps: &str) -> Vec<Map<'_>> {
    let mut maps: Vec<Map> = Vec::new();

    for line in smaps.lines() {
        let mut words = line.split_whitespace();
        let first = words.next().unwrap_or("");

        if let Some((start, end)) = first.split_once('-')
            && let (Ok(start), Ok(end)) = (
                usize::from_str_radix(start, 16),
                usize::from_str_radix(end, 16),
            )
        {
            let perms = words.next().unwrap_or("");
            let inode = words.nth(2).and_then(|word| word.parse().ok()).unwrap_or(0);
            let path = words
                .next()
                .map_or("", |first| &line[line.find(first).unwrap_or(0)..]);

            maps.push(Map {
                start,
                end,
                perms,
                inode,
                path,
                ..Map::default()
            });
        } else if let Some(map) = maps.last_mut() {
            let mut kib = || words.next().and_then(|word| word.parse::<u64>().ok());

            match first {
                "Rss:" => map.rss_kib = kib().unwrap_or(0),
                "Private_Dirty:" | "Shared_Dirty:" => {
                    map.dirty_kib = map.dirty_kib.saturating_add(kib().unwrap_or(0));
                }
                "Anonymous:" => map.anonymous_kib = kib().unwrap_or(0),
                _ => {}
            }
        }
    }

    maps
}

/// Ranges of clean file mappings with at least `min_rss_kib` resident whose path passes `want`.
fn select(smaps: &str, min_rss_kib: u64, want: impl Fn(&str) -> bool) -> Vec<(usize, usize)> {
    parse(smaps)
        .into_iter()
        .filter(|map| map.rss_kib >= min_rss_kib.max(1) && map.is_clean_file() && want(map.path))
        .map(|map| (map.start, map.end))
        .collect()
}

fn advise_range(start: usize, len: usize, advice: Advice) -> io::Result<()> {
    // SAFETY: `Advice` only admits non-destructive hints (`MADV_PAGEOUT`, `MADV_COLD`).
    // Even if a concurrent thread unmaps or remaps `[start, start + len)` into private or
    // anonymous memory after `/proc/self/smaps` was read, neither hint zeroes or alters
    // live memory contents.
    if unsafe { madvise(start as *mut std::ffi::c_void, len, advice as i32) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn release_with(
    smaps: &str,
    min_rss_kib: u64,
    want: impl Fn(&str) -> bool,
    mut advise: impl FnMut(usize, usize, Advice) -> io::Result<()>,
) -> usize {
    let mut released = 0;

    for (start, end) in select(smaps, min_rss_kib, want) {
        let Some(len) = end.checked_sub(start).filter(|&len| len > 0) else {
            continue;
        };

        let advised = match advise(start, len, Advice::Pageout) {
            Ok(()) => true,
            Err(error) if error.raw_os_error() == Some(EINVAL) => {
                advise(start, len, Advice::Cold).is_ok()
            }
            Err(_) => false,
        };

        if advised {
            released += 1;
        }
    }

    released
}

mod pinned;
pub use pinned::release_pinned;

/// Advise the kernel to reclaim clean file mappings whose path passes `want` and
/// that hold at least `min_rss_kib` resident. Pinned ELF targets (main executable,
/// `libLLVM*`, `libvulkan_radeon.so`) use `MADV_DONTNEED` on verified read-only
/// `PT_LOAD` segments; remaining clean file mappings use non-destructive
/// `MADV_PAGEOUT` (falling back to `MADV_COLD` on `EINVAL`).
pub fn release(min_rss_kib: u64, want: impl Fn(&str) -> bool) -> usize {
    let pinned = pinned::release_pinned_idle(&want);
    let Ok(smaps) = fs::read_to_string("/proc/self/smaps") else {
        return pinned;
    };

    pinned + release_with(&smaps, min_rss_kib, want, advise_range)
}

#[cfg(test)]
mod tests;
