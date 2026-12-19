//! Pinned-ELF `MADV_DONTNEED` for clean read-only `PT_LOAD` segments.
//!
//! Enumerates loaded ELF objects via `dl_iterate_phdr`, pins matching shared libraries
//! with `dlopen(path, RTLD_LAZY | RTLD_NOLOAD | RTLD_NODELETE)` *before* reading their
//! segment addresses (the main executable `dlpi_name == ""` is inherently pinned for the
//! process lifetime), filters strictly to clean read-only file-backed `PT_LOAD` pages
//! excluding any `PT_GNU_RELRO` or writable segment overlap, and advises `MADV_DONTNEED`.
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs;

const MADV_DONTNEED: c_int = 4;
const RTLD_LAZY: c_int = 0x1;
const RTLD_NOLOAD: c_int = 0x4;
const RTLD_NODELETE: c_int = 0x1000;

pub(super) const PT_LOAD: u32 = 1;
pub(super) const PT_GNU_RELRO: u32 = 0x6474_e552;
pub(super) const PF_W: u32 = 2;
pub(super) const PF_R: u32 = 4;

#[cfg(target_pointer_width = "64")]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ElfPhdr {
    pub(super) p_type: u32,
    pub(super) p_flags: u32,
    pub(super) p_offset: usize,
    pub(super) p_vaddr: usize,
    pub(super) p_paddr: usize,
    pub(super) p_filesz: usize,
    pub(super) p_memsz: usize,
    pub(super) p_align: usize,
}

#[cfg(target_pointer_width = "32")]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ElfPhdr {
    pub(super) p_type: u32,
    pub(super) p_offset: usize,
    pub(super) p_vaddr: usize,
    pub(super) p_paddr: usize,
    pub(super) p_filesz: usize,
    pub(super) p_memsz: usize,
    pub(super) p_flags: u32,
    pub(super) p_align: usize,
}

#[repr(C)]
struct DlPhdrInfo {
    dlpi_addr: usize,
    dlpi_name: *const c_char,
    dlpi_phdr: *const ElfPhdr,
    dlpi_phnum: u16,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(size_of::<ElfPhdr>() == 56);
    assert!(std::mem::offset_of!(ElfPhdr, p_flags) == 4);
    assert!(std::mem::offset_of!(ElfPhdr, p_vaddr) == 16);
    assert!(std::mem::offset_of!(ElfPhdr, p_filesz) == 32);
    assert!(std::mem::offset_of!(ElfPhdr, p_memsz) == 40);
    assert!(std::mem::offset_of!(DlPhdrInfo, dlpi_addr) == 0);
    assert!(std::mem::offset_of!(DlPhdrInfo, dlpi_name) == 8);
    assert!(std::mem::offset_of!(DlPhdrInfo, dlpi_phdr) == 16);
    assert!(std::mem::offset_of!(DlPhdrInfo, dlpi_phnum) == 24);
};

type PhdrCallback =
    unsafe extern "C" fn(info: *mut DlPhdrInfo, size: usize, data: *mut c_void) -> c_int;

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> c_int;
}

unsafe extern "C" {
    fn dl_iterate_phdr(callback: PhdrCallback, data: *mut c_void) -> c_int;
    fn getpagesize() -> c_int;
    fn madvise(addr: *mut c_void, len: usize, advice: c_int) -> c_int;
}

const MIN_INFO_SIZE: usize = std::mem::offset_of!(DlPhdrInfo, dlpi_phnum) + size_of::<u16>();

fn align_down(addr: usize, page: usize) -> usize {
    addr & !(page - 1)
}

fn align_up(addr: usize, page: usize) -> Option<usize> {
    addr.checked_add(page - 1).map(|sum| sum & !(page - 1))
}

/// Subtract `excluded` intervals from `intervals`, keeping non-empty subranges.
fn subtract_ranges(intervals: &mut Vec<(usize, usize)>, excluded: &[(usize, usize)]) {
    for &(ex_start, ex_end) in excluded {
        let mut next = Vec::with_capacity(intervals.len());
        for &(start, end) in intervals.iter() {
            if ex_end <= start || ex_start >= end {
                next.push((start, end));
            } else {
                if start < ex_start {
                    next.push((start, ex_start));
                }
                if ex_end < end {
                    next.push((ex_end, end));
                }
            }
        }
        *intervals = next;
    }
}

