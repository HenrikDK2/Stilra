#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

const SHOWN: Shown = Shown::Blur {
    first: [0, 0],
    size: [1, 1],
};

#[test]
fn recycled_images_keep_indices_and_do_not_allocate_again_within_a_frame() {
    let Ok(device) = stilra_sys_vulkan_device::Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut effects = EffectImages::default();
    effects.rewind();
    let large = effects.acquire(&graphics, Kind::Layer, 1024, 1024).unwrap();
    let preserved = effects.acquire(&graphics, Kind::Layer, 32, 32).unwrap();
    let handle = effects.get(large).storage.image();
    effects.recycle(large);
    for _ in 0..8 {
        let reused = effects.acquire(&graphics, Kind::Layer, 32, 32).unwrap();
        assert_eq!(reused, large);
        assert_eq!(effects.get(reused).storage.image(), handle);
        effects.recycle(reused);
    }
    assert_eq!(effects.images.len(), 2);
    assert_ne!(effects.get(preserved).storage.image(), handle);
    effects.rewind();
    let small = effects.acquire(&graphics, Kind::Layer, 32, 32).unwrap();
    assert_eq!(small, preserved);
    let small_handle = effects.get(small).storage.image();
    for _ in 0..IDLE_FRAMES {
        effects.rewind();
        let small = effects.acquire(&graphics, Kind::Layer, 32, 32).unwrap();
        assert_eq!(effects.get(small).storage.image(), small_handle);
    }
    assert_eq!(effects.images.len(), 1);
}

