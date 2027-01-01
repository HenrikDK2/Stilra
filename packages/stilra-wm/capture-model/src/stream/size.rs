//! The size a stream has: the portal's choice, or `stream-size` applied to the source.

use super::MAX_STREAM_SIDE;
use crate::source::ShareSource;
use wm_core_api::layout::Rect;
use wm_settings::config::StreamSize;

/// `stream-size = 1080p`: streams fit inside this.
const FHD: (i32, i32) = (1920, 1080);

/// Sources wider than this stream at half size under `stream-size = auto`.
const AUTO_HALF_ABOVE: i32 = 3840;

/// Size a new stream requests: the portal's choice, or `setting` applied to the source.
pub fn stream_size(
    source: &ShareSource,
    area: Rect,
    requested: (u32, u32),
    setting: StreamSize,
) -> (i32, i32) {
    match source {
        ShareSource::Thumbnail {
            max_width,
            max_height,
            ..
        } => {
            let fitted = fit((area.w, area.h), (*max_width as i32, *max_height as i32));
            (fitted.0.max(1), fitted.1.max(1))
        }
        ShareSource::Still(_) => (area.w, area.h),
        _ if source.window().is_some() && requested == (0, 0) => (area.w, area.h),
        _ if requested.0 > 0 && requested.1 > 0 => (
            requested.0.min(MAX_STREAM_SIDE) as i32,
            requested.1.min(MAX_STREAM_SIDE) as i32,
        ),
        _ => match setting {
            StreamSize::Native => (area.w, area.h),
            StreamSize::Half => halved(area),
            StreamSize::Fhd => fit((area.w, area.h), FHD),
            StreamSize::Auto if area.w > AUTO_HALF_ABOVE => halved(area),
            StreamSize::Auto => (area.w, area.h),
        },
    }
}

fn halved(area: Rect) -> (i32, i32) {
    ((area.w / 2).max(1), (area.h / 2).max(1))
}

/// Largest size of `content` inside `bounds` keeping its aspect, never upscaled.
pub(super) fn fit(content: (i32, i32), bounds: (i32, i32)) -> (i32, i32) {
    let (width, height) = (i64::from(content.0), i64::from(content.1));
    let (max_width, max_height) = (i64::from(bounds.0), i64::from(bounds.1));

    if width <= max_width && height <= max_height {
        return content;
    }

    // Prefer filling the height; fall back to filling the width. Rounding to the
    // nearest pixel keeps a fitted size stable when fitted again into itself.
    let height_bound = (width * max_height + height / 2) / height;

    if height_bound <= max_width {
        return (height_bound.max(1) as i32, max_height as i32);
    }

    let width_bound = ((height * max_width + width / 2) / width).min(max_height);

    (max_width as i32, width_bound.max(1) as i32)
}
