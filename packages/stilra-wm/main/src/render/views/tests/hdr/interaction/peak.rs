use super::*;

#[stilra_unit::test]
fn a_popup_preserves_the_output_peak_for_all_pq_content_descriptions() {
    for (declared_peak, path) in [(4000., "direct"), (10_000., "direct"), (1000., "copy")] {
        let Some(mut scene) = bright_fullscreen(declared_peak) else {
            return;
        };

        check_popup(&mut scene, declared_peak, path);
    }
}

fn bright_fullscreen(declared_peak: f32) -> Option<Scene> {
    let mut scene = Scene::new(1);
    scene.state.render.gpu = Some(crate::gpu::test_vulkan::renderer(SIZE)?);
    scene.state.display_replaced(1, SIZE, 60_000);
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
    surface.image.pixels = crate::state::PixelStorage::new((bounds.w * bounds.h * 4) as usize);
    let value = code(4000.);
    let packed = (value | value << 10 | value << 20 | 3 << 30).to_le_bytes();

    surface.image.pixels.as_chunks_mut::<4>().0.fill(packed);
    let id = surface.id;
    state.model.insert_with_geometry(id, None, None);
    state.model.set_fullscreen(id, true);
    hdr_surface::import(state, index);
    Some(scene)
}

fn code(nits: f32) -> u32 {
    (stilra_color::pq_encode(nits) * 1023.).round() as u32
}

fn check_popup(scene: &mut Scene, declared_peak: f32, path: &str) {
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
}
