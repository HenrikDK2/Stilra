#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use crate::prelude::*;
use crate::vk::Area;
use crate::vk::Device;
use crate::vk::test_hooks;
use crate::vk::{Canvas, QuadPipelines};
use std::rc::Rc;
use stilra_sys::memory::PixelMemory;

#[test]
fn orphaned_imports_retire_before_completion_and_release_after() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    // SAFETY: the canvas is private to this function or test.
    let mut canvas = unsafe {
        Canvas::new(
            Rc::new(QuadPipelines::new(Rc::new(device)).unwrap()),
            32,
            32,
        )
    }
    .unwrap();
    let area = Area {
        x: 0,
        y: 0,
        width: 32,
        height: 32,
    };
    let mut owned = PixelMemory::new(4096);
    owned.fill(0x55);
    let other_pin = owned.pin().unwrap();
    let directly_reaped = PixelMemory::new(4096);
    let mut filtered = PixelMemory::new(4096);
    let mut uploads = canvas.uploads().unwrap();
    for (id, pin) in [
        (1, other_pin.clone()),
        (2, directly_reaped.pin().unwrap()),
        (3, filtered.pin().unwrap()),
    ] {
        uploads.texture(id, 32, 32, true).unwrap();
        if !uploads.write_pinned(id, area, &pin, 0, 128).unwrap() {
            eprintln!("skipped: no Vulkan host pointer import");
            return;
        }
    }

    uploads.retain(|id| id != 3);
    assert_eq!(uploads.canvas.pixels.len(), 2);
    assert_eq!(uploads.canvas.retired_pixels.len(), 1);

    std::thread::spawn(move || drop(owned)).join().unwrap();
    uploads.retain(|_| true);
    assert_eq!(uploads.canvas.pixels.len(), 2, "another pin is still live");

    drop(other_pin);
    uploads.retain(|_| true);
    assert!(!uploads.canvas.pixels.contains_key(&1));
    assert_eq!(uploads.canvas.retired_pixels.len(), 2);
    drop(uploads.paint().unwrap().submit().unwrap());

    drop(directly_reaped);
    canvas.reap_completed().unwrap();
    assert!(canvas.pixels.is_empty());
    assert!(canvas.retired_pixels.is_empty());
    filtered
        .resize(8192)
        .expect("the filtered import was released");

    let mut result = [0; 4096];
    canvas.read_texture(1, &mut result).unwrap();
    assert_eq!(result, [0x55; 4096]);
}

#[test]
fn moving_row_crop_rebinds_pages_and_keeps_inflight_uploads() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    // SAFETY: the canvas is private to this function or test.
    let mut canvas = unsafe {
        Canvas::new(
            Rc::new(QuadPipelines::new(Rc::new(device)).unwrap()),
            32,
            32,
        )
    }
    .unwrap();
    let area = Area {
        x: 0,
        y: 0,
        width: 32,
        height: 32,
    };
    let mut pixels = PixelMemory::new(256 * 1024);
    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(1, 32, 32, true).unwrap();
    for (index, start) in [128, 128 * 1024 + 128].into_iter().enumerate() {
        pixels[start..start + 4096].fill(0x33 + index as u8);
    }
    let (a, offset_a) = pixels.pin_region(128..128 + 4096).unwrap();
    let start = 128 * 1024 + 128;
    let (b, offset_b) = pixels.pin_region(start..start + 4096).unwrap();
    if !uploads.write_pinned(1, area, &a, offset_a, 128).unwrap() {
        eprintln!("skipped: no Vulkan host pointer import");
        return;
    }
    assert!(!uploads.write_pinned(1, area, &b, offset_b, 128).unwrap());
    uploads.texture(2, 32, 32, true).unwrap();
    assert!(!uploads.write_pinned(2, area, &b, offset_b, 128).unwrap());
    drop(uploads.paint().unwrap().submit().unwrap());
    let mut result = [0; 4096];
    canvas.read_texture(1, &mut result).unwrap();
    assert_eq!(result, [0x33; 4096]);
    let mut uploads = canvas.uploads().unwrap();
    assert!(uploads.write_pinned(1, area, &b, offset_b, 128).unwrap());
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.read_texture(1, &mut result).unwrap();
    assert_eq!(result, [0x34; 4096]);

    let other = PixelMemory::new(4096);
    let mut uploads = canvas.uploads().unwrap();
    assert!(uploads.write_pinned(1, area, &b, offset_b, 128).unwrap());
    uploads.order_upload_writes();
    assert!(
        uploads
            .write_pinned(1, area, &other.pin().unwrap(), 0, 128)
            .unwrap()
    );
    // The original mapping is now retired, still in use by the first copy.
    assert!(!uploads.write_pinned(1, area, &a, offset_a, 128).unwrap());
    drop(uploads.paint().unwrap().submit().unwrap());
    drop(a);
    drop(b);
    drop(pixels);
    canvas.read_texture(1, &mut result).unwrap();
    assert_eq!(result, [0; 4096]);
}

