//! Display-only screen-share decoration. Capture sources always read the clean scene.
//! Collecting what to mark from the surfaces is `stilra-wm`'s `capture/indicator.rs`.

use stilra_color::{ColorDescription, Primaries, Rgba, Transfer, Transform};
use stilra_config::Theme;
use wm_core_api::{
    damage::Damage,
    layout::{Rect, strips},
};

pub type Pixels = [u32; 3];

/// Pack each display encoding once on config load, outside the paint loop.
pub fn encodings(color: Rgba, transform: &Transform) -> Pixels {
    let pixel = color.premultiplied_argb() | 0xff00_0000;
    let [blue, green, red, _] = pixel.to_le_bytes();
    let rgb = [red, green, blue].map(|value| f32::from(value) / 255.);
    let pack = |rgb: [f32; 3]| {
        let [red, green, blue] = rgb.map(|value| (value * 1023.).round() as u32);
        red << 20 | green << 10 | blue
    };

    [pixel, pack(rgb), pack(transform.pixel(rgb))]
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Strip {
    pub rect: Rect,
    pub pixels: Pixels,
}

impl Strip {
    #[inline]
    pub fn rgba(self, pq: bool) -> [f32; 4] {
        let word = self.pixel(pq, pq);

        let (shifts, max) = if pq {
            ([20, 10, 0], 1023)
        } else {
            ([16, 8, 0], 255)
        };
        let [red, green, blue] = shifts.map(|shift| ((word >> shift) & max) as f32 / max as f32);

        [red, green, blue, 1.0]
    }

    #[inline]
    pub fn pixel(self, pq: bool, ten_bit: bool) -> u32 {
        let index = if pq { 2 } else { usize::from(ten_bit) };

        self.pixels[index]
    }

    #[inline]
    pub fn rows(self, clip: Rect, stride: i32) -> impl Iterator<Item = (usize, usize)> {
        let rect = self.rect.clip(clip);
        let x = rect.x - clip.x;

        (rect.y - clip.y..rect.y - clip.y + rect.h)
            .filter(move |_| rect.w > 0)
            .map(move |y| ((y * stride + x) as usize, rect.w as usize))
    }
}

impl Indicator {
    /// Packs the theme colors; `transform` is the output's SDR frame transform,
    /// so the strips match the rest of the SDR desktop on an HDR output.
    pub fn configure(&mut self, theme: &Theme, transform: Option<Transform>) {
        let transform = transform.unwrap_or_else(|| {
            let source = ColorDescription::default();
            let target = ColorDescription {
                primaries: Primaries::Bt2020,
                transfer: Transfer::Pq,
                ..source
            };

            Transform::new(&source, &target, Default::default())
        });

        self.colors = [theme.share_separator, theme.rec].map(|color| encodings(color, &transform));
    }
}

#[derive(Default)]
pub struct Indicator {
    pub strips: Vec<Strip>,
    pub next: Vec<Strip>,
    pub colors: [Pixels; 2],
}

impl Indicator {
    /// Shows the collected strips instead of the old ones; damages those that differ.
    pub fn show_next(&mut self, dirty: &mut Damage) {
        for strip in &self.strips {
            // perf-ok: a few strips each; a linear scan beats building an index
            if !self.next.contains(strip) {
                dirty.add(strip.rect);
            }
        }

        for strip in &self.next {
            // perf-ok: a few strips each; a linear scan beats building an index
            if !self.strips.contains(strip) {
                dirty.add(strip.rect);
            }
        }

        std::mem::swap(&mut self.strips, &mut self.next);
        self.next.clear();
    }
}

#[cfg(feature = "unit-tests")]
impl Indicator {
    /// Shows the strips around `area`, as sharing it would.
    pub fn mark(&mut self, area: Rect, bounds: Rect, dirty: &mut Damage) {
        append(&mut self.next, area, bounds, self.colors);
        self.show_next(dirty);
    }
}
pub fn append(ring: &mut Vec<Strip>, area: Rect, bounds: Rect, colors: [Pixels; 2]) {
    for (inset, width, color) in [(0, 2, 1), (2, 1, 0), (3, 1, 1)] {
        let band = area.inset_by(inset);

        if band.w < width * 2 || band.h < width * 2 {
            let rect = band.clip(bounds);

            if !rect.is_empty() {
                ring.push(Strip {
                    rect,
                    pixels: colors[color],
                });
            }

            break;
        }

        for rect in strips(band, width).map(|rect| rect.clip(bounds)) {
            if !rect.is_empty() {
                ring.push(Strip {
                    rect,
                    pixels: colors[color],
                });
            }
        }
    }
}
