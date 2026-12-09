//! Every reason a client buffer keeps the CPU copy path.
use super::{CLIENT_PIN_LIMIT, Layout, Pins, admit, wrap_image};
use crate::dmabuf::Udmabuf;
use crate::memory::anonymous_file;
use crate::syscall::fcntl;
use std::os::fd::{AsFd, AsRawFd};

const F_GET_SEALS: i32 = 1034;

fn layout(offset: u64, stride: u64, width: u32, height: u32) -> Layout {
    Layout {
        offset,
        stride,
        width,
        height,
    }
}

#[test]
fn layouts_a_gpu_copy_cannot_address_are_refused() {
    let limit = 64 << 20;

    // Firefox at scale 2 and a buffer packed at a pixel-aligned byte offset qualify.
    assert_eq!(
        admit(&layout(0, 17488, 4372, 2498), limit).unwrap(),
        (17488 * 2498, 43_687_936)
    );
    assert!(admit(&layout(100, 140, 33, 7), limit).is_ok());

    for refused in [
        layout(0, 16, 0, 4),            // empty
        layout(0, 16, 4, 0),            // empty
        layout(0, 12, 4, 4),            // rows overlap
        layout(0, 18, 4, 4),            // stride is not whole pixels
        layout(2, 16, 4, 4),            // offset is not a whole pixel
        layout(u64::MAX - 3, 16, 4, 4), // offset + span overflows
        layout(0, u64::MAX - 3, 4, 4),  // stride * height overflows
    ] {
        assert!(admit(&refused, limit).is_err(), "{refused:?}");
    }
}

#[test]
fn images_past_the_size_limit_are_refused_before_any_system_call() {
    // 5120x2880 fits 64 MB; 6016x3384 (81 MB) does not.
    assert!(admit(&layout(0, 5120 * 4, 5120, 2880), 64 << 20).is_ok());
    assert!(admit(&layout(0, 6016 * 4, 6016, 3384), 64 << 20).is_err());

    // The limit counts pinned pages, not image bytes.
    assert!(admit(&layout(4092, 4, 1, 2), 4096).is_err());
    assert!(admit(&layout(4092, 4, 1, 2), 8192).is_ok());
}

#[test]
fn a_client_pins_at_most_its_limit() {
    let mut pins = Pins::new(CLIENT_PIN_LIMIT);
    let window = 43_687_936;

    // Six scale-2 Firefox buffers fit 256 MiB; the seventh copies.
    for _ in 0..6 {
        assert!(pins.charge("firefox", window));
    }

    assert!(!pins.charge("firefox", window));
    assert_eq!(pins.used(&"firefox"), 6 * window);

    // Other clients have their own budget.
    assert!(pins.charge("thunderbird", window));

    // Destroying a buffer returns its bytes.
    pins.release(&"firefox", window);
    assert!(pins.charge("firefox", window));

    for _ in 0..6 {
        pins.release(&"firefox", window);
    }

    assert_eq!(pins.used(&"firefox"), 0);
    pins.release(&"firefox", window);
    assert_eq!(pins.used(&"firefox"), 0);
    assert!(!pins.charge("huge", u64::MAX));
}

#[test]
fn an_unsealed_pool_is_refused_and_its_seals_stay_untouched() {
    let Ok(device) = Udmabuf::open() else {
        eprintln!("skipped: /dev/udmabuf does not open");
        return;
    };

    let pool = anonymous_file().unwrap();
    pool.set_len(8192).unwrap();

    assert!(wrap_image(&device, pool.as_fd(), &layout(0, 16, 4, 4), 64 << 20).is_err());

    // SAFETY: integer command on a live descriptor.
    let seals = unsafe { fcntl(pool.as_raw_fd(), F_GET_SEALS) };
    assert_eq!(seals, 0, "the wm never seals a client's file");

    // An image that ends past the pool is refused by the kernel.
    crate::memory::seal_size(&pool).unwrap();
    assert!(wrap_image(&device, pool.as_fd(), &layout(0, 16, 4, 4), 64 << 20).is_ok());
    assert!(wrap_image(&device, pool.as_fd(), &layout(8192, 16, 4, 4), 64 << 20).is_err());
}
