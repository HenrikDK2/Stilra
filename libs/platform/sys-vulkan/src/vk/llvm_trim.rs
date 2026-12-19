//! Returns `libLLVM` and cold `libvulkan_radeon.so` read-only pages to the kernel.
//!
//! Mesa links radv and lavapipe against `libLLVM` (BIND_NOW), so loading either driver maps it
//! and relocation, constructors and fault-around leave ~80 MiB resident although radv compiles
//! with ACO and never runs LLVM. `MADV_PAGEOUT` is skipped by the kernel on shared folios
//! (`libLLVM` is shared across processes), so we pin target DSOs via `dlopen(RTLD_NOLOAD |
//! RTLD_NODELETE)` and issue `MADV_DONTNEED` strictly on clean read-only non-RELRO `PT_LOAD`
//! segments (`clean_maps::release_pinned`). Lavapipe JIT-compiles with LLVM, so it keeps its
//! pages. After `QuadPipelines::new` builds its static pipelines, cold `libvulkan_radeon.so`
//! compiler text/rodata is released the same way.
use std::fs;

const MADV_PAGEOUT: i32 = 21;

unsafe extern "C" {
    fn madvise(addr: *mut std::ffi::c_void, len: usize, advice: i32) -> i32;
}

/// Release `libLLVM` mappings; returns resident KiB of those mappings before and after.
///
/// `vk-llvm-dontneed` pins `libLLVM*` with `RTLD_NODELETE` and issues `MADV_DONTNEED` on
/// verified read-only `PT_LOAD` segments via `clean_maps::release_pinned`.
pub(super) fn release(driver: &str) -> (u64, u64) {
    // opt-switch: owner=lead since=2026-12-16
    let pageout = stilra_sys::opt!("vk-llvm-pageout");
    // opt-switch: owner=lead since=2026-12-16
    let dontneed = stilra_sys::opt!("vk-llvm-dontneed");

    if !(pageout || dontneed) || driver.contains("llvmpipe") {
        return (0, 0);
    }

    if pageout {
        stilra_sys::opt_active!("vk-llvm-pageout");
    }
    if dontneed {
        stilra_sys::opt_active!("vk-llvm-dontneed");
    }

    let before = resident_kib();

    if dontneed {
        stilra_sys_proc::clean_maps::release_pinned(is_llvm_path);
    }

    if pageout && let Ok(maps) = fs::read_to_string("/proc/self/maps") {
        for (start, end) in llvm_ranges(&maps) {
            // SAFETY: the range is a live mapping of this process; PAGEOUT never alters contents.
            unsafe {
                madvise(start as *mut _, end - start, MADV_PAGEOUT);
            }
        }
    }

    (before, resident_kib())
}

/// Release cold `libvulkan_radeon.so` read-only segments after static pipeline creation.
pub(super) fn release_radeon(driver: &str) -> usize {
    // opt-switch: owner=lead since=2026-12-16
    if !stilra_sys::opt!("vk-llvm-dontneed") || driver.contains("llvmpipe") {
        return 0;
    }

    stilra_sys::opt_active!("vk-llvm-dontneed");
    stilra_sys_proc::clean_maps::release_pinned(is_radeon_path)
}

/// Address ranges of `/proc/self/maps` lines whose file is a `libLLVM` shared object.
fn llvm_ranges(maps: &str) -> Vec<(usize, usize)> {
    maps.lines()
        .filter(|line| is_llvm_path(line))
        .filter_map(|line| {
            let (start, end) = line.split_whitespace().next()?.split_once('-')?;
            Some((
                usize::from_str_radix(start, 16).ok()?,
                usize::from_str_radix(end, 16).ok()?,
            ))
        })
        .collect()
}

fn is_llvm_path(path: &str) -> bool {
    path.rsplit('/')
        .next()
        .is_some_and(|name| name.starts_with("libLLVM"))
}

fn is_radeon_path(path: &str) -> bool {
    path.rsplit('/')
        .next()
        .is_some_and(|name| name.starts_with("libvulkan_radeon.so"))
}

/// Resident KiB of all `libLLVM` mappings, from `/proc/self/smaps`.
pub fn resident_kib() -> u64 {
    let Ok(smaps) = fs::read_to_string("/proc/self/smaps") else {
        return 0;
    };
    let (mut inside, mut total) = (false, 0);

    for line in smaps.lines() {
        if line.as_bytes().first().is_some_and(u8::is_ascii_hexdigit) && line.contains('-') {
            inside = is_llvm_path(line);
        } else if inside && let Some(rest) = line.strip_prefix("Rss:") {
            total += rest
                .trim()
                .trim_end_matches("kB")
                .trim()
                .parse()
                .unwrap_or(0);
        }
    }

    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_llvm_and_radeon_files_are_selected() {
        let maps = "7f00-7f10 r--p 0 00:1 5 /nix/store/x-llvm/lib/libLLVM.so.21.1\n\
                    7f20-7f30 r-xp 0 00:1 6 /nix/store/x/lib/libvulkan_radeon.so\n\
                    7f40-7f50 rw-p 0 00:00 0 \n";

        assert_eq!(llvm_ranges(maps), [(0x7f00, 0x7f10)]);
        assert!(is_radeon_path("/nix/store/x/lib/libvulkan_radeon.so"));
        assert!(!is_radeon_path("/nix/store/x/lib/libLLVM.so.21.1"));
        assert!(!is_radeon_path("/nix/store/x/lib/libvulkan_lvp.so"));
    }

    #[test]
    fn pageout_shrinks_resident_llvm_on_lavapipe_host() {
        let Ok(device) = super::super::Device::open(0) else {
            return;
        };
        let (before, after) = release("test-driver");
        println!("libLLVM resident {before} KiB -> {after} KiB");
        drop(device);

        assert!(after <= before);
        assert_eq!(release("llvmpipe"), (0, 0), "lavapipe keeps its pages");
        assert_eq!(release_radeon("llvmpipe"), 0, "lavapipe skips radeon trim");
    }
}
