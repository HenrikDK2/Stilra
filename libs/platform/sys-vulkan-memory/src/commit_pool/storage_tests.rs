#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

#[test]
fn repeated_single_texture_frames_reuse_both_capacities() {
    let mut pool = CommitCopies::default();
    pool.inflight.reserve(4);
    let flight = pool.inflight.as_ptr();
    let pending = Vec::with_capacity(4);
    let saved = pending.as_ptr();
    pool.keep_list(pending);
    for id in 0..512 {
        let list = pool.list(id);
        assert_eq!(list.as_ptr(), saved);
        assert!(list.capacity() >= 4);
        let used = pool.pending.remove(&id).unwrap();
        pool.keep_list(used);
        // SAFETY: no device, so nothing is pending.
        unsafe { pool.complete() };
        assert_eq!(pool.inflight.as_ptr(), flight);
        assert!(pool.inflight.capacity() >= 4);
    }
}

#[test]
fn exceptional_frame_sizes_do_not_pin_large_vectors() {
    let mut pool = CommitCopies::default();
    pool.inflight.reserve(MAX_RECORDS + 1);
    // SAFETY: no device, so nothing is pending.
    unsafe { pool.complete() };
    pool.keep_list(Vec::with_capacity(MAX_RECORDS + 1));
    assert_eq!(pool.inflight.capacity(), 0);
    assert!(pool.lists.is_empty());
}

#[test]
fn empty_lists_are_bounded_and_idle_trim_releases_storage() {
    let mut pool = CommitCopies::default();
    for _ in 0..100 {
        pool.keep_list(Vec::with_capacity(4));
    }
    assert_eq!(pool.lists.len(), FREE_BUFFERS);
    // SAFETY: no device, so nothing is pending.
    unsafe { pool.trim(0) };
    assert!(pool.lists.is_empty());
    assert_eq!(pool.bytes(), 0);
}
