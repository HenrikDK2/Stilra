use super::*;
use crate::vk::Device;
use stilra_sys::memory::PixelMemory;

#[test]
fn orphaned_imports_retire_before_completion_and_release_after() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let mut canvas = Canvas::new(
        Rc::new(QuadPipelines::new(Rc::new(device)).unwrap()),
        32,
        32,
    )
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
    drop(uploads.paint().submit().unwrap());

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
