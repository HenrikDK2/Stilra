//! Display-only screen-share decoration. Capture sources always read the clean scene.

use super::{
    source::{Desktop, Resolved},
    stream::Purpose,
};

use crate::{
    render::strips,
    state::{State, Surface},
};

use wm_core::layout::Rect;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Strip {
    pub(crate) rect: Rect,
    rose: bool,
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
        let [red, green, blue] = match (self.rose, pq, ten_bit) {
            // sRGB decoded into BT.2020, then PQ-encoded at 203 nits of white.
            (true, true, _) => [539, 401, 378],
            (false, true, _) => [188, 188, 188],
            (true, false, true) => [971, 341, 361],
            (false, false, true) => [96, 96, 96],
            (true, false, false) => [242, 85, 90],
            (false, false, false) => [24, 24, 24],
        };

        if ten_bit {
            red << 20 | green << 10 | blue
        } else {
            0xff00_0000 | red << 16 | green << 8 | blue
        }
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
    pub(crate) fn pixel_at(&self, x: i32, y: i32, pq: bool, ten_bit: bool) -> Option<u32> {
        self.strips
            .iter()
            .rev()
            .find(|strip| !strip.rect.clip(Rect::new(x, y, 1, 1)).is_empty())
            .map(|strip| strip.pixel(pq, ten_bit))
    }

    pub(crate) fn paint_memory(
        &self,
        memory: &mut stilra_sys::memory::OutputMemory,
        area: Rect,
        pq: bool,
    ) {
        for &strip in &self.strips {
            let pixel = strip.pixel(pq, pq);

            for (offset, width) in strip.rows(area, area.w) {
                memory.fill_pixels(offset, width, pixel);
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Indicator {
    pub(crate) strips: Vec<Strip>,
    next: Vec<Strip>,
}

impl State {
    pub(crate) fn prepare_share_indicator(&mut self) {
        let idle = self.capture.streams.is_empty() && self.capture.sessions.is_empty();

        if idle && self.capture.indicator.strips.is_empty() {
            if self.capture.indicator.next.capacity() != 0 {
                self.capture.indicator = Indicator::default();
            }

            return;
        }

        let desktop = Desktop {
            outputs: &self.outputs,
            surfaces: &self.surfaces,
        };

        let bounds = self.bounds();
        let indicator = &mut self.capture.indicator;

        if self.share.settings.border && !self.capture.private && !self.session_lock.locked() {
            for stream in &self.capture.streams {
                if stream.purpose != Purpose::Stream || stream.paused {
                    continue;
                }

                if let Some((id, generation)) = stream.source.window() {
                    if let Some(surface) = desktop
                        .surfaces
                        .iter()
                        .find(|surface| {
                            surface.id == id
                                && surface.map_generation == generation
                                && surface.mapped
                        })
                        .filter(|surface| {
                            self.capture
                                .exclude
                                .mode(surface, desktop.surfaces)
                                .is_none()
                        })
                    {
                        append_window(&mut indicator.next, surface, bounds);
                    }
                } else if let Resolved::Area(area) = stream.source.resolve(&desktop) {
                    append(&mut indicator.next, area, bounds);
                }
            }

            for session in &self.capture.sessions {
                let Some(window) = session
                    .window
                    .as_ref()
                    .filter(|_| !session.held && !session.detached)
                else {
                    continue;
                };

                if let Some(surface) = desktop.surfaces.iter().find(|surface| {
                    surface.id == window.surface
                        && surface.map_generation == window.generation
                        && surface.mapped
                }) {
                    append_window(&mut indicator.next, surface, bounds);
                }
            }
        }

        if indicator.strips == indicator.next {
            indicator.next.clear();
            return;
        }

        for strip in &indicator.strips {
            if !indicator.next.contains(strip) {
                self.dirty.add(strip.rect);
            }
        }

        for strip in &indicator.next {
            if !indicator.strips.contains(strip) {
                self.dirty.add(strip.rect);
            }
        }

        std::mem::swap(&mut indicator.strips, &mut indicator.next);
        indicator.next.clear();

        if idle {
            *indicator = Indicator::default();
        }
    }
}

fn append_window(ring: &mut Vec<Strip>, surface: &Surface, bounds: Rect) {
    if let Some(visual) = surface.visual {
        let clip = visual.clip.map_or(bounds, |clip| bounds.clip(clip));

        append(ring, surface.content_in(visual.tile), clip);
    } else if let Some(tile) = surface.rect {
        append(ring, surface.content_in(tile), bounds);
    }
}

fn append(ring: &mut Vec<Strip>, area: Rect, bounds: Rect) {
    for (inset, width, rose) in [(0, 2, true), (2, 1, false), (3, 1, true)] {
        let band = area.inset_by(inset);

        if band.w < width * 2 || band.h < width * 2 {
            let rect = band.clip(bounds);

            if !rect.is_empty() {
                ring.push(Strip { rect, rose });
            }

            break;
        }

        for rect in strips(band, width).map(|rect| rect.clip(bounds)) {
            if !rect.is_empty() {
                ring.push(Strip { rect, rose });
            }
        }
    }
}
