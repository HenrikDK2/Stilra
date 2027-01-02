//! Isolated process proving the diff of an shm commit allocates nothing once warm.

use std::os::unix::fs::FileExt;
use std::sync::Arc;
use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use stilra_sys::memory::{Mapping, anonymous_file};
use wm_buffer::shm::Buffer;
use wm_buffer::shm::rows::{PendingRows, RowHistory};
use wm_core_api::layout::Rect;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const SIZE: i32 = 512;

#[test]
fn warm_row_diffs_do_not_allocate() {
    let stride = SIZE as usize * 4;
    let file = anonymous_file().unwrap();
    file.set_len((stride * SIZE as usize) as u64).unwrap();
    let map = Mapping::new(&file, stride * SIZE as usize).unwrap();
    // Only the buffer's pool offset and pitch are read: the rows come from `map`.
    let (_socket, peer) = std::os::unix::net::UnixStream::pair().unwrap();
    let display = wayland_server::Display::<()>::new().unwrap();
    let client = display.handle().insert_client(peer, Arc::new(())).unwrap();
    let buffer = Buffer::test_shm(&client, SIZE, SIZE);
    let bounds = Rect::new(0, 0, SIZE, SIZE);
    let mut rows = RowHistory::default();
    let mut frame = |value: u8| {
        file.write_all_at(&[value], 0).unwrap();
        let bands = rows
            .bands(PendingRows::Inline, &[bounds], bounds, &buffer, || {
                Some(&map)
            })
            .unwrap();
        if let Some(bands) = bands {
            assert!(bands.len() <= 1);
            rows.recycle(bands);
        }
    };
    // Unchanged and one-changed-row frames; the first turns grow the reused storage.
    let values = [1, 2, 2, 3];
    values
        .iter()
        .cycle()
        .take(8)
        .for_each(|&value| frame(value));

    let before = allocation_totals();
    count_allocations(true);
    values
        .iter()
        .cycle()
        .take(100)
        .for_each(|&value| frame(value));
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
