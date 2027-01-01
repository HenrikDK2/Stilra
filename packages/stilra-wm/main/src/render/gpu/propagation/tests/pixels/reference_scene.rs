//! An analytical oracle for the real scene painter, independent of GPU reference passes.
use super::{Canvas, QuadPipelines, Rc, Rect, State, scene, with_scene};
use crate::state::access::AccessState as _;

const WIDTH: i32 = 101;
const HEIGHT: i32 = 73;

type Bgra = [u8; 4];
const BASE: Bgra = [19, 47, 91, 255];
const MIDDLE: Bgra = [211, 135, 23, 255];
const FRONT: Bgra = [63, 17, 229, 255];

/// Determine the topmost color from half-open intervals alone. Do not use the
/// compositor's clipping, stacking, visibility, damage, or color conversions.
fn expected(left: i32, top: i32) -> Vec<u8> {
    let mut image = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let color = if (left..left + 43).contains(&x) && (top..top + 37).contains(&y) {
                FRONT
            } else if x < 61 && (13..58).contains(&y) {
                MIDDLE
            } else {
                BASE
            };
            image.extend_from_slice(&color);
        }
    }
    image
}

fn compare(case: &str, state: &State, canvas: &mut Canvas, left: i32, top: i32) {
    let uploads = canvas.uploads().unwrap();
    let mut paint = uploads.paint().unwrap();
    scene::paint(state, &mut paint, &Default::default()).unwrap();
    drop(paint.submit().unwrap());
    canvas.completed().unwrap();
    let actual = canvas.dump().unwrap();
    super::evidence::assert_pixels(
        case,
        WIDTH as u32,
        HEIGHT as u32,
        &expected(left, top),
        &actual,
    );
}

pub(super) fn check(graphics: &Rc<QuadPipelines>) {
    with_scene(2, |state| {
        state.w = WIDTH;
        state.h = HEIGHT;
        state.dirty = wm_core::damage::Damage::new(WIDTH, HEIGHT);
        state.render.effects_enabled = false;
        let bounds = state.bounds();
        let initial = Rect::new(39, -5, 43, 37);
        let layers = [
            (bounds, BASE, -2),
            (Rect::new(-7, 13, 68, 45), MIDDLE, 0),
            (initial, FRONT, 1),
        ];
        for (surface, (rect, color, stack)) in state.surfaces.iter_mut().zip(layers) {
            surface.rect = Some(rect);
            surface.image.w = rect.w;
            surface.image.h = rect.h;
            surface.order.layer = stack;
            surface.image.alpha = false;
            surface.image.solid_pixel = Some(color);
        }
        let mut canvas = Canvas::new(graphics.clone(), WIDTH as u32, HEIGHT as u32).unwrap();
        state.dirty.add(bounds);
        compare("reference-overlap", state, &mut canvas, 39, -5);

        // Reuse the attachment. Both underlying colors must reappear in the
        // old footprint while the untouched pixels between the two areas persist.
        let moved = Rect::new(71, 49, 43, 37);
        state.surfaces[2].rect = Some(moved);
        state.dirty.clear();
        state.dirty.add(initial);
        state.dirty.add(moved);
        compare("reference-move", state, &mut canvas, 71, 49);
    });
}
