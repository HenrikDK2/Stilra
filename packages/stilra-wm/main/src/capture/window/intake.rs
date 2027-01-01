//! Commit damage intake for window sessions and the `Surface.captured` flags.

use super::tree::root_of;
use super::tree::{self};
use crate::state::State;
use crate::state::Surface;
use wm_core::layout::Rect;

pub(crate) trait WindowIntake {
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
        let mut parents = None;

        for index in 0..self.surfaces.len() {
            let captured = tree::root_in(&self.surfaces, index, &mut parents)
                .is_some_and(|root| self.captures_toplevel(&self.surfaces[root]));
            let surface = &mut self.surfaces[index];
            let previous = surface.set_captured(captured);

            if captured {
                crate::render::hdr_surface::ensure_shadow(self, index);

                if !previous {
                    crate::gpu::dmabuf::capture_pixels(self, index);
                }
            } else if previous {
                crate::render::hdr_surface::release_shadow(self, index);
            }
        }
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
                crate::render::hdr_surface::release_shadow(self, index);
            }

            return;
        };

        let captured = self.captures_toplevel(&self.surfaces[root]);
        let previous = self.surfaces[index].set_captured(captured);

        if captured {
            crate::render::hdr_surface::ensure_shadow(self, index);
        } else if previous {
            crate::render::hdr_surface::release_shadow(self, index);
        }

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

pub(crate) trait WindowQueries {
    fn preview_reader(&self, index: usize) -> bool;
}

impl WindowQueries for State {
    #[inline]
    fn preview_reader(&self, index: usize) -> bool {
        root_of(&self.surfaces, index).is_some_and(|root| {
            self.capture.streams.iter().any(|s| {
                s.purpose == crate::capture::Purpose::Preview
                    && s.window.as_ref().is_some_and(|w| {
                        w.shows(self.surfaces[root].id, self.surfaces[root].map_generation)
                    })
            })
        })
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use crate::capture::CaptureLifecycle as _;
    use crate::capture::ComposeWindow as _;
    use crate::capture::Content;
    use crate::capture::Session;
    use crate::capture::StopReason;
    use crate::capture::WindowIntake as _;
    use crate::capture::window::Window;
    use crate::commit::scaled::gpu::ScaledGpuSurfaceOps as _;
    use crate::commit::viewport::Swapped;
    use crate::scale::Scale;
    use crate::state::PixelStorage;
    use wm_core::layout::Rect;

    #[stilra_unit::test]
    fn last_window_capture_releases_the_native_scaled_reader_copy() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let surface = &mut state.surfaces[1];
        surface.mapped = true;
        surface.image.alpha = false;
        let key = (surface.id, surface.map_generation);
        let native = (1600, 1000);
        surface.scaling.current.buffer_scale = 2;
        surface.scale = Scale::from_120(138);
        let placement = surface
            .scaling
            .current
            .place(native, surface.scale)
            .unwrap();
        let (width, height) = placement.physical;
        assert_eq!((width, height), (920, 575));
        (surface.image.w, surface.image.h) = (width, height);
        surface.scaling.placement = Some(placement);
        surface.scaling.gpu_pixels = Some(Default::default());
        let mut pixels = PixelStorage::new((native.0 * native.1 * 4) as usize);
        for (index, byte) in pixels.iter_mut().enumerate() {
            *byte = (index ^ (index >> 8)) as u8;
        }
        surface.scaling.other = Some(Box::new(Swapped {
            pixels,
            width: native.0,
            height: native.1,
        }));

        for id in [1, 2] {
            let mut session = Session::new(id, None, Content::Output { cursor: false });
            session.window = Some(Box::new(Window::new(key, Rect::new(0, 0, width, height))));
            state.capture.sessions.push(session);
        }
        state.mark_captured();
        let window = state.capture.sessions[0].window.as_deref_mut().unwrap();
        let tree = window.members(&state.surfaces, 1);
        let image = window.prepare(&state.surfaces, &tree, 1, false);
        let (pixels, _, _) = image.pixels(&state.surfaces[1], window.staging());
        let original = pixels.to_vec();
        assert_eq!(original.len(), 2_116_000);
        state.end_capture(1, StopReason::User);
        let surface = &state.surfaces[1];
        assert!(surface.captured);
        assert!(surface.scaling.gpu_pixels.as_ref().unwrap().get().is_some());

        state.end_capture(2, StopReason::User);
        let surface = &state.surfaces[1];
        assert!(!surface.captured);
        assert!(surface.scaling.gpu_pixels.as_ref().unwrap().get().is_none());
        assert!(&**surface.physical_pixels() == original.as_slice());
    }
}
