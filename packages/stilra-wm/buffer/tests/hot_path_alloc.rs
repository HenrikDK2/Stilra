//! Isolated process counting the allocations of the per-frame shm row diff.

use std::os::unix::fs::FileExt;
use std::sync::Arc;
use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use stilra_sys::event::Poll;
use stilra_sys::memory::{Mapping, OutputMemory, anonymous_file};
use stilra_sys_vulkan::vk::Canvas;
use wm_buffer::shm::Buffer;
use wm_buffer::shm::copies::{Prepared, RowCopy, ShmCopies, Waiting, Wake};
use wm_buffer::shm::rows::{DiffParams, PendingRows, RowDiff, RowHistory, diff_with_abort};
use wm_core_api::layout::Rect;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

/// One test: the counter is process wide, so parallel tests would count each other.
#[test]
fn row_diffs_allocate_only_for_a_new_row_table() {
    an_unchanged_frame_allocates_nothing_and_a_changed_one_does();
    warm_row_diffs_do_not_allocate();
    warm_copy_thread_diffs_do_not_allocate();
}

const SIDE: usize = 256;
const STRIDE: usize = SIDE * 4;

fn count_allocs(mut work: impl FnMut()) -> u64 {
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let (after, _) = allocation_totals();

    after - before
}

fn an_unchanged_frame_allocates_nothing_and_a_changed_one_does() {
    let (mut backing, file) = OutputMemory::new(STRIDE * SIDE).expect("memory");
    let map = Mapping::new(&file, STRIDE * SIDE).expect("mapping");
    let rect = Rect::new(0, 0, SIDE as i32, SIDE as i32);
    let diff = |previous: Option<&Arc<Vec<u64>>>| -> RowDiff {
        diff_with_abort(DiffParams {
            spare: &mut Default::default(),
            map: &map,
            source: 0,
            stride: STRIDE,
            rect,
            previous: previous.map_or(&[], |rows| rows.as_slice()),
            previous_arc: previous,
            epoch: 0,
            allow_abort: true,
        })
        .expect("readable")
    };
    let baseline = diff(None).hashes;
    // Arms the thread-local hash scratch.
    diff(Some(&baseline));

    let unchanged = count_allocs(|| {
        for _ in 0..100 {
            let found = diff(Some(&baseline));
            assert!(Arc::ptr_eq(&found.hashes, &baseline));
            assert!(found.bands.as_ref().is_some_and(Vec::is_empty));
        }
    });
    assert_eq!(unchanged, 0, "unchanged frame");

    backing.fill_pixels(0, SIDE, 0xff00_1122);
    let changed = count_allocs(|| assert!(diff(Some(&baseline)).bands.is_some()));
    println!("allocations of a frame with one changed row: {changed}");
    assert!(changed > 0, "a changed frame builds a new row table");
}

const SIZE: i32 = 512;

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

/// The same frames through the copy thread: the job, its handles and the diff it computes.
fn warm_copy_thread_diffs_do_not_allocate() {
    let (_socket, peer) = std::os::unix::net::UnixStream::pair().unwrap();
    let display = wayland_server::Display::<()>::new().unwrap();
    let client = display.handle().insert_client(peer, Arc::new(())).unwrap();
    let buffer = Buffer::test_shm(&client, SIZE, SIZE);
    let bounds = Rect::new(0, 0, SIZE, SIZE);
    let poll = Poll::new().unwrap();
    let mut copies = ShmCopies::<Canvas>::default();
    let mut rows = RowHistory::default();
    // The damage list the commit hands back, as `lazy` does.
    let mut list = Vec::new();
    // The table the first commit leaves behind: without one no diff pays.
    let mut seed = RowHistory::default();
    let baseline = seed.bands(PendingRows::Inline, &[bounds], bounds, &buffer, || {
        Some(&buffer.map)
    });
    assert_eq!(baseline, Ok(None));
    rows.seed(seed.shared_hashes().to_vec());
    let mut frame = |value: u8| {
        buffer.file.write_all_at(&[value], 0).unwrap();
        let mut damage = std::mem::take(&mut list);
        damage.clear();
        damage.push(bounds);
        let wake = Wake {
            poll: &poll,
            token: 1,
        };
        let copy = RowCopy {
            surface: 7,
            buffer: &buffer,
            damage,
            plain: true,
            rows: &rows,
            hash_only: true,
        };
        let ticket = copies
            .copy_rows(copy, &mut Waiting::default(), None, &wake)
            .unwrap();
        while !ticket.ready() {
            copies.wait(None);
        }

        let Prepared::Hashed { damage, diff, .. } = copies.take(&ticket) else {
            // An unpaid diff arrives with the copy, as after a dense frame.
            panic!("every measured diff pays");
        };

        list = damage;
        let bands = rows
            .bands(PendingRows::Hashed(diff), &list, bounds, &buffer, || None)
            .unwrap();
        rows.recycle(bands.unwrap());
    };

    // Unchanged and one-changed-row frames; the first turns grow the reused storage.
    let values = [1, 2, 2, 3];
    values
        .iter()
        .cycle()
        .take(16)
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
