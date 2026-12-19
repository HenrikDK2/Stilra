//! Global pointer/touch/tablet hit-testing against arranged surfaces.

use crate::state::{State, Surface};
use wm_core::layout::Rect;

impl State {
    /// Topmost input surface at a global point (pointer, touch, tablet).
    pub(crate) fn input_target(&self, point: (f64, f64)) -> Option<&Surface> {
        self.surface_at(point, None)
    }

    /// Whether `surface` is a lock surface (or a subsurface attached to one).
    fn is_lock_input_surface(&self, surface: &Surface) -> bool {
        if surface.lock.is_some() {
            return true;
        }
        let mut parent = surface.sub.as_ref().map(|sub| &sub.parent);
        for _ in 0..=8 {
            let Some(obj) = parent else {
                return false;
            };
            let Some(next) = self.surfaces.iter().find(|s| &s.obj == obj) else {
                return false;
            };
            if next.lock.is_some() {
                return true;
            }
            parent = next.sub.as_ref().map(|sub| &sub.parent);
        }
        false
    }

    /// Topmost input surface at `(x, y)`, skipping the window tree rooted at
    /// `excluded_root` (the window being dragged by a toplevel drag).
    pub(super) fn surface_at(
        &self,
        (x, y): (f64, f64),
        excluded_root: Option<u32>,
    ) -> Option<&Surface> {
        let locked = self.session_lock.locked();
        let point = Rect::new(x.floor() as i32, y.floor() as i32, 1, 1);
        let stack_key = |surface: &Surface| {
            (
                surface.stack,
                self.model
                    .stack()
                    .position(|id| Some(id) == surface.stack_root),
            )
        };

        let mut has_modal: Option<bool> = None;
        let mut best: Option<&Surface> = None;
        let mut best_key: Option<(i8, Option<usize>)> = None;

        for s in &self.surfaces {
            if !s.rect.is_some_and(|r| r.clip(point) == point)
                || (locked && !self.is_lock_input_surface(s))
                || s.drag_icon
                || !excluded_root.is_none_or(|id| s.id != id && s.stack_root != Some(id))
                || !s.accepts_input_at((x, y))
            {
                continue;
            }

            let modal_present =
                *has_modal.get_or_insert_with(|| self.surfaces.iter().any(|o| o.modal && o.mapped));

            // perf-ok: the walk runs only while a modal dialog is mapped, for surfaces under the point.
            if modal_present && self.modal_blocks_pointer(s) {
                continue;
            }

            if let Some(prev) = best {
                let prev_key = *best_key.get_or_insert_with(|| stack_key(prev));
                let cur_key = stack_key(s);

                if cur_key >= prev_key {
                    best = Some(s);
                    best_key = Some(cur_key);
                }
            } else {
                best = Some(s);
            }
        }

        best
    }
}

impl Surface {
    fn accepts_input_at(&self, point: (f64, f64)) -> bool {
        let Some(region) = &self.input_region else {
            return true;
        };

        if region.is_empty() {
            return false;
        }

        let rect = self.buffer_rect();
        let (x, y) = self.scale.local_point(point, (rect.x, rect.y));

        region.covers(Rect::new(x.floor() as i32, y.floor() as i32, 1, 1))
    }
}