#[test]
fn memory_breakdown_keeps_retired_cache_allocations_without_reaping() {
    let device = match stilra_sys_vulkan_device::Device::open(0) {
        Ok(device) => device,
        Err(error) => {
            eprintln!("skipped: no Vulkan device: {error}");
            return;
        }
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut effects = EffectImages::default();
    let index = effects.acquire(&graphics, Kind::Layer, 13, 17).unwrap();
    let pooled = effects.get(index).storage.allocation_bytes();
    effects.cache(&graphics, 9, [0, 0], [40, 17]).unwrap();
    let retired = effects.caches[&9].image.storage.allocation_bytes();
    effects.cache(&graphics, 9, [0, 0], [13, 17]).unwrap();
    let cached = effects.caches[&9].image.storage.allocation_bytes();
    assert!(pooled > 0 && cached > 0 && retired > 0);
    for _ in 0..2 {
        assert_eq!(effects.allocations(), [pooled, cached, retired]);
        assert_eq!(
            effects.cache_memory().collect::<Vec<_>>(),
            [(9, (16, 32), cached)]
        );
        assert_eq!(
            effects.bytes(),
            effects.get(index).bytes() + effects.caches[&9].image.bytes()
        );
    }
    assert_eq!(
        (
            effects.images.len(),
            effects.caches.len(),
            effects.retired.len()
        ),
        (1, 1, 1)
    );
}

#[test]
fn release_all_pooled_frees_last_frame_images_and_preserves_caches() {
    let Ok(device) = stilra_sys_vulkan_device::Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut effects = EffectImages::default();
    assert!(!effects.has_pooled());

    effects.rewind();
    let idx = effects.acquire(&graphics, Kind::Layer, 256, 256).unwrap();
    assert!(effects.has_pooled());
    assert!(effects.get(idx).bytes() > 0);
    effects.cache(&graphics, 7, [0, 0], [16, 16]).unwrap();
    let cache_bytes = effects.caches[&7].image.bytes();

    // At 0 FPS idle, `used == frame`, so `release_idle` would retain the image.
    effects.release_idle();
    assert!(effects.has_pooled());

    // `release_all_pooled` reclaims all pooled scratch images while keeping caches.
    effects.release_all_pooled();
    assert!(!effects.has_pooled());
    assert_eq!(effects.images.len(), 0);
    assert_eq!(effects.bytes(), cache_bytes);
    assert!(effects.cached(7).is_some());
}

/// A window dragged over the blur grid moves its cells every frame and needs one more or
/// less along an edge.
#[test]
fn moving_cells_reuse_the_cache_image_and_are_all_written_again() {
    let Ok(device) = stilra_sys_vulkan_device::Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut effects = EffectImages::default();
    let mut images = Vec::new();

    for step in 0..60 {
        effects.rewind();
        let cells = [step, step / 2];
        // 32 and 33 lie on either side of a rounding step.
        let size = [32 + step % 2, 20 + step % 3];
        assert!(effects.cache(&graphics, 3, cells, size).unwrap());
        let cache = effects.cached_mut(3).unwrap();
        assert_eq!((cache.cells, cache.size), (cells, size));
        assert!(!cache.written, "old texels must not be preserved");
        cache.written = true;
        images.push(cache.image.storage.image());

        assert!(!effects.cache(&graphics, 3, cells, size).unwrap());
        assert!(effects.cached(3).unwrap().written);
    }

    images.dedup();
    assert_eq!(
        images.len(),
        2,
        "one image, and one more for the larger size"
    );

    // A much smaller window gives the memory back.
    effects.cache(&graphics, 3, [0, 0], [4, 4]).unwrap();
    let image = &effects.cached(3).unwrap().image;
    assert_eq!((image.width, image.height), (16, 16));
}

#[test]
fn held_images_serve_no_other_request_and_are_freed_like_the_rest() {
    let Ok(device) = stilra_sys_vulkan_device::Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut effects = EffectImages::default();
    effects.rewind();
    let kept = effects.acquire(&graphics, Kind::Layer, 64, 64).unwrap();
    let handle = effects.get(kept).storage.image();
    effects.hold(5, kept, SHOWN);

    for _ in 0..IDLE_FRAMES * 2 {
        assert!(effects.holds(5));
        effects.rewind();
        let other = effects.acquire(&graphics, Kind::Layer, 64, 64).unwrap();
        assert_ne!(effects.get(other).storage.image(), handle);
        let held = effects.held(5, SHOWN).unwrap();
        assert_eq!(effects.get(held).storage.image(), handle);
        assert_eq!(effects.images.len(), 2);
    }

    // Out of use, it goes when any other image would, and says so a frame ahead.
    for _ in 1..IDLE_FRAMES {
        assert!(effects.holds(5));
        effects.rewind();
    }
    assert!(!effects.holds(5));
    effects.rewind();
    assert!(effects.held(5, SHOWN).is_none());
    assert_eq!(effects.images.len(), 0);

    // Released, it serves the next request without another allocation.
    let kept = effects.acquire(&graphics, Kind::Layer, 64, 64).unwrap();
    effects.hold(5, kept, SHOWN);
    effects.rewind();
    effects.release_held(|_| false);
    effects.acquire(&graphics, Kind::Layer, 64, 64).unwrap();
    assert_eq!(effects.images.len(), 1);
}

#[test]
fn idle_predecessor_cannot_change_a_live_index() {
    let Ok(device) = stilra_sys_vulkan_device::Device::open(0) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut effects = EffectImages::default();
    effects.rewind();
    effects.acquire(&graphics, Kind::Layer, 64, 64).unwrap();
    effects.rewind();

    let live = effects.acquire(&graphics, Kind::Layer, 128, 128).unwrap();
    let handle = effects.get(live).storage.image();
    effects.hold(7, live, SHOWN);
    effects.release_idle();
    assert_eq!(effects.get(live).storage.image(), handle);
    assert_eq!(effects.held(7, SHOWN), Some(live));
    assert_eq!(effects.bytes(), effects.get(live).bytes());
    let replacement = effects.acquire(&graphics, Kind::Layer, 64, 64).unwrap();
    effects.hold(7, replacement, SHOWN);
    assert_eq!(effects.held(7, SHOWN), Some(replacement));
}
