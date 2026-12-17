//! Drops this process's page-table entries for clean file-backed mappings.
//!
//! `MADV_PAGEOUT` skips pages other processes map, so a shared library (`libLLVM`, radv) keeps
//! counting in our RSS. `MADV_DONTNEED` on a read-only or executable file mapping unmaps only
//! our PTEs: the pages stay in the page cache and refault from the file on the next touch.
//! Writable, private-dirty and anonymous (COW'd, relocated) ranges are never selected, since
//! `DONTNEED` on those would discard data.
use std::fs;

/// `MADV_DONTNEED` from `<asm-generic/mman-common.h>`.
const MADV_DONTNEED: i32 = 4;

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

        perms.len() >= 2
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
                "Private_Dirty:" | "Shared_Dirty:" => map.dirty_kib += kib().unwrap_or(0),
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

/// Release this process's resident pages of clean file mappings whose path passes `want` and
/// that hold at least `min_rss_kib` resident. Returns the number of ranges released.
pub fn release(min_rss_kib: u64, want: impl Fn(&str) -> bool) -> usize {
    let Ok(smaps) = fs::read_to_string("/proc/self/smaps") else {
        return 0;
    };
    let mut released = 0;

    for (start, end) in select(&smaps, min_rss_kib, want) {
        // SAFETY: the range was a clean file mapping when smaps was read (no dirty or
        // anonymous page, not writable); DONTNEED only drops our PTEs, so a touch refaults
        // identical contents from the file.
        if unsafe { madvise(start as *mut _, end - start, MADV_DONTNEED) } == 0 {
            released += 1;
        }
    }

    released
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(
        range: &str,
        perms: &str,
        inode: u32,
        path: &str,
        rss: u32,
        (dirty, anon): (u32, u32),
    ) -> String {
        format!(
            "{range} {perms} 00000000 00:1 {inode} {path}\nSize: 100 kB\nRss: {rss} kB\n\
             Shared_Dirty: 0 kB\nPrivate_Dirty: {dirty} kB\nAnonymous: {anon} kB\n"
        )
    }

    fn picked(smaps: &str) -> Vec<(usize, usize)> {
        select(smaps, 0, |_| true)
    }

    #[test]
    fn clean_read_only_and_executable_file_ranges_are_selected() {
        let smaps = entry(
            "1000-2000",
            "r--p",
            5,
            "/nix/store/x/libLLVM.so",
            64,
            (0, 0),
        ) + &entry(
            "3000-4000",
            "r-xp",
            5,
            "/nix/store/x/libLLVM.so",
            32,
            (0, 0),
        );

        assert_eq!(picked(&smaps), [(0x1000, 0x2000), (0x3000, 0x4000)]);
    }

    #[test]
    fn writable_ranges_are_skipped() {
        let smaps = entry("1000-2000", "rw-p", 5, "/lib/libx.so", 8, (0, 0));

        assert!(picked(&smaps).is_empty());
    }

    #[test]
    fn private_dirty_ranges_are_skipped() {
        let smaps = entry("1000-2000", "r--p", 5, "/lib/libx.so", 8, (4, 0));

        assert!(picked(&smaps).is_empty());
    }

    #[test]
    fn anonymous_cow_ranges_are_skipped() {
        // A relocated RELRO range: read-only again but its pages are COW copies.
        let smaps = entry("1000-2000", "r--p", 5, "/lib/libx.so", 8, (0, 8));

        assert!(picked(&smaps).is_empty());
    }

    #[test]
    fn anonymous_and_special_mappings_are_skipped() {
        let smaps = entry("1000-2000", "r--p", 0, "", 8, (0, 0))
            + &entry("3000-4000", "r--p", 0, "[vdso]", 8, (0, 0))
            + &entry(
                "5000-6000",
                "r--s",
                9,
                "/memfd:stilra:wm (deleted)",
                8,
                (0, 0),
            )
            + &entry("7000-8000", "r--s", 9, "/dev/dri/renderD128", 8, (0, 0));

        assert!(picked(&smaps).is_empty());
    }

    #[test]
    fn filters_by_name_and_resident_size() {
        let smaps = entry(
            "1000-2000",
            "r--p",
            5,
            "/x/libvulkan_radeon.so",
            512,
            (0, 0),
        ) + &entry("3000-4000", "r--p", 6, "/x/libtiny.so", 4, (0, 0))
            + &entry("5000-6000", "r--p", 7, "/x/libother.so", 600, (0, 0));

        assert_eq!(
            select(&smaps, 256, |path| path.contains("radeon")),
            [(0x1000, 0x2000)]
        );
        assert_eq!(select(&smaps, 256, |_| true).len(), 2);
    }

    #[test]
    fn release_keeps_file_contents_intact() {
        let data = std::fs::read("/proc/self/exe").unwrap();
        let exe = std::fs::canonicalize("/proc/self/exe").unwrap();
        let exe = exe.to_string_lossy().into_owned();

        // A just-linked binary can be page-cache dirty and then correctly selects nothing.
        release(0, |path| path == exe);
        assert_eq!(std::fs::read("/proc/self/exe").unwrap(), data);
    }
}