/// Full-page read-only file-backed `PT_LOAD` ranges for one ELF object, excluding
/// every page overlapping `PT_GNU_RELRO` or a writable `PT_LOAD` segment.
pub(super) fn select_ro_segments(
    base: usize,
    phdrs: &[ElfPhdr],
    page_size: usize,
) -> Vec<(usize, usize)> {
    if !page_size.is_power_of_two() || page_size == 0 {
        return Vec::new();
    }

    let mut excluded = Vec::new();
    for phdr in phdrs {
        let is_relro = phdr.p_type == PT_GNU_RELRO;
        let is_writable_load = phdr.p_type == PT_LOAD && (phdr.p_flags & PF_W) != 0;
        if (is_relro || is_writable_load) && phdr.p_memsz > 0 {
            let start = align_down(base.wrapping_add(phdr.p_vaddr), page_size);
            let raw_end = base.wrapping_add(phdr.p_vaddr).saturating_add(phdr.p_memsz);
            let end = align_up(raw_end, page_size).unwrap_or(usize::MAX);
            if start < end {
                excluded.push((start, end));
            }
        }
    }

    let mut ranges = Vec::new();
    for phdr in phdrs {
        if phdr.p_type != PT_LOAD || (phdr.p_flags & PF_R) == 0 || (phdr.p_flags & PF_W) != 0 {
            continue;
        }
        let file_bytes = phdr.p_filesz.min(phdr.p_memsz);
        if file_bytes == 0 {
            continue;
        }
        let raw_start = base.wrapping_add(phdr.p_vaddr);
        let Some(start) = align_up(raw_start, page_size) else {
            continue;
        };
        let end = align_down(raw_start.saturating_add(file_bytes), page_size);
        if start < end {
            ranges.push((start, end));
        }
    }

    subtract_ranges(&mut ranges, &excluded);
    ranges
}

fn is_vdso(name: &str) -> bool {
    name.starts_with("linux-vdso") || name == "[vdso]"
}

fn exe_path() -> String {
    fs::canonicalize("/proc/self/exe")
        .or_else(|_| fs::read_link("/proc/self/exe"))
        .ok()
        .and_then(|path| path.into_os_string().into_string().ok())
        .unwrap_or_default()
}

/// Pin each matched DSO via `RTLD_NOLOAD | RTLD_NODELETE` so it can never be unmapped.
fn pin_dso(path: &CString) -> bool {
    // SAFETY: `path` is a NUL-terminated string from `dl_iterate_phdr`.
    // `RTLD_NOLOAD` never loads a new library; `RTLD_NODELETE` permanently pins an already-loaded
    // DSO; `dlclose` restores the refcount while keeping `NODELETE` latched.
    unsafe {
        let handle = dlopen(path.as_ptr(), RTLD_LAZY | RTLD_NOLOAD | RTLD_NODELETE);
        if handle.is_null() {
            return false;
        }
        dlclose(handle);
        true
    }
}

struct Discover<'a> {
    want: &'a dyn Fn(&str) -> bool,
    candidates: Vec<CString>,
}

