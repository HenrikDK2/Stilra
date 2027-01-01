//! `locked` and the watcher's `D` wait until the display shows the locked scene.
//!
//! Locking hides content in the scene at once, but outputs keep showing the
//! frame already queued. The first frame composed after locking repaints every
//! output (lock surfaces or the background colour). Its presentation, a KMS
//! page flip or a headless frame completion, confirms the lock. Monitors drawn one at a
//! time each need such a frame. Output changes during the wait require later ones. While the VT is away no frame can be
//! presented, so `locked` waits for the first flip after the VT returns. Without any monitor
//! nothing is displayed either, and `locked` need not wait. Outputs
//! that already show black (screen-off) count as showing the locked scene: nothing is
//! composed for them, and their wake repaints the locked scene first.

use super::{State, lock};
use crate::{prelude::*, trace::Event};
use wayland_server::Resource;

/// Progress of the locked scene towards the display.
#[derive(Default)]
pub(super) struct Presentation {
    /// The first frame composed with the locked scene, per output that waits for it.
    frames: Vec<(u32, u64)>,
    /// Outputs that showed it.
    seen: Vec<u32>,
    /// A frame of the locked scene reached every output.
    pub(super) shown: bool,
    /// Owner waiting for `locked`.
    waiting: Option<lock::ExtSessionLockV1>,
}

impl State {
    /// Sends `locked` now if the locked scene is shown, else after it is.
    pub(super) fn announce_lock(&mut self, object: lock::ExtSessionLockV1) {
        let dark = self.all_outputs_dark();
        let presentation = &mut self.session.lock.presentation;
        // Nothing is displayed without monitors, and every later frame is locked.
        presentation.shown |= self.outputs.is_empty() || self.displays.unlit || dark;
        if presentation.shown {
            object.locked();
        } else {
            presentation.waiting = Some(object);
        }
    }

    /// Every output's black frame was presented and it sleeps or may sleep: no pixel of the desktop is
    /// visible, and damage under them is cut, so no locked frame would ever be composed.
    /// The first frame after a wake repaints the whole output, and the scene is locked.
    fn all_outputs_dark(&self) -> bool {
        self.outputs
            .iter()
            .all(|output| self.output_may_sleep(output.id))
    }

    pub(super) fn reset_lock_presentation(&mut self) {
        self.session.lock.presentation = Presentation::default();
    }

    /// The compositor showed the locked scene: owner may unlock and `D` may follow.
    pub(crate) fn lock_presented(&self) -> bool {
        self.session.lock.locked && self.session.lock.presentation.shown
    }

    /// The frame about to be composed is `seq + 1`.
    pub(crate) fn lock_composing(&mut self) {
        if !self.session.lock.locked || self.session.lock.presentation.shown {
            return;
        }

        let frame = self.clock.seq.wrapping_add(1);

        for output in self.outputs.iter().map(|output| output.id) {
            let presentation = &mut self.session.lock.presentation;
            // perf-ok: small fixed list (one entry per output).
            let known = presentation.seen.contains(&output)
                || presentation.frames.iter().any(|(id, _)| *id == output);

            if !known && self.views.draws(output) {
                presentation.frames.push((output, frame));
            }
        }
    }

    /// An output appeared or went away: its pixels need a later locked frame.
    pub(crate) fn lock_outputs_changed(&mut self) {
        let presentation = &mut self.session.lock.presentation;

        if !presentation.shown {
            presentation.frames.clear();
            presentation.seen.clear();
        }
    }

    /// The display shows frame `sequence` on the outputs it was drawn for.
    pub(crate) fn lock_frame_shown(&mut self, sequence: u64) {
        self.black_frame_shown(sequence);

        if !self.session.lock.locked || self.session.lock.presentation.shown {
            return;
        }

        let views = &self.views;
        let presentation = &mut self.session.lock.presentation;
        presentation.frames.retain(|&(output, frame)| {
            let landed = sequence >= frame && views.draws(output);

            if landed {
                presentation.seen.push(output);
            }

            !landed
        });
        let hidden = |output: &crate::state::Output| {
            // perf-ok: small fixed list (one entry per output).
            self.session.lock.presentation.seen.contains(&output.id)
                || self.output_may_sleep(output.id)
        };

        if !self.outputs.iter().all(hidden) {
            return;
        }

        self.confirm_lock(sequence);
    }

    /// The last monitor is gone and its CRTC off. The output stays for programs, but shows
    /// nothing until [`Self::display_returned`].
    pub(crate) fn display_unlit(&mut self) {
        self.displays.unlit = true;

        if self.session.lock.locked && !self.session.lock.presentation.shown {
            self.confirm_lock(self.clock.seq);
        }
    }

    fn confirm_lock(&mut self, sequence: u64) {
        let presentation = &mut self.session.lock.presentation;
        presentation.shown = true;
        self.trace
            .push(Event::Number("session-lock-shown", sequence));
        if let Some(object) = presentation.waiting.take()
            && self.session.lock.owns(&object)
            && object.is_alive()
        {
            object.locked();
        }
    }
}
