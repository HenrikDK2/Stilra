use crate::{Rect, Rgba, image_bounds};

use super::Brush;

/// Paint a video frame inside `area` between film-strip bands, scaled down to
/// two or three holes at list size; a plain image only when too small for one.
pub(super) fn paint_film(
    brush: &mut Brush,
    area: Rect,
    radius: i32,
    size: (usize, usize),
    pixels: &[u32],
) {
    let band = Rgba {
        alpha: 0xf2,
        ..brush.theme.shadow
    };

    if !brush.painter.film_frame(area, size, pixels, radius, band) {
        let fitted = image_bounds(area, size);
        brush.painter.image(fitted, radius, size, pixels);
    }
}
