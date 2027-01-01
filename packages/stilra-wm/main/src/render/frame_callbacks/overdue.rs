//! Keeps programs running while nothing shows them.
//!
//! A frame callback or a FIFO barrier is answered when its surface is shown. On a hidden
//! workspace, behind the lock screen or with the display off that can take all night, and a
//! program that waits for it stops everything else it does too. Whatever has waited for
//! `PATIENCE_NS` is answered without a frame, so such a program draws about once a second.

use crate::render::presentation::{PresentationSurface as _, discard};
use crate::state::{State, Surface};
use stilra_sys::event::Timer;
use stilra_sys::file_limit::exhausted;
use stilra_sys::time::monotonic_ns;
use wayland_server::Resource;
use wayland_server::backend::ObjectId;

pub(crate) const TOKEN: u64 = (1 << 57) + 23;
const PATIENCE_NS: u64 = 1_000_000_000;

/// Frame callbacks overdue behaviour of the surface.
trait FrameCallbacksOverdueSurface {
    /// How many of the oldest callbacks a frame answers, either in flight or already done.
    fn answered_by_frames(&self) -> usize;
    fn oldest_callback(&self) -> Option<ObjectId>;
    fn answer_callbacks(&mut self, now: u32);
}

impl FrameCallbacksOverdueSurface for Surface {
    #[inline]
    fn answered_by_frames(&self) -> usize {
        self.frames.submitted.max(self.frames.completed)
    }

    fn oldest_callback(&self) -> Option<ObjectId> {
        self.frames.callbacks[..self.frames.committed]
            .get(self.answered_by_frames())
            .map(Resource::id)
    }

    fn answer_callbacks(&mut self, now: u32) {
        crate::profile::surfaces::callback_sent(self);
        let waiting = self.answered_by_frames()..self.frames.committed;
        self.frames.committed = waiting.start;

        for callback in self.frames.callbacks.drain(waiting) {
            callback.done(now);
        }
    }
}

/// Frame callbacks overdue behaviour of the compositor.
pub(crate) trait FrameCallbacksOverdueState {
    /// Runs every pass. Once armed it costs one test until the timer fires.
    fn watch_overdue_frames(&mut self) -> std::io::Result<()>;
    fn overdue_timer_fired(&mut self) -> std::io::Result<bool>;
    fn answer_overdue(&mut self) -> bool;
    /// Another session takes the display. What was submitted is never shown.
    fn display_left(&mut self);
    /// This session has the display again.
    fn display_returned(&mut self);
    /// One wait of `PATIENCE_NS`, without the wait.
    #[cfg(feature = "unit-tests")]
    fn let_overdue_pass(&mut self);
    /// Whether `surface` waits for a refresh of a display that is off or another session's.
    fn waits_in_dark(&self, surface: &Surface) -> bool;
}

impl FrameCallbacksOverdueState for State {
    fn watch_overdue_frames(&mut self) -> std::io::Result<()> {
        if self.callbacks.overdue.armed {
            return Ok(());
        }

        self.callbacks.overdue.waiting.clear();
        self.callbacks.overdue.waiting.extend(
            self.surfaces
                .iter()
                .filter_map(|surface| Some((surface.id, surface.oldest_callback()?))),
        );

        if self.callbacks.overdue.waiting.is_empty()
            && !self.surfaces.iter().any(|s| self.waits_in_dark(s))
        {
            return Ok(());
        }

        let timer = match &self.callbacks.overdue.timer {
            Some(timer) => timer,
            None => match Timer::registered(&self.sync.poll, TOKEN) {
                Ok(timer) => self.callbacks.overdue.timer.insert(timer),
                // Nothing is armed, so the next pass tries again.
                Err(error) if exhausted(&error) => return Ok(()),
                Err(error) => return Err(error),
            },
        };

        timer.set(PATIENCE_NS)?;
        self.callbacks.overdue.armed = true;

        Ok(())
    }

    fn overdue_timer_fired(&mut self) -> std::io::Result<bool> {
        if let Some(timer) = &self.callbacks.overdue.timer
            && timer.expired()?
        {
            return Ok(self.answer_overdue());
        }

        Ok(false)
    }

    fn answer_overdue(&mut self) -> bool {
        self.callbacks.overdue.armed = false;
        let mut answered = false;
        let now = (monotonic_ns() / 1_000_000) as u32;

        for (id, callback) in self.callbacks.overdue.waiting.drain(..) {
            if let Some(surface) = self.surfaces.iter_mut().find(|surface| surface.id == id)
                && surface.oldest_callback() == Some(callback)
            {
                surface.answer_callbacks(now);
                answered = true;
            }
        }

        for index in 0..self.surfaces.len() {
            if self.waits_in_dark(&self.surfaces[index]) {
                let surface = &mut self.surfaces[index];
                surface.frames.timing.ready = false;
                discard(
                    &mut surface.frames.presentation.ready,
                    surface.id,
                    &mut self.trace,
                );
                answered = true;
            }
        }

        answered
    }

    fn display_left(&mut self) {
        self.callbacks.overdue.away = true;

        for surface in &mut self.surfaces {
            surface.frames.submitted = 0;
            surface.frames.vblank = 0;
            surface.discard_submitted_feedback(&mut self.trace);
        }
    }

    fn display_returned(&mut self) {
        self.displays.unlit = false;
        self.callbacks.overdue.away = false;
    }

    #[cfg(feature = "unit-tests")]
    fn let_overdue_pass(&mut self) {
        self.callbacks.overdue.armed = false;
        self.watch_overdue_frames().unwrap();
        if self.callbacks.overdue.armed {
            self.answer_overdue();
        }
    }

    fn waits_in_dark(&self, surface: &Surface) -> bool {
        (surface.frames.timing.ready || surface.ready_feedback())
            && !surface.captured
            && (self.callbacks.overdue.away
                || surface
                    .output
                    .is_some_and(|output| self.session.idle.outputs_off.contains(&output)))
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
