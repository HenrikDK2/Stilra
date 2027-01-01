//! The tiling drop zone: fades in from the dragged window, morphs between zones,
//! fades out on drop or cancel.

use super::Clock;
use wm_core_api::layout::Rect;
use wm_view_model::animation_path::{ZOOM, mix_rect, zoom};

/// Corner radius when the dragged window has no rounded corners.
pub const DEFAULT_RADIUS: i32 = 10;

/// The zone as drawn this frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Zone {
    pub rect: Rect,
    /// Opacity in percent.
    pub alpha: u8,
    pub radius: i32,
}

impl Zone {
    pub fn mix(self, to: Self, progress: f32) -> Self {
        let lerp = |a: i32, b: i32| (a as f32 + (b - a) as f32 * progress).round() as i32;

        Self {
            rect: mix_rect(self.rect, to.rect, progress),
            alpha: lerp(self.alpha.into(), to.alpha.into()) as u8,
            radius: lerp(self.radius, to.radius),
        }
    }
}

pub struct Run {
    pub clock: Clock,
    pub from: Zone,
    pub to: Zone,
}

#[derive(Default)]
pub struct Preview {
    /// Zone requested by the drag; `None` while hidden or fading out.
    pub goal: Option<Rect>,
    /// Zone drawn by the latest frame.
    pub shown: Option<Zone>,
    pub run: Option<Run>,
}

impl Preview {
    pub fn active(&self) -> bool {
        self.run.is_some()
    }

    /// Moves toward `next` (rectangle and radius), or fades out on `None`;
    /// `origin` is where a new zone grows from. No `clock` jumps there.
    /// Returns the rectangles whose pixels changed.
    pub fn retarget(
        &mut self,
        next: Option<(Rect, i32)>,
        origin: Option<Rect>,
        clock: Option<Clock>,
    ) -> [Option<Rect>; 2] {
        let before = self.shown.map(|zone| zone.rect);

        let to = match next {
            Some((rect, radius)) => Zone {
                rect,
                alpha: 100,
                radius,
            },
            None => match self.shown {
                Some(zone) => Zone { alpha: 0, ..zone },
                None => return [None, None],
            },
        };

        let from = self.shown.unwrap_or(Zone {
            rect: origin.unwrap_or_else(|| shrink(to.rect)),
            alpha: 0,
            ..to
        });

        self.goal = next.map(|(rect, _)| rect);
        self.run = clock.map(|clock| Run { clock, from, to });
        self.shown = match (clock, to.alpha) {
            (Some(_), _) => Some(from),
            (None, 0) => None,
            (None, _) => Some(to),
        };

        [before, self.shown.map(|zone| zone.rect)]
    }

    /// Moves to frame time `now`; returns the rectangles whose pixels changed.
    pub fn step(&mut self, now: u64) -> [Option<Rect>; 2] {
        let Some(run) = &self.run else {
            return [None, None];
        };

        let before = self.shown.map(|zone| zone.rect);
        let (t, done) = run.clock.progress(now);
        let zone = run.from.mix(run.to, t);
        let end = run.to;

        self.shown = if done {
            (end.alpha > 0).then_some(end)
        } else {
            Some(zone)
        };

        if done {
            self.run = None;
        }

        [before, self.shown.map(|zone| zone.rect)]
    }
}

pub fn shrink(rect: Rect) -> Rect {
    zoom(rect, ZOOM)
}
