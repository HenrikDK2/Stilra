//! A pool that shrinks poisons its mapping for good; the next attempt maps it again.

use super::*;
use stilra_sys_vulkan::vk::Canvas;
type Job = super::Job<Canvas>;
use crate::shm::{
    rows::{PendingRows, RowHistory, Unreadable},
    tests::client,
};
use std::{borrow::Cow, os::unix::fs::FileExt};
use wayland_server::Display;

const WIDTH: i32 = 512;
const HEIGHT: i32 = 512;

fn inline(
    history: &mut RowHistory,
    buffer: &Buffer,
    map: &Mapping,
    bounds: Rect,
) -> Result<Option<Vec<Rect>>, Unreadable> {
    history.bands(PendingRows::Inline, &[bounds], bounds, buffer, || Some(map))
}

/// A pitched buffer, one pixel of padding per row.
fn pool() -> Buffer {
    let display = Display::new().unwrap();
    let mut buffer = Buffer::test_shm(&client(&display), WIDTH + 1, HEIGHT);
    buffer.w = WIDTH;
    restore(&buffer);
    buffer
}

fn restore(buffer: &Buffer) {
    buffer
        .file
        .write_all_at(&vec![83; buffer.stride * buffer.h as usize], 0)
        .unwrap();
}

fn poison(buffer: &Buffer) {
    buffer.file.set_len(0).unwrap();
    assert!(!packed::copy_mapping(
        &buffer.map,
        &buffer.file,
        0,
        buffer.stride,
        WIDTH as usize * 4,
        &mut vec![0; WIDTH as usize * HEIGHT as usize * 4],
    ));
    assert_poisoned(&buffer.map);
}

fn assert_poisoned(map: &Mapping) {
    assert!(!map.read_image(0, 4, 4, 1, |_| {
        panic!("a poisoned mapping must not call its reader")
    }));
}

#[test]
fn background_diff_job_recovers_before_hashing() {
    let buffer = pool();
    let bounds = Rect::new(0, 0, WIDTH, HEIGHT);
    let expected = rows::diff(&buffer.map, 0, buffer.stride, bounds, &[], 7)
        .unwrap()
        .hashes;
    poison(&buffer);
    restore(&buffer);
    let worker = Background::with_jobs("recover-diff", run).unwrap();
    worker.submit(Job {
        id: 1,
        surface: 13,
        state: Arc::new(AtomicU8::new(QUEUED)),
        file: buffer.file.clone(),
        map: buffer.map.clone(),
        stride: buffer.stride,
        parts: Vec::new(),
        pixel_job: None,
        diff: Some(rows::Request {
            rect: bounds,
            source: 0,
            previous: expected.clone(),
            epoch: 7,
            allow_abort: false,
            spare: Default::default(),
        }),
    });
    assert!(
        stilra_sys::event::wait_readable(worker.as_fd(), std::time::Duration::from_secs(5))
            .unwrap()
    );
    let mut results = Vec::new();
    worker.finished(&mut results);
    assert_eq!(results.len(), 1);
    let done = results.pop().unwrap();
    assert!(done.ran && done.ok);
    let diff = done.diff.unwrap();
    assert_eq!(diff.hashes, expected);
    assert_eq!(diff.bands, Some(Vec::new()));
    assert_poisoned(&buffer.map);
}

#[test]
fn newly_faulted_diff_and_copy_view_fails_until_the_next_attempt() {
    let buffer = pool();
    let bounds = Rect::new(0, 0, WIDTH, HEIGHT);
    let view = buffer.read_mapping().unwrap();
    assert!(matches!(view, Cow::Borrowed(_)));
    assert_eq!(Arc::strong_count(&buffer.map), 1);
    let mut history = RowHistory::default();
    assert!(inline(&mut history, &buffer, &view, bounds).is_ok());

    poison(&buffer);
    restore(&buffer);
    assert!(inline(&mut history, &buffer, &view, bounds).is_err());
    let mut pixels = vec![19; WIDTH as usize * HEIGHT as usize * 4];
    assert!(!packed::copy_mapping(
        &view,
        &buffer.file,
        0,
        buffer.stride,
        WIDTH as usize * 4,
        &mut pixels,
    ));
    assert!(pixels.iter().all(|&byte| byte == 19));
    drop(view);

    let next = buffer.read_mapping().unwrap();
    assert!(matches!(next, Cow::Owned(_)));
    assert!(!Arc::ptr_eq(&next, &buffer.map));
    assert_eq!(
        inline(&mut history, &buffer, &next, bounds).unwrap(),
        Some(Vec::new()),
    );
    assert!(packed::copy_mapping(
        &next,
        &buffer.file,
        0,
        buffer.stride,
        WIDTH as usize * 4,
        &mut pixels,
    ));
    assert!(pixels.iter().all(|&byte| byte == 83));
    assert_poisoned(&buffer.map);
}
