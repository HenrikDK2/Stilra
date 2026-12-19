use super::pinned::{ElfPhdr, PF_R, PF_W, PT_GNU_RELRO, PT_LOAD, select_ro_segments};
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

fn phdr(p_type: u32, p_flags: u32, p_vaddr: usize, p_filesz: usize, p_memsz: usize) -> ElfPhdr {
    ElfPhdr {
        p_type,
        p_flags,
        p_vaddr,
        p_filesz,
        p_memsz,
        ..ElfPhdr::default()
    }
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
fn inverted_and_empty_ranges_are_skipped() {
    let smaps = entry("2000-1000", "r--p", 5, "/lib/libx.so", 8, (0, 0))
        + &entry("2000-2000", "r--p", 5, "/lib/libx.so", 8, (0, 0));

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
fn release_uses_pageout_and_falls_back_to_cold_on_einval() {
    assert_eq!(Advice::Cold as i32, 20);
    assert_eq!(Advice::Pageout as i32, 21);

    let smaps = entry("1000-2000", "r--p", 5, "/lib/a.so", 8, (0, 0))
        + &entry("3000-5000", "r--p", 6, "/lib/b.so", 8, (0, 0))
        + &entry("6000-7000", "r--p", 7, "/lib/c.so", 8, (0, 0));
    let mut calls = Vec::new();

    let released = release_with(
        &smaps,
        0,
        |_| true,
        |start, len, advice| {
            calls.push((start, len, advice));
            match (start, advice) {
                (0x1000, Advice::Pageout) => Ok(()),
                (0x3000, Advice::Pageout) => Err(io::Error::from_raw_os_error(EINVAL)),
                (0x3000, Advice::Cold) => Ok(()),
                (0x6000, Advice::Pageout) => Err(io::Error::from_raw_os_error(12)),
                _ => unreachable!("unexpected madvise call: {start:#x} {advice:?}"),
            }
        },
    );

    assert_eq!(released, 2);
    assert_eq!(
        calls,
        [
            (0x1000, 0x1000, Advice::Pageout),
            (0x3000, 0x2000, Advice::Pageout),
            (0x3000, 0x2000, Advice::Cold),
            (0x6000, 0x1000, Advice::Pageout),
        ]
    );
}

#[test]
fn advise_range_preserves_private_anonymous_memory() {
    // Simulate the C7 race: a range parsed from smaps is concurrently remapped to
    // private anonymous memory before madvise runs. MADV_DONTNEED would zero these
    // bytes immediately; MADV_PAGEOUT / MADV_COLD must keep them intact.
    const SENTINEL: u64 = 0xdead_beef_cafe_babe;
    let mut map = crate::anon_map::AnonMap::<u64>::new(512, c"stilra:c7-test").unwrap();
    assert!((0..512).all(|_| map.push(SENTINEL)));

    let start = map.as_slice().as_ptr().addr();
    let end = start + map.resident_bytes();
    let smaps = entry(
        &format!("{start:x}-{end:x}"),
        "r--p",
        5,
        "/lib/concurrently-remapped.so",
        4,
        (0, 0),
    );

    let released = release_with(&smaps, 0, |_| true, advise_range);
    assert_eq!(released, 1);
    assert!(map.as_slice().iter().all(|&word| word == SENTINEL));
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

#[test]
fn pt_load_filter_excludes_writable_relro_and_non_load_segments() {
    const PAGE: usize = 0x1000;
    const BASE: usize = 0x4000_0000;
    const PF_X: u32 = 1;
    const PT_DYNAMIC: u32 = 2;

    let phdrs = [
        // Clean read-only segment with RELRO overlapping its middle page.
        phdr(PT_LOAD, PF_R, 0x0000, 0x5000, 0x5000),
        // Clean executable text segment with unaligned bounds + trailing .bss beyond filesz.
        phdr(PT_LOAD, PF_R | PF_X, 0x6200, 0x3500, 0x5000),
        // Writable data segment (must never be selected).
        phdr(PT_LOAD, PF_R | PF_W, 0x10000, 0x2000, 0x4000),
        // Write-only / unreadable segment (must never be selected).
        phdr(PT_LOAD, PF_W, 0x20000, 0x2000, 0x2000),
        phdr(PT_LOAD, 0, 0x30000, 0x2000, 0x2000),
        // Non-PT_LOAD header (must be ignored).
        phdr(PT_DYNAMIC, PF_R, 0x40000, 0x2000, 0x2000),
        // RELRO overlapping 0x2200..0x3100 -> excludes whole pages 0x2000..0x4000.
        phdr(PT_GNU_RELRO, PF_R, 0x2200, 0x0f00, 0x0f00),
    ];

    assert_eq!(
        select_ro_segments(BASE, &phdrs, PAGE),
        [
            (BASE, BASE + 0x2000),
            (BASE + 0x4000, BASE + 0x5000),
            // 0x6200 rounded up -> 0x7000; 0x6200 + 0x3500 = 0x9700 rounded down -> 0x9000.
            (BASE + 0x7000, BASE + 0x9000),
        ]
    );
}

#[test]
fn pt_load_filter_excludes_pages_shared_with_writable_load() {
    const PAGE: usize = 0x1000;
    const BASE: usize = 0x1000_0000;

    let phdrs = [
        phdr(PT_LOAD, PF_R, 0x0000, 0x3000, 0x3000),
        // Writable segment starts partway into page 0x2000 -> whole 0x2000..0x3000 excluded.
        phdr(PT_LOAD, PF_R | PF_W, 0x2800, 0x1000, 0x1000),
    ];

    assert_eq!(
        select_ro_segments(BASE, &phdrs, PAGE),
        [(BASE, BASE + 0x2000)]
    );
}

#[test]
fn release_pinned_advises_main_exe_and_dso_without_touching_private_anon() {
    const SENTINEL: u64 = 0xfeed_face_caf0_1234;
    let mut map = crate::anon_map::AnonMap::<u64>::new(512, c"stilra:pinned-test").unwrap();
    assert!((0..512).all(|_| map.push(SENTINEL)));

    let exe = std::fs::canonicalize("/proc/self/exe")
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let exe_ranges = release_pinned(|path| path == exe);
    assert!(
        exe_ranges > 0,
        "main executable RO PT_LOAD segments advised"
    );

    let is_libc = |path: &str| {
        path.rsplit('/')
            .next()
            .is_some_and(|name| name.starts_with("libc.so"))
    };

    // Fault in clean read-only pages of shared libc.so so smaps reports resident RSS.
    let smaps_init = std::fs::read_to_string("/proc/self/smaps").unwrap();
    for map in parse(&smaps_init)
        .into_iter()
        .filter(|map| map.is_clean_file() && is_libc(map.path))
    {
        let mut addr = map.start;
        while addr < map.end {
            // SAFETY: clean read-only mapping of libc.so, live for process lifetime.
            let _ = unsafe { std::ptr::read_volatile(addr as *const u8) };
            addr = addr.saturating_add(4096);
        }
    }

    let libc_rss_kib = || -> u64 {
        let smaps = std::fs::read_to_string("/proc/self/smaps").unwrap();
        parse(&smaps)
            .into_iter()
            .filter(|map| map.is_clean_file() && is_libc(map.path))
            .map(|map| map.rss_kib)
            .sum()
    };

    let before_kib = libc_rss_kib();
    assert!(before_kib > 0, "libc.so clean RO pages must be resident");

    let libc_ranges = release_pinned(is_libc);
    assert!(libc_ranges > 0, "pinned libc RO PT_LOAD segments advised");

    let after_kib = libc_rss_kib();
    assert!(
        after_kib < before_kib,
        "MADV_DONTNEED must drop shared DSO RSS (before={before_kib} KiB, after={after_kib} KiB)"
    );

    assert_eq!(release_pinned(|_| false), 0);
    assert!(
        map.as_slice().iter().all(|&word| word == SENTINEL),
        "private anonymous memory must never be advised by release_pinned"
    );
}
