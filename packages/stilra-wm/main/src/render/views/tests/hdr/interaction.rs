//! An ordinary SDR popup must leave unchanged HDR pixels at their original luminance.
use super::*;

// The central strip of the 5120×1440 reproduction keeps the dither phase
// and actual horizontal coordinates without repeated full-height readbacks.
const SIZE: (i32, i32) = (5120, 96);
const ORIGINS: [i32; 3] = [384, 2496, 4608];

fn codes(state: &mut State) -> Vec<u8> {
    state.gpu_compose_dumb(false).unwrap();
    let gpu = state.render.gpu.as_mut().unwrap();
    gpu.core.canvas.dump_codes().unwrap().unwrap()
}

fn sample(bytes: &[u8], x: i32) -> u32 {
    let at = (48 * SIZE.0 + x) as usize * 4;
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) & 1023
}

fn place(scene: &mut Scene, rect: Rect, layer: i8) -> usize {
    let id = scene.state.surfaces.len() as u32 + 4;
    let index = scene.surface(0, id);
    let surface = &mut scene.state.surfaces[index];
    surface.rect = Some(rect);
    surface.mapped = true;
    surface.decoration.border = false;
    surface.image.w = rect.w;
    surface.image.h = rect.h;
    surface.order.layer = layer;
    surface.damage.add(Rect::new(0, 0, rect.w, rect.h));
    index
}

#[stilra_unit::test]
fn popup_preserves_native_luminance_across_ultrawide_output() {
    let Some(mut scene) = native_scene(false) else {
        return eprintln!("skipped: no Vulkan device");
    };

    popup(&mut scene);
}

fn native_scene(alpha: bool) -> Option<Scene> {
    let mut scene = Scene::new(1);
    let renderer = crate::gpu::Selection::Vulkan.open("headless", SIZE).ok()?;
    scene.state.display_replaced(1, SIZE, 60_000);
    scene.state.render.gpu = Some(crate::gpu::Renderer::new(renderer));
    let mut settings = plain_settings();
    settings.white = Some(400);
    start_with_target(&mut scene.state, settings, Pixels::Pending);
    for x in ORIGINS {
        let index = place(&mut scene, Rect::new(x, 16, 128, 64), 1);
        let surface = &mut scene.state.surfaces[index];
        surface.image.alpha = alpha;
        surface.hints.color = Some(Box::new(SurfaceColor::described_for_test(film())));
        paint(surface, 0);
        for row in surface.image.pixels.as_chunks_mut::<{ 128 * 4 }>().0 {
            for (i, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let value = [80, 110, 130, 192][(i / 8) % 4];
                *pixel = if alpha {
                    [value / 2, value / 2, value / 2, 128]
                } else {
                    [value, value, value, 255]
                };
            }
        }
        hdr_surface::import(&mut scene.state, index);
    }
    Some(scene)
}

fn popup(scene: &mut Scene) {
    let before = codes(&mut scene.state);
    let mut popups = Vec::new();
    for x in ORIGINS {
        let rect = Rect::new(x + 32, 32, 32, 32);
        let index = place(scene, rect, 2);
        let popup = &mut scene.state.surfaces[index];
        popup.image.alpha = true;
        paint(popup, 0);
        popup.image.pixels.fill(0);
        popups.push((index, rect));
        scene.state.dirty.add(rect);
    }

    let state = &mut scene.state;
    let clear = codes(state);
    let samples =
        |bytes: &[u8]| ORIGINS.map(|x| [0, 8, 16, 24, 32].map(|offset| sample(bytes, x + offset)));
    eprintln!(
        "before {:?}, clear popup {:?}",
        samples(&before),
        samples(&clear)
    );
    for row in samples(&before) {
        for (code, expected) in row.into_iter().zip([320, 441, 521, 769, 320]) {
            assert!(code.abs_diff(expected) <= 1, "unexpected input code {code}");
        }
    }

    assert!(clear == before, "transparent popup changed the frame");
    for &(index, rect) in &popups {
        state.surfaces[index].image.solid_pixel = Some([128; 4]);
        state.dirty.add(rect);
    }

    let hover = codes(state);
    eprintln!("hover {:?}", samples(&hover));
    for x in ORIGINS {
        assert_eq!(sample(&hover, x), sample(&before, x));
        // Half coverage of 400-nit white over a ~12-nit patch, in light.
        assert!(sample(&hover, x + 32).abs_diff(595) <= 1);
    }

    state.dirty.add(state.bounds());
    assert!(
        hover == codes(state),
        "partial hover differs from full draw"
    );
    for (index, rect) in popups {
        state.surfaces[index].rect = None;
        state.dirty.add(rect);
    }

    assert!(before == codes(state), "closing popup changed the frame");
}

#[stilra_unit::test]
fn separate_popups_leave_the_gap_over_alpha_hdr_native() {
    let Some(mut scene) = native_scene(true) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let before = codes(&mut scene.state);
    let x = ORIGINS[1];
    let transparent = Rect::new(x + 48, 32, 16, 32);
    let index = place(&mut scene, transparent, 2);
    scene.state.surfaces[index].image.alpha = true;
    scene.state.surfaces[index].image.solid_pixel = Some([0; 4]);
    scene.state.dirty.add(transparent);
    assert!(
        before == codes(&mut scene.state),
        "empty tile changed native alpha"
    );
    for offset in [0, 96] {
        let rect = Rect::new(x + offset, 32, 16, 32);
        let index = place(&mut scene, rect, 2);
        scene.state.surfaces[index].image.solid_pixel = Some([255; 4]);
        scene.state.dirty.add(rect);
    }

    let partial = codes(&mut scene.state);
    scene.state.dirty.add(scene.state.bounds());
    let full = codes(&mut scene.state);
    assert!(
        full == partial,
        "disjoint popup repair differs from full draw"
    );
    assert_eq!(sample(&full, x + 56), sample(&before, x + 56));
    assert_ne!(sample(&full, x), sample(&before, x));
}

#[stilra_unit::test]
fn textured_hover_over_translucent_hdr_changes_only_one_pixel() {
    let Some(mut scene) = native_scene(true) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let before = codes(&mut scene.state);
    let rect = Rect::new(ORIGINS[1] + 48, 48, 16, 16);
    let index = place(&mut scene, rect, 2);
    let state = &mut scene.state;
    let popup = &mut state.surfaces[index];
    popup.image.alpha = true;
    paint(popup, 0);
    popup.image.pixels.fill(0);
    state.dirty.add(rect);
    assert!(
        before == codes(state),
        "clear ARGB texture changed native alpha"
    );

    let texel = Rect::new(0, 0, 1, 1);
    let mut previous = sample(&before, rect.x);
    for alpha in [128, 255] {
        state.materialize_pixels(index, crate::profile::storage::Read::Hdr);
        let popup = &mut state.surfaces[index];
        popup.image.pixels[..4].fill(alpha);
        if alpha == 255 {
            popup.regions.opaque.add(texel);
        }

        popup.damage.clear();
        popup.damage.add(texel);
        state.render.gpu.as_mut().unwrap().damage(popup);
        state.dirty.add(Rect::new(rect.x, rect.y, 1, 1));
        let hover = codes(state);
        let current = sample(&hover, rect.x);
        assert_ne!(current, previous, "missing hover update at alpha {alpha}");
        previous = current;
        let changed = before
            .as_chunks::<4>()
            .0
            .iter()
            .zip(hover.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(changed, 1);
        state.dirty.add(state.bounds());
        assert!(
            hover == codes(state),
            "one-pixel hover differed from full redraw at alpha {alpha}"
        );
    }
}
