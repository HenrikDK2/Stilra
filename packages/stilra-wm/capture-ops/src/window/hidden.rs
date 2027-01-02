//! Frame callbacks and presentation feedback of hidden surfaces in captured trees.
//!
//! Hidden captured surfaces draw at stream rate: their callbacks fire with the
//! capture frame that holds their commit
//! (`docs/usage/display.md` `# Presentation feedback`).

use super::tree;
use crate::FrameObject;
use wm_render::presentation;
use wm_render::presentation::PresentationSurface as _;
use wm_state::State;

pub trait HiddenWindowCapture {
    /// Present hidden tree surfaces at stream rate: once per delivered frame,
    /// and once per armed frame that found nothing new, so an idle client is not starved.
    fn pace_hidden(&mut self, index: usize, root: usize, armed: FrameObject, delivered: bool);

    fn hidden_callbacks_ready(&mut self, root: usize) -> bool;

    /// Fire frame callbacks and presented feedback of the hidden surfaces in `root`'s tree.
    ///
    /// Visible tree surfaces keep the display path's timing.
    fn present_hidden(&mut self, root: usize);
}

impl HiddenWindowCapture for State {
    #[inline]
    fn pace_hidden(&mut self, index: usize, root: usize, armed: FrameObject, delivered: bool) {
        let has_waiting_callbacks = self.hidden_callbacks_ready(root);
        let Some(window) = self.capture.sessions[index].window.as_deref_mut() else {
            return;
        };

        if delivered {
            window.fired = None;
        } else if !window
            .fired
            .as_ref()
            .is_some_and(|fired| same_frame(fired, &armed))
        {
            window.fired = Some(armed);
        } else if !has_waiting_callbacks {
            return;
        }

        self.present_hidden(root);
    }

    fn hidden_callbacks_ready(&mut self, root: usize) -> bool {
        let mut parents = tree::Parents::new(&mut self.scratch.capture_parents);
        (0..self.surfaces.len()).any(|index| {
            let surface = &self.surfaces[index];
            surface.rect.is_none()
                && surface.captured
                && surface.frames.committed > 0
                && surface.frames.submitted == 0
                && surface.frames.completed == 0
                && tree::root_in(&self.surfaces, index, &mut parents) == Some(root)
        })
    }

    fn present_hidden(&mut self, root: usize) {
        let frame = presentation::Frame::offscreen(self.clock.presentation_seq);
        let now = (frame.ns / 1_000_000) as u32;

        let mut parents = tree::Parents::new(&mut self.scratch.capture_parents);

        for index in 0..self.surfaces.len() {
            let surface = &self.surfaces[index];

            if surface.rect.is_some() || !surface.captured {
                continue;
            }

            if tree::root_in(&self.surfaces, index, &mut parents) != Some(root) {
                continue;
            }

            let surface = &mut self.surfaces[index];
            surface.submit_captured_feedback();
            frame.complete(surface, &self.displays.wl, &mut self.trace);

            // Display-owned prefixes finish with the flip or completed-frame tick.
            if surface.frames.submitted == 0 && surface.frames.completed == 0 {
                let committed = std::mem::take(&mut surface.frames.committed);

                for callback in surface.frames.callbacks.drain(..committed) {
                    callback.done(now);
                }
            }
        }
    }
}

/// Whether two frame objects are the same protocol frame.
fn same_frame(first: &FrameObject, second: &FrameObject) -> bool {
    match (first, second) {
        (FrameObject::Ext(first, _), FrameObject::Ext(second, _)) => first == second,
        (FrameObject::Wlr(first, _), FrameObject::Wlr(second, _)) => first == second,
        _ => false,
    }
}
