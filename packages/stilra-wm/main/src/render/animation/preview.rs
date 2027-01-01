//! The tiling drop zone: fades in from the dragged window, morphs between zones,
//! fades out on drop or cancel.

use super::{
    Clock,
    path::{ZOOM, mix_rect, zoom},
};

use crate::state::State;
use wm_core::{focus::TileDrop, layout::Rect};

/// Corner radius when the dragged window has no rounded corners.
const DEFAULT_RADIUS: i32 = 10;

/// The zone as drawn this frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Zone {
    pub rect: Rect,
    /// Opacity in percent.
    pub alpha: u8,
    pub radius: i32,
}

impl Zone {
    fn mix(self, to: Self, progress: f32) -> Self {
        let lerp = |a: i32, b: i32| (a as f32 + (b - a) as f32 * progress).round() as i32;

        Self {
            rect: mix_rect(self.rect, to.rect, progress),
            alpha: lerp(self.alpha.into(), to.alpha.into()) as u8,
            radius: lerp(self.radius, to.radius),
        }
    }
}

struct Run {
    clock: Clock,
    from: Zone,
    to: Zone,
}

#[derive(Default)]
pub(super) struct Preview {
    /// Zone requested by the drag; `None` while hidden or fading out.
    goal: Option<Rect>,
    /// Zone drawn by the latest frame.
    pub(super) shown: Option<Zone>,
    run: Option<Run>,
}

impl Preview {
    pub(super) fn active(&self) -> bool {
        self.run.is_some()
    }

    /// Moves toward `next` (rectangle and radius), or fades out on `None`;
    /// `origin` is where a new zone grows from. No `clock` jumps there.
    /// Returns the rectangles whose pixels changed.
    pub(super) fn retarget(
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
    pub(super) fn step(&mut self, now: u64) -> [Option<Rect>; 2] {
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

fn shrink(rect: Rect) -> Rect {
    zoom(rect, ZOOM)
}

/// Animation preview behaviour of the compositor.
pub(crate) trait AnimationPreviewState {
    fn tile_preview_zone(&self) -> Option<Zone>;
    fn tile_preview_bounds(&self) -> Option<Rect>;
    fn show_tile_preview(&mut self, target: Option<TileDrop>);
    /// Advances the zone to frame time `now`, damaging what moved.
    fn advance_preview(&mut self, now: u64);
}

impl AnimationPreviewState for State {
    fn tile_preview_zone(&self) -> Option<Zone> {
        if self.session.lock.locked() {
            return None;
        }

        self.render.anim.preview.shown.filter(|zone| zone.alpha > 0)
    }

    #[inline]
    fn tile_preview_bounds(&self) -> Option<Rect> {
        self.tile_preview_zone().map(|zone| zone.rect)
    }

    fn show_tile_preview(&mut self, target: Option<TileDrop>) {
        let next = target.map(|target| target.rect);

        if self.render.anim.preview.goal == next {
            return;
        }

        let dragged = self
            .drag
            .and_then(|drag| self.surfaces.iter().find(|surface| surface.id == drag.id));
        let origin = dragged.and_then(|surface| surface.rect);
        let radius = dragged
            .map(|surface| surface.decoration.corners.radius())
            .filter(|&radius| radius > 0)
            .unwrap_or(DEFAULT_RADIUS);

        let now = stilra_sys::time::monotonic_ns();
        let clock = self
            .render
            .anim
            .clock(self.render.anim.settings.retile, now);
        let changed =
            self.render
                .anim
                .preview
                .retarget(next.map(|rect| (rect, radius)), origin, clock);

        for rect in changed.into_iter().flatten() {
            self.dirty.add(rect);
        }
    }

    fn advance_preview(&mut self, now: u64) {
        for rect in self.render.anim.preview.step(now).into_iter().flatten() {
            self.dirty.add(rect);
        }
    }
}
