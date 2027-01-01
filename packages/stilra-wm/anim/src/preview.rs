//! Behaviour of the tiling drop zone; its records live in `wm_state`.

use wm_core_api::layout::Rect;
use wm_desktop_model::focus::TileDrop;
use wm_state::State;
use wm_state::anim::preview::DEFAULT_RADIUS;
pub use wm_state::anim::preview::Zone;

/// Animation preview behaviour of the compositor.
pub trait AnimationPreviewState {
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
