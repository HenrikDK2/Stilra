use crate::state::State;
use wm_core::{focus::TileDrop, layout::Rect};

#[derive(Default)]
pub(super) struct Preview {
    pub(super) drawn: Option<Rect>,
}

impl State {
    pub(crate) fn tile_preview_bounds(&self) -> Option<Rect> {
        if self.session_lock.locked() {
            return None;
        }

        self.anim.preview.drawn
    }

    pub(crate) fn show_tile_preview(&mut self, target: Option<TileDrop>) {
        let next = target.map(|target| target.rect);
        let before = self.anim.preview.drawn;

        if before == next {
            return;
        }

        if before.is_none() && next.is_some() {
            self.restore_frame_image();
        }

        for rect in [before, next].into_iter().flatten() {
            self.dirty.add(rect);
        }

        self.anim.preview.drawn = next;
    }
}
