//! Commit damage intake for window sessions and the `Surface.captured` flags.

use super::tree::{
    root_of, {self},
};
use wm_core_api::layout::Rect;
use wm_state::{State, Surface};

pub trait WindowIntake {
    /// Set `Surface.captured` on every surface in a captured tree, and clear it elsewhere.
    fn mark_captured(&mut self);

    /// Add a committed surface's damage to the window sessions showing its tree.
    ///
    /// Runs in `apply_commit` while `Surface.damage` still holds buffer-local damage.
    fn capture_commit(&mut self, index: usize);

    fn captures_toplevel(&self, toplevel: &Surface) -> bool;
}

impl WindowIntake for State {
    #[inline]
    fn mark_captured(&mut self) {
        // Taken for the loop, which needs the whole state for the shadow paths.
        let mut held = std::mem::take(&mut self.scratch.capture_parents);
        let mut parents = tree::Parents::new(&mut held);

        for index in 0..self.surfaces.len() {
            let captured = tree::root_in(&self.surfaces, index, &mut parents)
                .is_some_and(|root| self.captures_toplevel(&self.surfaces[root]));
            let surface = &mut self.surfaces[index];
            let previous = surface.set_captured(captured);

            if captured {
                wm_hdr::paths::ensure_shadow(self, index);

                if !previous {
                    wm_commit_pixels::dmabuf::recolor::capture_pixels(self, index);
                }
            } else if previous {
                wm_hdr::paths::release_shadow(self, index);
            }
        }

        self.scratch.capture_parents = held;
    }

    fn capture_commit(&mut self, index: usize) {
        if !self.capture.sessions.iter().any(|s| s.window.is_some())
            && !self.capture.streams.iter().any(|s| s.window.is_some())
        {
            return;
        }

        // An orphaned subsurface or popup belongs to no tree any more.
        let Some(root) = root_of(&self.surfaces, index) else {
            if self.surfaces[index].set_captured(false) {
                wm_hdr::paths::release_shadow(self, index);
            }

            return;
        };

        let captured = self.captures_toplevel(&self.surfaces[root]);
        let previous = self.surfaces[index].set_captured(captured);

        if captured {
            wm_hdr::paths::ensure_shadow(self, index);
        } else if previous {
            wm_hdr::paths::release_shadow(self, index);
        }

        let Some((x, y)) = captured
            .then(|| tree::position(&self.surfaces, index, root))
            .flatten()
        else {
            return;
        };

        // A commit queued before capture opened can still take the sampling path.
        wm_commit_pixels::dmabuf::recolor::capture_pixels(self, index);

        let toplevel = &self.surfaces[root];
        let surface = &self.surfaces[index];

        for session in &mut self.capture.sessions {
            let Some(window) = session.window.as_deref_mut() else {
                continue;
            };

            if !window.shows(toplevel.id, toplevel.map_generation) {
                continue;
            }

            let bounds = window.bounds;

            for rect in surface.damage.iter() {
                let moved = Rect::new(
                    rect.x.saturating_add(x),
                    rect.y.saturating_add(y),
                    rect.w,
                    rect.h,
                )
                .clip(bounds);

                if let Some(window) = session.window.as_deref_mut() {
                    window.fresh.add(moved);
                }

                session.damage(moved);
            }
        }

        for stream in &mut self.capture.streams {
            let Some(window) = stream
                .window
                .as_deref_mut()
                .filter(|window| window.shows(toplevel.id, toplevel.map_generation))
            else {
                continue;
            };

            let bounds = window.bounds;

            for rect in surface.damage.iter() {
                let moved = Rect::new(
                    rect.x.saturating_add(x),
                    rect.y.saturating_add(y),
                    rect.w,
                    rect.h,
                )
                .clip(bounds);
                window.fresh.add(moved);
            }

            for rect in surface.damage.iter() {
                stream.damage(
                    Rect::new(
                        rect.x.saturating_add(x),
                        rect.y.saturating_add(y),
                        rect.w,
                        rect.h,
                    )
                    .clip(bounds),
                );
            }
        }
    }

    fn captures_toplevel(&self, toplevel: &Surface) -> bool {
        self.capture
            .captures_toplevel(toplevel.id, toplevel.map_generation)
    }
}

trait SurfaceIntake {
    /// Keep a native-scaled CPU reader copy only while a window capture needs it.
    fn set_captured(&mut self, captured: bool) -> bool;
}

impl SurfaceIntake for Surface {
    fn set_captured(&mut self, captured: bool) -> bool {
        let previous = std::mem::replace(&mut self.captured, captured);

        if previous
            && !captured
            && let Some(cache) = &mut self.scaling.gpu_pixels
        {
            cache.take();
        }

        previous
    }
}
