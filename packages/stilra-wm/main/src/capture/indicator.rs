//! Display-only screen-share decoration. Capture sources always read the clean scene.

use super::{
    Capture,
    source::{Desktop, Resolved},
    stream::Purpose,
    window,
};

use crate::{
    render::{Damage, strips},
    state::{State, Surface},
};

use stilra_color::{ColorDescription, Primaries, Rgba, Transfer, Transform};
use stilra_config::Theme;
use wm_core::layout::Rect;

type Pixels = [u32; 3];

/// Pack each display encoding once on config load, outside the paint loop.
fn encodings(color: Rgba, transform: &Transform) -> Pixels {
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
pub(crate) struct Strip {
    pub(crate) rect: Rect,
    pixels: Pixels,
}

impl Strip {
    pub(crate) fn rgba(self, pq: bool) -> [f32; 4] {
        let word = self.pixel(pq, pq);

        let (shifts, max) = if pq {
            ([20, 10, 0], 1023)
        } else {
            ([16, 8, 0], 255)
        };
        let [red, green, blue] = shifts.map(|shift| ((word >> shift) & max) as f32 / max as f32);

        [red, green, blue, 1.0]
    }

    pub(crate) fn pixel(self, pq: bool, ten_bit: bool) -> u32 {
        let index = if pq { 2 } else { usize::from(ten_bit) };

        self.pixels[index]
    }

    pub(crate) fn rows(self, clip: Rect, stride: i32) -> impl Iterator<Item = (usize, usize)> {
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
    pub(crate) fn configure(&mut self, theme: &Theme, transform: Option<Transform>) {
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
pub(crate) struct Indicator {
    pub(crate) strips: Vec<Strip>,
    next: Vec<Strip>,
    colors: [Pixels; 2],
}

impl Indicator {
    /// Shows the collected strips instead of the old ones; damages those that differ.
    fn show_next(&mut self, dirty: &mut Damage) {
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
    pub(crate) fn mark(&mut self, area: Rect, bounds: Rect, dirty: &mut Damage) {
        append(&mut self.next, area, bounds, self.colors);
        self.show_next(dirty);
    }
}

impl State {
    /// Re-packs the indicator colors through the current output transform.
    pub(crate) fn refresh_indicator_colors(&mut self) {
        let transform = self
            .render
            .output_color
            .as_ref()
            .map(|color| color.frame_transform());

        self.capture
            .indicator
            .configure(&self.style.theme, transform);
    }

    pub(crate) fn prepare_share_indicator(&mut self) {
        let idle = self.capture.streams.is_empty() && self.capture.sessions.is_empty();

        if idle && self.capture.indicator.strips.is_empty() {
            if self.capture.indicator.next.capacity() != 0 {
                self.capture.indicator.next = Vec::new();
            }

            return;
        }

        let desktop = Desktop {
            outputs: &self.outputs,
            surfaces: &self.surfaces,
        };

        let bounds = self.bounds();
        let shown = self.consent.share.settings.border
            && !self.capture.private
            && !self.session.lock.locked();

        if shown {
            self.capture.mark_shared(&desktop, bounds);
        }

        self.capture.indicator.show_next(&mut self.dirty);

        if idle {
            self.capture.indicator.strips = Vec::new();
            self.capture.indicator.next = Vec::new();
        }
    }
}

impl Capture {
    /// Collects the strips around everything streams and sharing sessions show.
    fn mark_shared(&mut self, desktop: &Desktop<'_>, bounds: Rect) {
        let indicator = &mut self.indicator;
        // perf-ok: one lookup per window stream or session (a few), only while sharing.
        let find = |key| window::find(desktop.surfaces, key).map(|index| &desktop.surfaces[index]);

        for stream in &self.streams {
            if stream.purpose != Purpose::Stream || stream.paused {
                continue;
            }

            if let Some(key) = stream.source.window() {
                if let Some(surface) = find(key)
                    && self.exclude.mode(surface, desktop.surfaces).is_none()
                {
                    append_window(&mut indicator.next, surface, bounds, indicator.colors);
                }
            } else if let Resolved::Area(area) = stream.source.resolve(desktop) {
                append(&mut indicator.next, area, bounds, indicator.colors);
            }
        }

        for session in &self.sessions {
            if session.is_sharing()
                && !session.held
                && !session.detached
                && let Some(window) = &session.window
                && let Some(surface) = find(window.key())
            {
                append_window(&mut indicator.next, surface, bounds, indicator.colors);
            }
        }
    }
}

fn append_window(ring: &mut Vec<Strip>, surface: &Surface, bounds: Rect, colors: [Pixels; 2]) {
    if let Some(visual) = surface.visual {
        let clip = visual.clip.map_or(bounds, |clip| bounds.clip(clip));

        append(ring, surface.content_in(visual.tile), clip, colors);
    } else if let Some(tile) = surface.rect {
        append(ring, surface.content_in(tile), bounds, colors);
    }
}

fn append(ring: &mut Vec<Strip>, area: Rect, bounds: Rect, colors: [Pixels; 2]) {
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
