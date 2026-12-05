use super::cache::{Pixel, overlaps};
use crate::state::Surface;
use wm_core::layout::Rect;
pub(super) fn opaque(s: &Surface, r: Rect) -> bool {
    let c = s.buffer_rect();

    if s.opaque.covers(Rect::new(r.x - c.x, r.y - c.y, r.w, r.h)) {
        return true;
    }

    (r.y..r.y + r.h).all(|y| {
        let row = (y - c.y) as usize;

        if let Some(pixel) = s.solid_rows[row] {
            return pixel[3] == 255;
        }

        let start = row * s.image_w as usize + (r.x - c.x) as usize;
        s.pixels.as_chunks::<4>().0[start..start + r.w as usize]
            .iter()
            .all(|p| p[3] == 255)
    })
}

#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
pub(super) fn sample(s: &Surface, x: i32, y: i32, out: &mut Pixel) {
    let tile = s.rect.unwrap();

    if x < tile.x || y < tile.y || x >= tile.x + tile.w || y >= tile.y + tile.h {
        return;
    }

    let c = s.content();

    if x < c.x || y < c.y || x >= c.x + c.w || y >= c.y + c.h {
        if s.border {
            // The focus highlight belongs to the final border paint.
            let pixel = crate::render::fill::premultiplied(s.outline.inactive);

            if pixel[3] == 255 {
                *out = pixel;
                return;
            }

            stilra_sys::opacity::blend(
                std::slice::from_mut(out),
                std::slice::from_ref(&pixel),
                stilra_sys::opacity::Backdrop::Frame,
                100,
                true,
            );
        }

        return;
    }

    let b = s.buffer_rect();
    let (u, v) = (x - b.x, y - b.y);

    if u < 0 || v < 0 || u >= s.image_w || v >= s.image_h {
        if s.force_opaque {
            *out = [0, 0, 0, 255];
        }

        return;
    }

    let pixel = s
        .solid_rows
        .get(v as usize)
        .copied()
        .flatten()
        .unwrap_or_else(|| {
            s.pixels.as_chunks::<4>().0[v as usize * s.image_w as usize + u as usize]
        });
    if !s.alpha && s.full_opacity() {
        *out = pixel;
        out[3] = 255;
        return;
    }

    crate::handlers::alpha_modifier::blend(
        std::slice::from_mut(out),
        std::slice::from_ref(&pixel),
        stilra_sys::opacity::Backdrop::Frame,
        s.effects.opacity,
        s.alpha_modifier.current(),
        s.alpha && !s.force_opaque,
    );
}

pub(super) fn translucent(s: &Surface, x: i32, y: i32) -> bool {
    let point = Rect::new(x, y, 1, 1);
    overlaps(s.buffer_rect().clip(s.content()), point)
        && (!s.full_opacity() || s.alpha && !opaque(s, point))
}
