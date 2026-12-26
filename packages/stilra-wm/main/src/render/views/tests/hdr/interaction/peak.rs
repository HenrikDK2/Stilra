use super::*;

#[stilra_unit::test]
fn a_popup_preserves_tone_mapping_from_4000_to_1000_nits() {
    let Some(mut scene) = native_scene(false) else {
        return;
    };

    let mut settings = plain_settings();
    settings.peak = Some(1000.);
    start_with_target(&mut scene.state, settings, Pixels::Pending);
    let patch = Rect::new(1600, 16, 128, 64);
    let index = place(&mut scene, patch, 1);
    let state = &mut scene.state;
    let mut source = state.render.output_color.as_ref().unwrap().description;
    source.luminance.max = 4000.;
    source.luminance.max_cll = None;
    source.mastering = None;

    let surface = &mut state.surfaces[index];
    surface.hints.color = Some(Box::new(SurfaceColor::described_for_test(source)));
    surface.image.ten_bit = true;
    paint(surface, 0);
    let pq_code = |nits| (stilra_color::pq_encode(nits) * 1023.).round() as u32;
    let value = pq_code(4000.);
    let packed = (value | value << 10 | value << 20 | 3 << 30).to_le_bytes();

    surface.image.pixels.as_chunks_mut::<4>().0.fill(packed);
    hdr_surface::import(state, index);
    assert!(!state.color_reaches_output(&state.surfaces[index]));
    let before = codes(state);
    let mapped = sample(&before, patch.x + 8);
    assert!(
        mapped.abs_diff(pq_code(1000.)) <= 1,
        "tone-mapped code {mapped}"
    );

    let rect = Rect::new(patch.x + 32, 32, 32, 32);
    let popup = place(&mut scene, rect, 2);
    let state = &mut scene.state;
    state.surfaces[popup].image.solid_pixel = Some([255; 4]);
    state.dirty.add(rect);
    let shown = render_codes(state, true);
    assert_eq!(sample(&shown, patch.x + 8), mapped);
    assert_ne!(sample(&shown, rect.x), sample(&before, rect.x));
    state.surfaces[popup].rect = None;
    state.dirty.add(rect);
    assert!(render_codes(state, true) == before);
}
