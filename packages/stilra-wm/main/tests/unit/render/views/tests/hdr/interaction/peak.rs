use super::*;
use wm::testing::internals::output::output_size::display_replaced;
use wm_commit_pixels::scaled::rescale::ScaledRescaleStateOps as _;
use wm_gpu_frame::direct::DirectState;

#[stilra_unit::test]
fn a_popup_preserves_the_output_peak_for_all_pq_content_descriptions() {
    for (declared_peak, path) in [(4000., "direct"), (10_000., "direct"), (1000., "copy")] {
        let Some(mut scene) = bright_fullscreen(declared_peak, None) else {
            return;
        };

        check_popup(&mut scene, declared_peak, path);
    }
}

#[stilra_unit::test]
fn scaled_ten_bit_popup_matches_the_unscaled_copy_and_conversion() {
    for (peak, path) in [(1000., "copy"), (4000., "direct")] {
        let Some(mut reference) = bright_fullscreen(peak, Some(1)) else {
            return;
        };

        let mut scaled = bright_fullscreen(peak, Some(2)).expect("same Vulkan device");
        let expected = check_popup(&mut reference, peak, path);
        let actual = check_popup(&mut scaled, peak, path);
        assert!(sample(&expected.0, 24) < sample(&expected.0, 8));
        assert!(actual == expected, "different PQ codes on {path}");
    }
}

fn bright_fullscreen(declared_peak: f32, viewport_scale: Option<i32>) -> Option<Scene> {
    let mut scene = Scene::new(1);
    scene.state.render.gpu = Some(wm_testbed::vulkan::renderer(SIZE)?);
    display_replaced(&mut scene.state, 1, SIZE, 60_000);
    let mut settings = plain_settings();
    settings.peak = Some(1000.);
    start_with_target(&mut scene.state, settings, Pixels::Pending);
    let bounds = scene.state.bounds();
    let index = place(&mut scene, bounds, 1);

    let state = &mut scene.state;
    let mut source = state.render.output_color.as_ref().unwrap().description;
    source.luminance.max = declared_peak;
    let surface = &mut state.surfaces[index];
    surface.hints.color = Some(Box::new(SurfaceColor::described_for_test(source)));
    surface.image.ten_bit = true;
    surface.image.alpha = false;

    let factor = viewport_scale.unwrap_or(1);
    let width = bounds.w / factor;
    let height = bounds.h / factor;
    surface.image.w = width;
    surface.image.h = height;
    surface.image.pixels = wm_core::pixels::PixelStorage::new((width * height * 4) as usize);
    let packed = |nits| {
        let value = code(nits);
        (value | value << 10 | value << 20 | 3 << 30).to_le_bytes()
    };
    // Give both axes detail so a wrong viewport cannot pass on a uniform frame.
    let colors = [packed(4000.), packed(75.)];
    for (i, pixel) in surface
        .image
        .pixels
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        *pixel = match viewport_scale {
            None => colors[0],
            Some(scale) => {
                let x = i % width as usize * scale as usize;
                let y = i / width as usize * scale as usize;
                colors[(x / 16 + y / 8) % 2]
            }
        };
    }

    let id = surface.id;
    state.model.insert_with_geometry(id, None, None);
    state.model.set_fullscreen(id, true);
    if viewport_scale.is_some() {
        let surface = &mut state.surfaces[index];
        surface.image.committed = true;
        surface.scale = wm_output::scale::Scale::ONE;
        surface.scaling.current.destination = Some(SIZE);
        state.rescale_image(index);
    }

    let surface = &state.surfaces[index];
    assert_eq!(surface.scaling.placement.is_some(), factor != 1);
    assert_eq!((surface.image.w, surface.image.h), SIZE);
    wm_commit_pixels::hdr_import::import(state, index);
    Some(scene)
}

fn code(nits: f32) -> u32 {
    (stilra_color::pq_encode(nits) * 1023.).round() as u32
}

fn check_popup(scene: &mut Scene, declared_peak: f32, path: &str) -> (Vec<u8>, Vec<u8>) {
    let state = &mut scene.state;
    assert!(!state.color_reaches_output(&state.surfaces[0]));
    let before = codes(state);
    assert_eq!(paths(state), [Some(path)]);
    let mapped = sample(&before, 8);
    assert!(
        mapped.abs_diff(code(1000.)) <= 1,
        "{declared_peak}-nit source on {path}: code {mapped}, scanline {:?}",
        [0, 32, 256, SIZE.0 / 2, SIZE.0 - 1].map(|x| sample(&before, x))
    );

    let rect = Rect::new(32, 32, 32, 32);
    let popup = place(scene, rect, 2);
    let state = &mut scene.state;
    state.surfaces[popup].image.solid_pixel = Some([255; 4]);
    state.dirty.add(rect);
    let shown = render_codes(state, true);
    assert_eq!(sample(&shown, 8), mapped);
    assert_ne!(sample(&shown, rect.x), sample(&before, rect.x));
    state.surfaces[popup].rect = None;
    state.dirty.add(rect);
    assert!(render_codes(state, true) == before);
    (before, shown)
}
