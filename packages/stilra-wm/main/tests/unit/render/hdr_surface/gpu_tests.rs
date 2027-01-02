use stilra_color::ColorDescription;
use wm_commit_model::hdr_image::Image;
use wm_commit_pixels::hdr_import::begin;
use wm_core::layout::Rect;
use wm_core::pixels::PixelStorage;
use wm_gpu_paint::foreground;

#[stilra_unit::test]
fn begin_keeps_converted_images_pixel_less_across_commits() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let surface = &mut state.surfaces[1];
    surface.mapped = true;
    surface.image.ten_bit = true;
    surface.image.w = 8;
    surface.image.h = 8;
    surface.image.pixels = PixelStorage::new(8 * 8 * 4);
    let mut image = Image::new(ColorDescription::default());
    image.gpu = true;
    surface.image.hdr = Some(Box::new(image));
    let placeholder = surface.image.pixels.as_ptr();

    for _ in 0..2 {
        begin(surface);
        let image = surface.image.hdr.as_ref().unwrap();
        assert!(image.native().0.is_empty());
        assert_eq!(surface.image.pixels.len(), 8 * 8 * 4);
        assert_eq!(surface.image.pixels.as_ptr(), placeholder);
    }
}

#[stilra_unit::test]
fn hdr_content_under_an_opaque_surface_leaves_auto_mode() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let area = wm_core::layout::Rect::new(0, 0, 16, 16);
    for (index, surface) in state.surfaces.iter_mut().enumerate() {
        surface.rect = Some(area);
        surface.image.w = 16;
        surface.image.h = 16;
        surface.image.alpha = false;
        surface.mapped = true;
        surface.decoration.border = false;
        surface.order.layer = index as i8;
        surface.order.root = None;
    }
    state.surfaces[0].hints.color = Some(Box::new(
        wm_commit::color::SurfaceColor::described_for_test(ColorDescription::scrgb()),
    ));
    assert!(!wm_hdr::visibility::content_on(&state, area));
    state.surfaces[1].image.alpha = true;
    assert!(wm_hdr::visibility::content_on(&state, area));
    state.surfaces[1].image.alpha = false;
    state.surfaces[1].rect = Some(wm_core::layout::Rect::new(0, 0, 8, 16));
    assert!(wm_hdr::visibility::content_on(&state, area));
    assert!(!wm_hdr::visibility::content_on(
        &state,
        wm_core::layout::Rect::new(0, 0, 8, 16)
    ));
}

#[stilra_unit::test]
fn only_plain_unscaled_textures_can_replay_above_translucent_hdr() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let surface = &mut state.surfaces[1];
    let area = Rect::new(0, 0, 32, 16);
    surface.rect = Some(area);
    surface.image.w = area.w;
    surface.image.h = area.h;
    surface.image.alpha = true;
    surface.decoration.border = false;
    assert!(foreground::texture(surface));

    surface.material.effects.blur = 1;
    assert!(!foreground::texture(surface));
    surface.material.effects.blur = 0;
    surface.visual = Some(wm_view_model::animation_path::Visual {
        base: area,
        tile: area,
        opacity: 100,
        stretch: false,
        clip: None,
    });
    assert!(!foreground::texture(surface));
    surface.visual = None;
    surface.scaling.current.destination = Some((area.w, area.h));
    surface.scaling.placement = Some(
        surface
            .scaling
            .current
            .place((16, 8), wm_output::scale::Scale::ONE)
            .unwrap(),
    );
    assert!(!foreground::texture(surface));
    surface.scaling.placement = None;
    assert!(foreground::texture(surface));
}
