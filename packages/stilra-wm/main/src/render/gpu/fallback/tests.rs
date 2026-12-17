use super::*;
use crate::state::PixelStorage;

#[path = "test_client.rs"]
mod client;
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
        assert!(state.surfaces[0].lazy);
        assert!(!state.surfaces[0].pixels_lost);
        assert!(!state.surfaces[0].rows.hashes().is_empty());
        preparations += 1;
    });

    assert_eq!(preparations, 1);
    let surface = &wire.state.surfaces[0];
    assert!(!surface.lazy);
    assert!(surface.pixels_lost);
    assert_eq!(surface.pixels.len(), BYTES);
    assert!(surface.pixels.iter().all(|&pixel| pixel == 0));
    assert!(surface.rows.hashes().is_empty());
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
            surface.pixels = PixelStorage::new(BYTES);
            surface.lazy = false;
            surface.forget_row_hashes();
        }
    });

    let next = wire.configures();
    assert_eq!(next.len(), 1, "the missing image needs a repaint request");
    assert_eq!(next[0].size, previous.size);
    assert_eq!(next[0].states, previous.states);
    assert_ne!(next[0].serial, previous.serial);
    assert_eq!(
        wire.state.surfaces[0].configured,
        Some((WIDTH, HEIGHT, true, false))
    );
    assert!(wire.state.surfaces[0].pixels_lost);
    assert!(!wire.state.surfaces[0].lazy);
    assert!(!wire.state.surfaces[0].resend_configure);

    prepare_pixels(&mut wire.state, false, |_, _| {});
    assert!(
        wire.configures().is_empty(),
        "the non-lazy placeholder is already owned"
    );
    assert!(wire.state.surfaces[0].pixels_lost);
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
        surface.pixels = PixelStorage::new(BYTES);
        surface.pixels.fill(0x9a);
        surface.lazy = false;
        surface.forget_row_hashes();
    });

    assert_eq!(reads, 1);
    assert!(wire.configures().is_empty());
    let surface = &wire.state.surfaces[0];
    assert!(!surface.lazy);
    assert!(!surface.pixels_lost);
    assert!(surface.pixels.iter().all(|&pixel| pixel == 0x9a));
    assert_eq!((surface.image_w, surface.image_h), (WIDTH, HEIGHT));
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
                surface.pixels.to_vec(),
                (surface.image_w, surface.image_h),
                surface.rect,
                surface.configured,
            )
        })
        .collect();

    prepare_pixels(&mut wire.state, false, |_, _| {});

    assert!(wire.configures().is_empty());
    for (surface, (pixels, size, rect, configured)) in wire.state.surfaces.iter().zip(before) {
        assert_eq!(&*surface.pixels, pixels);
        assert_eq!((surface.image_w, surface.image_h), size);
        assert_eq!(surface.rect, rect);
        assert_eq!(surface.configured, configured);
        assert!(!surface.lazy);
        assert!(!surface.pixels_lost);
    }
}
