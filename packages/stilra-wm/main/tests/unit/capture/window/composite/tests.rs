//! A covering bottom surface must give the bytes that filling with black first gives.

use wm_capture_window::composite::*;
use wm_capture_window::tree::Member;
use wm_core::layout::Rect;
use wm_core::pixels::PixelStorage;
use wm_state::Surface;

const SIZE: i32 = 37;

/// Every rectangle filled with black, then every surface blended over it.
fn fill_then_blend(
    canvas: &mut Canvas<'_>,
    damage: &[Rect],
    surfaces: &[Surface],
    members: &[Member],
) {
    for rect in damage {
        fill(canvas, *rect);

        for member in members {
            let area = rect.clip(member.image);

            if area.w > 0 && area.h > 0 {
                let surface = &surfaces[member.index];
                paint(canvas, area, surface, member.image, Over::Canvas);
            }
        }
    }
}

/// Premultiplied pixels of every alpha, with fully clear and opaque runs.
fn draw(surface: &mut Surface, (width, height): (i32, i32), seed: usize) {
    let mut pixels = PixelStorage::new((width * height * 4) as usize);

    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let alpha = match (index / 11 + seed) % 4 {
            0 => 0,
            1 => 255,
            _ => (index * 29 + seed) % 256,
        };
        let channel = |factor: usize| ((index * factor + seed) % (alpha + 1)) as u8;
        *pixel = [channel(13), channel(7), channel(3), alpha as u8];
    }

    surface.mapped = true;
    surface.image.alpha = true;
    surface.held = None;
    surface.image.solid_pixel = None;
    surface.image.solid_rows.clear();
    (surface.image.w, surface.image.h) = (width, height);
    surface.image.pixels = pixels;
}

fn assert_same(surfaces: &[Surface], members: &[Member], what: &str) {
    let damage = [
        Rect::new(0, 0, SIZE, SIZE),
        Rect::new(5, 3, 21, 9),
        Rect::new(30, 30, 7, 7),
        Rect::new(12, 0, 1, 1),
    ];

    for rect in damage {
        // Old frames stay in the staging image, so nothing may shine through.
        let mut fast: Vec<u8> = (0..SIZE * SIZE * 4).map(|i| (i * 31 % 251) as u8).collect();
        let mut slow = fast.clone();
        let canvas = |pixels| Canvas {
            pixels,
            width: SIZE,
        };
        composite(&mut canvas(&mut fast), &[rect], surfaces, members);
        fill_then_blend(&mut canvas(&mut slow), &[rect], surfaces, members);
        assert!(fast == slow, "{what} differs in {rect:?}");
    }
}

#[stilra_unit::test]
fn a_covering_bottom_surface_needs_no_black_below() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let surfaces = &mut state.surfaces;
    let whole = Member {
        index: 0,
        image: Rect::new(0, 0, SIZE, SIZE),
    };
    let popup = Member {
        index: 1,
        image: Rect::new(20, 10, 25, 20),
    };
    draw(&mut surfaces[0], (SIZE, SIZE), 5);
    draw(&mut surfaces[1], (25, 20), 77);

    assert_same(surfaces, &[whole], "a translucent window");
    assert_same(surfaces, &[whole, popup], "a window with a popup");
    assert_same(surfaces, &[popup], "a surface that covers a part");
    assert_same(surfaces, &[], "no surface");

    surfaces[0].image.solid_rows = vec![None; SIZE as usize];
    surfaces[0].image.solid_rows[4] = Some([10, 20, 30, 40]);
    surfaces[0].image.solid_rows[6] = Some([0; 4]);
    surfaces[0].image.solid_rows[31] = Some([10, 20, 30, 255]);
    assert_same(surfaces, &[whole, popup], "uniform rows");

    surfaces[0].image.alpha = false;
    assert_same(surfaces, &[whole, popup], "an opaque window");

    for color in [[9, 8, 7, 100], [0; 4], [1, 2, 3, 255]] {
        surfaces[0].image.solid_pixel = Some(color);
        assert_same(surfaces, &[whole, popup], "one colour");
    }

    draw(&mut surfaces[0], (SIZE, SIZE), 5);
    surfaces[0].image.pixels = PixelStorage::new(64);
    assert_same(surfaces, &[whole, popup], "a truncated buffer");
}
