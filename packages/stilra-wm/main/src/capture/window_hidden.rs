//! Frame callbacks and presentation feedback of hidden surfaces in captured trees.
//!
//! Hidden captured surfaces draw at stream rate: their callbacks fire with the
//! capture frame that holds their commit
//! (`docs/usage/display.md` `# Presentation feedback`).

use super::{FrameObject, tree};
use crate::{handlers::presentation, state::State};

impl State {
    /// Present hidden tree surfaces at stream rate: once per delivered frame,
    /// and once per armed frame that found nothing new, so an idle client is not starved.
    pub(super) fn pace_hidden(
        &mut self,
        index: usize,
        root: usize,
        armed: FrameObject,
        delivered: bool,
    ) {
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

    fn hidden_callbacks_ready(&self, root: usize) -> bool {
        let mut parents = None;
        (0..self.surfaces.len()).any(|index| {
            let surface = &self.surfaces[index];
            surface.rect.is_none()
                && surface.captured
                && surface.committed_callbacks > 0
                && surface.submitted_callbacks == 0
                && surface.completed_callbacks == 0
                && tree::root_in(&self.surfaces, index, &mut parents) == Some(root)
        })
    }

    /// Fire frame callbacks and presented feedback of the hidden surfaces in `root`'s tree.
    ///
    /// Visible tree surfaces keep the display path's timing.
    pub(in crate::capture) fn present_hidden(&mut self, root: usize) {
        let frame = presentation::Frame::offscreen(self.presentation_seq);
        let now = (frame.ns / 1_000_000) as u32;

        let mut parents = None;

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
            frame.complete(surface, &self.wl_outputs, &mut self.trace);

            // Display-owned prefixes finish with the flip or completed-frame tick.
            if surface.submitted_callbacks == 0 && surface.completed_callbacks == 0 {
                let committed = std::mem::take(&mut surface.committed_callbacks);

                for callback in surface.callbacks.drain(..committed) {
                    callback.done(now);
                }
            }
        }
    }
}

/// Whether two frame objects are the same protocol frame.
fn same_frame(first: &FrameObject, second: &FrameObject) -> bool {
    match (first, second) {
        (FrameObject::Ext(first), FrameObject::Ext(second)) => first == second,
        (FrameObject::Wlr(first), FrameObject::Wlr(second)) => first == second,
        _ => false,
    }
}

#[cfg(feature = "unit-tests")]
#[path = "window_hidden_tests.rs"]
mod tests;
