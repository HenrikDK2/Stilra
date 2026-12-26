use super::{PixelMemory, orphaned_pixel_bytes, pixel_lease_waits};

#[test]
fn touched_tracks_mutable_access_without_mincore() {
    let empty = PixelMemory::default();
    assert!(!empty.touched());

    let mut pixels = PixelMemory::new(4096);
    assert!(!pixels.touched());
    let _read = &pixels[0];
    assert!(!pixels.touched());
    pixels[0] = 42;
    assert!(pixels.touched());

    let dense = PixelMemory::for_full_write(2 * 1024 * 1024);
    assert!(!dense.touched());
}

#[test]
fn readers_share_a_lazy_lease_and_release_before_resize() {
    let mut pixels = PixelMemory::new(4096);
    pixels[0] = 37;
    assert!(pixels.leases.get().is_none());
    let first = pixels.lend(0..1);
    let second = pixels.lend(0..16);
    assert!(std::sync::Arc::ptr_eq(&first.leases, &second.leases));
    drop(first);
    let reader = std::thread::spawn(move || {
        while !second.revoked() {
            std::thread::yield_now();
        }
        assert_eq!(second.bytes()[0], 37);
    });
    let before = pixel_lease_waits();
    pixels.resize(8192).unwrap();
    reader.join().unwrap();
    assert!(!pixels.lend(0..1).revoked());
    let after = pixel_lease_waits();
    assert!(after.0 > before.0 && after.1 > before.1);
}

/// Copy-on-write orphans pins too, so it runs in a child process: the parent's
/// orphan counter stays exact for `orphaned_pins_count_until_they_drop`.
#[test]
fn writes_during_a_device_read_land_in_fresh_pages() {
    if std::env::var_os("STILRA_PIXEL_READ_TEST_CHILD").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "memory::pixels::tests::writes_during_a_device_read_land_in_fresh_pages",
            ])
            .env("STILRA_PIXEL_READ_TEST_CHILD", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let mut pixels = PixelMemory::new(2 * 4096);
    pixels.fill(1);
    let pin = pixels.pin().unwrap();
    let read = pin.device_read();

    // Every mutable path copies away from the pages the device reads.
    pixels[0] = 9;
    let moved = pixels.pin().unwrap();
    assert_ne!(moved.address(), pin.address());
    // SAFETY: the pin keeps the old pages mapped and initialized.
    let old = unsafe { std::slice::from_raw_parts(pin.address() as *const u8, 2 * 4096) };
    assert!(
        old.iter().all(|byte| *byte == 1),
        "the device's pages changed"
    );
    assert_eq!((pixels[0], pixels[1], pixels[8191]), (9, 1, 1));
    assert_eq!(orphaned_pixel_bytes(), 2 * 4096);

    // Writes through the fresh pages still copy while the read lives: a new import
    // could have been recorded from them meanwhile.
    let second = moved.device_read();
    pixels.fill(4);
    assert_ne!(pixels.pin().unwrap().address(), moved.address());
    drop((second, moved));

    drop(read);
    drop(pin);
    assert_eq!(orphaned_pixel_bytes(), 0);
    let settled = pixels.pin().unwrap().address();
    pixels[0] = 3;
    assert_eq!(
        pixels.pin().unwrap().address(),
        settled,
        "no read: write in place"
    );
}

/// Only this test orphans pins in this test binary, so the counter is exact here.
#[test]
fn orphaned_pins_count_until_they_drop() {
    let pixels = PixelMemory::new(3 * 4096);
    let pin = pixels.pin().unwrap();
    assert_eq!(orphaned_pixel_bytes(), 0);
    drop(pixels);
    assert_eq!(orphaned_pixel_bytes(), 3 * 4096);
    drop(pin);
    assert_eq!(orphaned_pixel_bytes(), 0);

    let pixels = PixelMemory::new(4096);
    drop(pixels.pin());
    drop(pixels);
    assert_eq!(orphaned_pixel_bytes(), 0);
}
