//! How an animated window's on-screen rectangle and opacity follow progress.

use wm_core::layout::Rect;

/// Opening and closing windows scale from or to this fraction of their size.
pub(super) const ZOOM: f32 = 0.92;

/// Where and how strongly a window is drawn this frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Visual {
    /// Tile rectangle on screen this frame.
    pub tile: Rect,
    pub clip: Option<Rect>,
    /// Logical tile the buffer is laid out in; `tile` is its animated image.
    pub base: Rect,
    /// Opacity in percent.
    pub opacity: u8,
    /// Stretch the whole buffer over the content while the client has not
    /// committed its new size yet.
    pub stretch: bool,
}

impl Visual {
    pub fn visible(self) -> Rect {
        self.clip.map_or(self.tile, |clip| self.tile.clip(clip))
    }
}

/// How a track moves its window.
#[derive(Clone, Copy)]
pub(super) enum Path {
    /// Scale about the tile's center from one size fraction to another and fade
    /// in or out. `base` is fixed for snapshots, else the live tile.
    Zoom {
        from: f32,
        to: f32,
        fade_in: bool,
        base: Option<Rect>,
    },
    /// Move and resize from a fixed rectangle to the live tile.
    Move { from: Rect },
    /// Slide horizontally from one offset to another. `base` is fixed for
    /// windows leaving the screen, else the live tile.
    Slide {
        from: i32,
        to: i32,
        base: Option<Rect>,
        clip: Option<Rect>,
    },
}

impl Path {
    /// Visual at eased progress `t`; `None` without a tile to animate.
    pub(super) fn visual(self, progress: f32, live: Option<Rect>) -> Option<Visual> {
        match self {
            Self::Zoom {
                from,
                to,
                fade_in,
                base,
            } => {
                let base = base.or(live)?;
                let fraction = mix(from, to, progress);
                let opacity = if fade_in { progress } else { 1.0 - progress };

                Some(Visual {
                    tile: zoom(base, fraction),
                    base,
                    opacity: (opacity * 100.0).round() as u8,
                    stretch: false,
                    clip: None,
                })
            }
            Self::Move { from } => {
                let base = live?;

                Some(Visual {
                    tile: mix_rect(from, base, progress),
                    base,
                    opacity: 100,
                    stretch: true,
                    clip: None,
                })
            }
            Self::Slide {
                from,
                to,
                base,
                clip,
            } => {
                let base = base.or(live)?;
                let offset = mix(from as f32, to as f32, progress).round() as i32;

                Some(Visual {
                    tile: Rect::new(base.x + offset, base.y, base.w, base.h),
                    base,
                    opacity: 100,
                    clip,
                    stretch: false,
                })
            }
        }
    }
}

fn mix(from: f32, to: f32, progress: f32) -> f32 {
    from + (to - from) * progress
}

pub(super) fn mix_rect(from: Rect, to: Rect, progress: f32) -> Rect {
    let x = mix(from.x as f32, to.x as f32, progress).round() as i32;
    let y = mix(from.y as f32, to.y as f32, progress).round() as i32;
    let right = mix((from.x + from.w) as f32, (to.x + to.w) as f32, progress).round() as i32;
    let bottom = mix((from.y + from.h) as f32, (to.y + to.h) as f32, progress).round() as i32;

    Rect::new(x, y, (right - x).max(1), (bottom - y).max(1))
}

/// `rect` scaled by `fraction` about its center.
fn zoom(rect: Rect, fraction: f32) -> Rect {
    let w = ((rect.w as f32 * fraction).round() as i32).max(1);
    let h = ((rect.h as f32 * fraction).round() as i32).max(1);

    Rect::new(rect.x + (rect.w - w) / 2, rect.y + (rect.h - h) / 2, w, h)
}

/// Maps `r`, given in `base` coordinates, into `tile` (the animated image of `base`).
pub(crate) fn map(rect: Rect, base: Rect, tile: Rect) -> Rect {
    if base.w == tile.w && base.h == tile.h {
        return Rect::new(
            tile.x + (rect.x - base.x),
            tile.y + (rect.y - base.y),
            rect.w,
            rect.h,
        );
    }

    let scale_x = |x: i32| {
        tile.x + ((i64::from(x - base.x) * i64::from(tile.w)) / i64::from(base.w.max(1))) as i32
    };

    let scale_y = |y: i32| {
        tile.y + ((i64::from(y - base.y) * i64::from(tile.h)) / i64::from(base.h.max(1))) as i32
    };

    let x = scale_x(rect.x);
    let y = scale_y(rect.y);

    Rect::new(
        x,
        y,
        scale_x(rect.x + rect.w) - x,
        scale_y(rect.y + rect.h) - y,
    )
}

/// Pixel-center nearest samples across a clipped destination span. Carry the
/// fractional step to keep the same rounding without dividing per pixel.
pub(crate) fn nearest_samples(
    offset: i32,
    count: i32,
    target: i32,
    source: i32,
) -> impl Iterator<Item = usize> {
    let divisor = i64::from(target) * 2;
    let step = i64::from(source) * 2;
    let first = (i64::from(offset) * 2 + 1) * i64::from(source);
    let whole = step / divisor;
    let fraction = step % divisor;

    (0..count).scan(
        (first / divisor, first % divisor),
        move |(pixel, error), _| {
            let result = *pixel as usize;
            *error += fraction;
            *pixel += whole;

            if *error >= divisor {
                *error -= divisor;
                *pixel += 1;
            }

            Some(result)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::nearest_samples;

    #[test]
    fn nearest_samples_match_pixel_centers_for_clipped_spans() {
        for target in [1, 3, 5, 16, 29, 96, 5120] {
            for source in [1, 2, 7, 26, 100, 4631, 5120] {
                for offset in [0, target / 2, target - 1] {
                    let samples = nearest_samples(offset, target - offset, target, source);
                    let expected =
                        (offset..target).map(|p| ((2 * p + 1) * source / (2 * target)) as usize);
                    assert!(samples.eq(expected));
                }
            }
        }
    }
}
