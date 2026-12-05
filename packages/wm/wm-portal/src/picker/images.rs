//! Thumbnail pixels the picker draws, keyed by what they show.
pub use stilra_image::Image;
pub use stilra_share_protocol::picker::{ThumbnailSubject as Subject, Thumbnails as Images};

use super::ui::painter::Painter;
use stilra_ui::Rect;

/// Aspect-fit a thumbnail inside its rounded frame.
pub fn show_image(painter: &mut Painter<'_>, image: Option<&Image>, area: Rect) {
    let Some(image) = image.filter(|_| !area.is_empty()) else {
        return;
    };

    let scale =
        (area.width as f32 / image.width as f32).min(area.height as f32 / image.height as f32);
    let width = (image.width as f32 * scale) as i32;
    let height = (image.height as f32 * scale) as i32;
    painter.image(
        area.place(width, height, 0.5, 0.5),
        6,
        (image.width, image.height),
        &image.pixels,
    );
}
