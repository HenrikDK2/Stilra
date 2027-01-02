use wm_core::pixels::PixelStorage;
use wm_gpu_frame::fallback::*;
use wm_state::State;

pub(crate) mod client;
use client::{BYTES, HEIGHT, WIDTH, Wire};

#[stilra_unit::test]
fn failed_completion_skips_texture_readback_and_recovers_after_dma_preparation() {
    let mut wire = Wire::new();
    assert_eq!(wire.configures().len(), 1);
    wire.make_lazy();
    let mut preparations = 0;

    prepare_pixels(&mut wire.state, false, |state, can_readback| {
        assert!(
            !can_readback,
            "the failed renderer must not read its textures"
        );
        // DMA preparation still precedes the existing lost-pixel transition.
        assert!(state.surfaces[0].image.upload.lazy);
        assert!(!state.surfaces[0].image.upload.lost);
        assert!(!state.surfaces[0].image.upload.rows.hashes().is_empty());
        preparations += 1;
    });

    assert_eq!(preparations, 1);
    let surface = &wire.state.surfaces[0];
    assert!(!surface.image.upload.lazy);
    assert!(surface.image.upload.lost);
    assert_eq!(surface.image.pixels.len(), BYTES);
    assert!(surface.image.pixels.iter().all(|&pixel| pixel == 0));
    assert!(surface.image.upload.rows.hashes().is_empty());
    assert_eq!(wire.configures().len(), 1);
}

#[stilra_unit::test]
fn failed_replacement_requests_the_same_configure_instead_of_accepting_blank_pixels() {
    let mut wire = Wire::new();
    let previous = wire.configures().pop().unwrap();
    wire.make_lazy();

    prepare_pixels(&mut wire.state, false, |state, can_readback| {
        if can_readback {
            // Inject materialize_from's failed-readback result, without Vulkan or SHM copying.
            let surface = &mut state.surfaces[0];
            surface.image.pixels = PixelStorage::new(BYTES);
            surface.image.upload.lazy = false;
            surface.image.upload.rows.discard();
        }
    });

    let next = wire.configures();
    assert_eq!(next.len(), 1, "the missing image needs a repaint request");
    assert_eq!(next[0].size, previous.size);
    assert_eq!(next[0].states, previous.states);
    assert_ne!(next[0].serial, previous.serial);
    assert_eq!(
        wire.state.surfaces[0].configures.sent,
        Some(wm_state::Configure {
            w: WIDTH,
            h: HEIGHT,
            active: true,
            fullscreen: false,
        })
    );
    assert!(wire.state.surfaces[0].image.upload.lost);
    assert!(!wire.state.surfaces[0].image.upload.lazy);
    assert!(!wire.state.surfaces[0].configures.resend);

    prepare_pixels(&mut wire.state, false, |_, _| {});
    assert!(
        wire.configures().is_empty(),
        "the non-lazy placeholder is already owned"
    );
    assert!(wire.state.surfaces[0].image.upload.lost);
}

#[stilra_unit::test]
fn confirmed_replacement_keeps_the_healthy_readback_without_requesting_repaint() {
    let mut wire = Wire::new();
    assert_eq!(wire.configures().len(), 1);
    wire.make_lazy();
    let mut reads = 0;

    prepare_pixels(&mut wire.state, true, |state, can_readback| {
        assert!(can_readback);
        reads += 1;
        let surface = &mut state.surfaces[0];
        surface.image.pixels = PixelStorage::new(BYTES);
        surface.image.pixels.fill(0x9a);
        surface.image.upload.lazy = false;
        surface.image.upload.rows.discard();
    });

    assert_eq!(reads, 1);
    assert!(wire.configures().is_empty());
    let surface = &wire.state.surfaces[0];
    assert!(!surface.image.upload.lazy);
    assert!(!surface.image.upload.lost);
    assert!(surface.image.pixels.iter().all(|&pixel| pixel == 0x9a));
    assert_eq!((surface.image.w, surface.image.h), (WIDTH, HEIGHT));
}

#[stilra_unit::test]
fn failed_replacement_preserves_already_available_cpu_pixels() {
    let mut wire = Wire::new();
    assert_eq!(wire.configures().len(), 1);
    let before: Vec<_> = wire
        .state
        .surfaces
        .iter()
        .map(|surface| {
            (
                surface.image.pixels.to_vec(),
                (surface.image.w, surface.image.h),
                surface.rect,
                surface.configures.sent,
            )
        })
        .collect();

    prepare_pixels(&mut wire.state, false, |_, _| {});

    assert!(wire.configures().is_empty());
    for (surface, (pixels, size, rect, configured)) in wire.state.surfaces.iter().zip(before) {
        assert_eq!(&*surface.image.pixels, pixels);
        assert_eq!((surface.image.w, surface.image.h), size);
        assert_eq!(surface.rect, rect);
        assert_eq!(surface.configures.sent, configured);
        assert!(!surface.image.upload.lazy);
        assert!(!surface.image.upload.lost);
    }
}
