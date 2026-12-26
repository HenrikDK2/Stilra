//! Names for memory mappings, so `/proc/self/smaps` says which subsystem owns a region.
//!
//! Anonymous mappings are labelled `[anon:stilra:<owner>]` through
//! `PR_SET_VMA_ANON_NAME`; memfds are labelled `/memfd:stilra:<owner>`. Kernels without
//! the prctl (before 5.17, or built without `CONFIG_ANON_VMA_NAME`) ignore the request.
use std::{
    ffi::{CStr, c_void},
    os::raw::c_ulong,
    sync::{Mutex, PoisonError},
};

/// Regions this process named, kept in-process too: the kernel label is missing on kernels
/// without `CONFIG_ANON_VMA_NAME`, and the profiler must still attribute them.
type Region = (usize, usize, &'static CStr);

static REGISTRY: Mutex<Vec<Region>> = Mutex::new(Vec::new());

fn remember(start: usize, len: usize, label: &'static CStr) {
    let mut table = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(row) = table.iter_mut().find(|row| row.0 == start) {
        *row = (start, len, label);
    } else {
        table.push((start, len, label));
    }
}

/// Newest shm pools kept: `(inode, client pid)`, so the profiler can split pool mappings
/// by the client that owns them. Old entries are overwritten; a stale inode is harmless.
const POOLS: usize = 1024;

static POOL_OWNERS: Mutex<([(u64, u32); POOLS], usize)> = Mutex::new(([(0, 0); POOLS], 0));

/// Record that the pool file with `inode` belongs to client `pid`.
pub fn pool_owner(inode: u64, pid: u32) {
    let mut table = POOL_OWNERS.lock().unwrap_or_else(PoisonError::into_inner);
    let slot = table.1 % POOLS;
    table.0[slot] = (inode, pid);
    table.1 += 1;
}

/// Recorded `(inode, pid)` pairs, newest overwriting oldest.
pub fn pool_owners() -> Vec<(u64, u32)> {
    let table = POOL_OWNERS.lock().unwrap_or_else(PoisonError::into_inner);

    table.0.iter().copied().filter(|row| row.0 != 0).collect()
}

/// Forget the region that starts at `address`, once it is unmapped or moved.
pub fn unname(address: *const c_void) {
    let start = address.addr() & !4095;
    let mut table = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);

    if let Some(slot) = table.iter().position(|row| row.0 == start) {
        table.swap_remove(slot);
    }
}

/// Named regions as `(start, len, label)`, for attributing mappings in `smaps`.
pub fn regions() -> Vec<(usize, usize, &'static str)> {
    let table = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);

    table
        .iter()
        .filter_map(|&(start, len, label)| Some((start, len, label.to_str().ok()?)))
        .collect()
}

unsafe extern "C" {
    fn prctl(option: i32, ...) -> i32;
}

/// `PR_SET_VMA` from `<linux/prctl.h>`.
const PR_SET_VMA: i32 = 0x5356_4d41;

/// `PR_SET_VMA_ANON_NAME` from `<linux/prctl.h>`.
const PR_SET_VMA_ANON_NAME: c_ulong = 0;

/// Label the pages covering `len` bytes at `address` with `label`, a `c"stilra:<owner>"`
/// literal of printable ASCII without `[`, `]` or `\`. Failure is silent: the label is
/// diagnostic only.
///
/// ```
/// let page = [0u8; 4096];
/// stilra_sys_runtime::vma::name(page.as_ptr().cast(), page.len(), c"stilra:doc");
/// ```
pub fn name(address: *const c_void, len: usize, label: &'static CStr) {
    let start = address.addr() & !4095;
    let end = (address.addr() + len).next_multiple_of(4096);
    remember(start, end - start, label);

    // SAFETY: the kernel only reads `label` (NUL terminated, static) and edits its own
    // bookkeeping for the range; a range it does not accept fails with an error code.
    unsafe {
        prctl(
            PR_SET_VMA,
            PR_SET_VMA_ANON_NAME,
            start as c_ulong,
            (end - start) as c_ulong,
            label.as_ptr().addr() as c_ulong,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_retains_more_than_256_regions_and_unname_removes_them() {
        let base = 0x1000_0000usize;
        for i in 0..300usize {
            remember(base + i * 4096, 4096, c"stilra:test");
        }
        let all = regions();
        assert!(all.iter().any(|&(start, _, _)| start == base + 299 * 4096));
        for i in 0..300usize {
            unname((base + i * 4096) as *const c_void);
        }
        assert!(
            !regions()
                .iter()
                .any(|&(start, _, _)| start >= base && start < base + 300 * 4096)
        );
    }
}
