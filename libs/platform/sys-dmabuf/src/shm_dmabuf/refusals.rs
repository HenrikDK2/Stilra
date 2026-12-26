//! Every reason a client buffer keeps the CPU copy path.
use super::{Layout, admit, wrap_image};
use crate::dmabuf::Udmabuf;
use crate::shm_route::{Cause, Step};
use std::os::fd::{AsFd, AsRawFd};
use stilra_sys::memory::anonymous_file;
use stilra_sys::syscall::fcntl;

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
fn an_unsealed_pool_is_refused_and_its_seals_stay_untouched() {
    let Ok(device) = Udmabuf::open() else {
        eprintln!("skipped: /dev/udmabuf does not open");
        return;
    };

    let pool = anonymous_file().unwrap();
    pool.set_len(8192).unwrap();
    // Written pages: a hole is its own refusal (`backing`).
    std::os::unix::fs::FileExt::write_all_at(&pool, &[7; 8192], 0).unwrap();

    assert!(wrap_image(&device, pool.as_fd(), &layout(0, 16, 4, 4), 64 << 20).is_err());

    // SAFETY: integer command on a live descriptor.
    let seals = unsafe { fcntl(pool.as_raw_fd(), F_GET_SEALS) };
    assert_eq!(seals, 0, "the wm never seals a client's file");

    // An image that ends past the pool is refused by the kernel.
    stilra_sys::memory::seal_size(&pool).unwrap();
    assert!(wrap_image(&device, pool.as_fd(), &layout(0, 16, 4, 4), 64 << 20).is_ok());
    assert!(wrap_image(&device, pool.as_fd(), &layout(8192, 16, 4, 4), 64 << 20).is_err());
}

#[test]
fn unsealed_write_sealed_and_non_page_aligned_pools_fail_before_ioctl() {
    use std::os::unix::fs::FileExt;
    use stilra_sys::syscall::{F_ADD_SEALS, F_SEAL_FUTURE_WRITE, F_SEAL_SHRINK, F_SEAL_WRITE};

    let unsealed = anonymous_file().unwrap();
    unsealed.set_len(8192).unwrap();
    unsealed.write_all_at(&[1; 8192], 0).unwrap();
    let error = super::check_pool(unsealed.as_fd()).unwrap_err();
    assert_eq!(super::ineligible_step(&error), Some(Step::ShrinkSeal));
    assert!(super::ineligible(&error), "{error}");
    assert_eq!(error.raw_os_error(), None, "must fail before ioctl");

    for seal_flag in [F_SEAL_WRITE, F_SEAL_FUTURE_WRITE] {
        let write_sealed = anonymous_file().unwrap();
        write_sealed.set_len(8192).unwrap();
        assert_eq!(
            // SAFETY: live descriptor, integer seal mask.
            unsafe {
                fcntl(
                    write_sealed.as_raw_fd(),
                    F_ADD_SEALS,
                    F_SEAL_SHRINK | seal_flag,
                )
            },
            0
        );
        let error = super::check_pool(write_sealed.as_fd()).unwrap_err();
        assert_eq!(super::ineligible_step(&error), Some(Step::WriteSeal));
        assert!(super::ineligible(&error), "{error}");
        assert_eq!(error.raw_os_error(), None, "must fail before ioctl");
    }

    let unaligned = anonymous_file().unwrap();
    let len = 3 * super::page_size() as u64 + 100;
    unaligned.set_len(len).unwrap();
    unaligned.write_all_at(&vec![2; len as usize], 0).unwrap();
    stilra_sys::memory::seal_size(&unaligned).unwrap();
    let file_size = super::check_pool(unaligned.as_fd()).unwrap();
    assert_eq!(file_size, len);
    let (start, pinned) = super::pages(0, len).unwrap();
    assert_eq!((start, pinned), (0, 4 * super::page_size() as u64));
    let error = super::check_range_fits(start, pinned, file_size).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    assert!(!super::ineligible(&error), "size mismatch is per-buffer");
    assert_eq!(
        Cause::of(&error, Step::Populated),
        Cause::new(Step::PoolSize, 0)
    );
}

#[test]
fn a_refused_layout_names_its_step() {
    let image = Layout {
        width: 64,
        height: 64,
        stride: 64 * 4,
        offset: 0,
    };
    let over_the_limit = super::admitted_pages(&image, 4096).unwrap_err();

    assert_eq!(
        Cause::of(&over_the_limit, Step::Populated),
        Cause::new(Step::Layout, 0)
    );
}
