use super::*;

#[test]
fn recycled_images_keep_indices_and_do_not_allocate_again_within_a_frame() {
    let Ok(device) = crate::vk::Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut effects = EffectImages::default();
    effects.rewind();
    let large = effects.acquire(&graphics, Kind::Layer, 1024, 1024).unwrap();
    let preserved = effects.acquire(&graphics, Kind::Layer, 32, 32).unwrap();
    let handle = effects.get(large).image;
    effects.recycle(large);
    for _ in 0..8 {
        let reused = effects.acquire(&graphics, Kind::Layer, 32, 32).unwrap();
        assert_eq!(reused, large);
        assert_eq!(effects.get(reused).image, handle);
        effects.recycle(reused);
    }
    assert_eq!(effects.images.len(), 2);
    assert_ne!(effects.get(preserved).image, handle);
    effects.rewind();
    let small = effects.acquire(&graphics, Kind::Layer, 32, 32).unwrap();
    assert_eq!(small, preserved);
    let small_handle = effects.get(small).image;
    for _ in 0..IDLE_FRAMES {
        effects.rewind();
        let small = effects.acquire(&graphics, Kind::Layer, 32, 32).unwrap();
        assert_eq!(effects.get(small).image, small_handle);
    }
    assert_eq!(effects.images.len(), 1);
}

#[test]
fn memory_breakdown_keeps_retired_cache_allocations_without_reaping() {
    let device = match crate::vk::Device::open(0) {
        Ok(device) => device,
        Err(error) => {
            eprintln!("skipped: no Vulkan device: {error}");
            return;
        }
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut effects = EffectImages::default();
    let index = effects.acquire(&graphics, Kind::Layer, 13, 17).unwrap();
    let pooled = effects.images[index].allocation_bytes;
    effects.cache(&graphics, 9, [0, 0], [12, 16]).unwrap();
    let retired = effects.caches[&9].image.allocation_bytes;
    effects.cache(&graphics, 9, [0, 0], [13, 17]).unwrap();
    let cached = effects.caches[&9].image.allocation_bytes;
    assert!(pooled > 0 && cached > 0 && retired > 0);
    for _ in 0..2 {
        assert_eq!(effects.allocations(), [pooled, cached, retired]);
        assert_eq!(
            effects.cache_memory().collect::<Vec<_>>(),
            [(9, (13, 17), cached)]
        );
        assert_eq!(
            effects.bytes(),
            effects.images[index].bytes() + effects.caches[&9].image.bytes()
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
    let Ok(device) = crate::vk::Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut effects = EffectImages::default();
    assert!(!effects.has_pooled());

    effects.rewind();
    let idx = effects.acquire(&graphics, Kind::Layer, 256, 256).unwrap();
    assert!(effects.has_pooled());
    assert!(effects.images[idx].bytes() > 0);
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