unsafe extern "C" fn discover_cb(info: *mut DlPhdrInfo, size: usize, data: *mut c_void) -> c_int {
    if info.is_null() || size < MIN_INFO_SIZE {
        return 0;
    }
    // SAFETY: `dl_iterate_phdr` passes a valid `DlPhdrInfo` of at least `MIN_INFO_SIZE` bytes
    // and our `Discover` pointer.
    let (info, state) = unsafe { (&*info, &mut *data.cast::<Discover<'_>>()) };
    if info.dlpi_name.is_null() {
        return 0;
    }
    // SAFETY: `dlpi_name` is a NUL-terminated string owned by the dynamic linker for this call.
    let raw = unsafe { CStr::from_ptr(info.dlpi_name) };
    let Ok(name) = raw.to_str() else {
        return 0;
    };
    if !name.is_empty() && !is_vdso(name) && (state.want)(name) {
        state.candidates.push(raw.to_owned());
    }
    0
}

struct Collect<'a> {
    include_exe: bool,
    pinned: &'a [CString],
    page_size: usize,
    ranges: Vec<(usize, usize)>,
}

unsafe extern "C" fn collect_cb(info: *mut DlPhdrInfo, size: usize, data: *mut c_void) -> c_int {
    if info.is_null() || size < MIN_INFO_SIZE {
        return 0;
    }
    // SAFETY: `dl_iterate_phdr` passes a valid `DlPhdrInfo` and our `Collect` pointer.
    let (info, state) = unsafe { (&*info, &mut *data.cast::<Collect<'_>>()) };
    if info.dlpi_name.is_null() || info.dlpi_phdr.is_null() || info.dlpi_phnum == 0 {
        return 0;
    }
    // SAFETY: `dlpi_name` is a NUL-terminated string valid for this callback.
    let raw = unsafe { CStr::from_ptr(info.dlpi_name) };
    let selected = if raw.to_bytes().is_empty() {
        state.include_exe
    } else {
        state.pinned.iter().any(|path| path.as_c_str() == raw)
    };
    if !selected {
        return 0;
    }
    // SAFETY: `dlpi_phdr` points to `dlpi_phnum` `ElfPhdr` entries for this loaded ELF object.
    let phdrs = unsafe { std::slice::from_raw_parts(info.dlpi_phdr, usize::from(info.dlpi_phnum)) };
    state
        .ranges
        .extend(select_ro_segments(info.dlpi_addr, phdrs, state.page_size));
    0
}

/// Drop resident PTEs for clean read-only `PT_LOAD` segments of pinned ELF objects whose
/// path satisfies `want`, using `MADV_DONTNEED`.
///
/// The main executable (`dlpi_name == ""`, matched against `/proc/self/exe`) is inherently
/// pinned for the process lifetime. Any matching shared object is first pinned with
/// `dlopen(path, RTLD_LAZY | RTLD_NOLOAD | RTLD_NODELETE)` *before* its segment addresses are
/// read, so `MADV_DONTNEED` can never race with `munmap` or hit private anonymous memory.
pub fn release_pinned(want: impl Fn(&str) -> bool) -> usize {
    let page_size = {
        // SAFETY: `getpagesize` takes no arguments and returns the positive OS page size.
        let size = unsafe { getpagesize() };
        usize::try_from(size).unwrap_or(0)
    };
    if !page_size.is_power_of_two() || page_size == 0 {
        return 0;
    }

    let exe = exe_path();
    let include_exe = want(&exe);

    let mut discover = Discover {
        want: &want,
        candidates: Vec::new(),
    };
    // SAFETY: callback only reads `DlPhdrInfo` and pushes owned `CString`s into `discover`.
    unsafe { dl_iterate_phdr(discover_cb, (&raw mut discover).cast()) };

    let pinned: Vec<CString> = discover.candidates.into_iter().filter(pin_dso).collect();
    if !include_exe && pinned.is_empty() {
        return 0;
    }

    let mut collect = Collect {
        include_exe,
        pinned: &pinned,
        page_size,
        ranges: Vec::new(),
    };
    // SAFETY: every selected DSO in `pinned` is already `RTLD_NODELETE` (and the main exe is
    // permanently mapped), so its read-only `PT_LOAD` addresses stay valid for process lifetime.
    unsafe { dl_iterate_phdr(collect_cb, (&raw mut collect).cast()) };

    let mut released = 0;
    for (start, end) in collect.ranges {
        let len = end - start;
        // SAFETY: `[start, start + len)` is a full-page clean read-only file-backed `PT_LOAD`
        // subrange (excluding `PF_W` and `PT_GNU_RELRO`) of a permanently pinned ELF object.
        if unsafe { madvise(start as *mut c_void, len, MADV_DONTNEED) } == 0 {
            released += 1;
        }
    }
    released
}

/// Targets safe to permanently pin and `MADV_DONTNEED` during idle trim: the main binary,
/// `libLLVM*`, and `libvulkan_radeon.so`.
fn is_idle_pinned_target(path: &str, exe: &str) -> bool {
    if !exe.is_empty() && path == exe {
        return true;
    }
    path.rsplit('/')
        .next()
        .is_some_and(|name| name.starts_with("libLLVM") || name.starts_with("libvulkan_radeon.so"))
}

pub(super) fn release_pinned_idle(want: &impl Fn(&str) -> bool) -> usize {
    let exe = exe_path();
    release_pinned(|path| is_idle_pinned_target(path, &exe) && want(path))
}
