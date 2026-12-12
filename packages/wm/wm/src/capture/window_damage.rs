//! Commit damage intake for window sessions and the `Surface.captured` flags.

use super::tree::{self, root_of};
use crate::state::{State, Surface};
use wm_core::layout::Rect;

impl State {
    /// Set `Surface.captured` on every surface in a captured tree, and clear it elsewhere.
    pub(crate) fn mark_captured(&mut self) {
        for index in 0..self.surfaces.len() {
            let captured = root_of(&self.surfaces, index)
                .is_some_and(|root| self.captures_toplevel(&self.surfaces[root]));
            let surface = &mut self.surfaces[index];
            let started = captured && !surface.captured;
            surface.captured = captured;

            if started {
                crate::gpu::dmabuf::capture_pixels(self, index);
            }
        }
    }

    /// Add a committed surface's damage to the window sessions showing its tree.
    ///
    /// Runs in `apply_commit` while `Surface.damage` still holds buffer-local damage.
    pub(crate) fn capture_commit(&mut self, index: usize) {
        if !self.capture.sessions.iter().any(|s| s.window.is_some())
            && !self.capture.streams.iter().any(|s| s.window.is_some())
        {
            return;
        }

        // An orphaned subsurface or popup belongs to no tree any more.
        let Some(root) = root_of(&self.surfaces, index) else {
            self.surfaces[index].captured = false;
            return;
        };

        let captured = self.captures_toplevel(&self.surfaces[root]);
        self.surfaces[index].captured = captured;

        let Some((x, y)) = captured
            .then(|| tree::position(&self.surfaces, index, root))
            .flatten()
        else {
            return;
        };

        // A commit queued before capture opened can still take the sampling path.
        crate::gpu::dmabuf::capture_pixels(self, index);

        let toplevel = &self.surfaces[root];
        let surface = &self.surfaces[index];

        for session in &mut self.capture.sessions {
            let Some(window) = session.window.as_deref_mut() else {
                continue;
            };

            if !window.shows(toplevel) {
                continue;
            }

            let bounds = window.bounds;

            for rect in surface.damage.iter() {
                let moved = Rect::new(rect.x + x, rect.y + y, rect.w, rect.h).clip(bounds);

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
                .filter(|window| window.shows(toplevel))
            else {
                continue;
            };

            let bounds = window.bounds;

            for rect in surface.damage.iter() {
                let moved = Rect::new(rect.x + x, rect.y + y, rect.w, rect.h).clip(bounds);
                window.fresh.add(moved);
            }

            for rect in surface.damage.iter() {
                stream.damage(Rect::new(rect.x + x, rect.y + y, rect.w, rect.h).clip(bounds));
            }
        }
    }

    pub(crate) fn captures_toplevel(&self, toplevel: &Surface) -> bool {
        self.capture.captures_toplevel(toplevel)
    }
}

impl crate::capture::Capture {
    pub(crate) fn has_window_capture(&self) -> bool {
        !self.sessions.is_empty() || !self.streams.is_empty()
    }

    pub(crate) fn captures_toplevel(&self, toplevel: &Surface) -> bool {
        self.sessions
            .iter()
            .filter_map(|session| session.window.as_deref())
            .chain(
                self.streams
                    .iter()
                    .filter_map(|stream| stream.window.as_deref()),
            )
            .any(|window| window.shows(toplevel))
    }
}

impl State {
    pub(crate) fn preview_reader(&self, index: usize) -> bool {
        root_of(&self.surfaces, index).is_some_and(|root| {
            self.capture.streams.iter().any(|s| {
                s.purpose == crate::capture::Purpose::Preview
                    && s.window
                        .as_ref()
                        .is_some_and(|w| w.shows(&self.surfaces[root]))
            })
        })
    }
}