#[test]
fn cpu_writes_never_land_in_pages_an_upload_still_reads() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    // SAFETY: the canvas is private to this function or test.
    let mut canvas = unsafe {
        Canvas::new(
            Rc::new(QuadPipelines::new(Rc::new(device)).unwrap()),
            32,
            32,
        )
    }
    .unwrap();
    let area = Area {
        x: 0,
        y: 0,
        width: 32,
        height: 32,
    };
    let mut pixels = PixelMemory::new(4096);
    pixels.fill(0x55);
    let uploaded = pixels.pin().unwrap();
    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(1, 32, 32, true).unwrap();
    if !uploads.write_pinned(1, area, &uploaded, 0, 128).unwrap() {
        eprintln!("skipped: no Vulkan host pointer import");
        return;
    }

    drop(uploads.paint().unwrap().submit().unwrap());

    // The submission may still be copying from `uploaded`: the write must move away.
    pixels[0] = 0xaa;
    let written = pixels.pin().unwrap();
    assert!(
        !written.same_mapping(&uploaded),
        "CPU wrote into pages the GPU reads"
    );
    // SAFETY: the pin keeps the uploaded page mapped and initialized.
    assert_eq!(unsafe { *(uploaded.address() as *const u8) }, 0x55);
    drop(uploaded);

    // Completion ends the read: the next frame's import may be written in place.
    canvas.completed().unwrap();
    canvas.reap_completed().unwrap();
    let mut uploads = canvas.uploads().unwrap();
    assert!(uploads.write_pinned(1, area, &written, 0, 128).unwrap());
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();
    canvas.reap_completed().unwrap();
    pixels[1] = 0xbb;
    assert!(
        pixels.pin().unwrap().same_mapping(&written),
        "settled import still copies"
    );
}

#[test]
fn failed_host_import_keeps_other_bindings_and_allows_retry() {
    let Ok(device) = Device::open(0) else {
        return eprintln!("skipped: no Vulkan device");
    };
    if !device.host_import() {
        return eprintln!("skipped: no host import");
    }

    let mut graphics = QuadPipelines::new(Rc::new(device)).unwrap();
    test_hooks::hook_pipelines(&mut graphics);
    let graphics = Rc::new(graphics);
    // SAFETY: the canvas is private to this function or test.
    let mut canvas = unsafe { Canvas::new(graphics, 32, 32) }.unwrap();
    let area = Area {
        x: 0,
        y: 0,
        width: 32,
        height: 32,
    };
    let small = PixelMemory::new(4096);
    let large = PixelMemory::new(8192);
    let a = small.pin().unwrap();
    let b = large.pin().unwrap();
    let mut uploads = canvas.uploads().unwrap();
    for id in [1, 2] {
        uploads.texture(id, 32, 32, true).unwrap();
    }

    assert!(uploads.write_pinned(1, area, &a, 0, 128).unwrap());
    let original = uploads.canvas.pixels[&1].handle();
    test_hooks::fail_next_buffer();
    assert!(!uploads.write_pinned(2, area, &b, 0, 128).unwrap());
    assert!(uploads.write_pinned(1, area, &a, 0, 128).unwrap());
    assert_eq!(uploads.canvas.pixels[&1].handle(), original);
    assert!(uploads.write_pinned(2, area, &b, 0, 128).unwrap());
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();
}
