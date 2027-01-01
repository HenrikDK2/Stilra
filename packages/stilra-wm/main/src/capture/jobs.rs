//! Results of the capture worker (`wm_capture::jobs`), and copies that the canvas or the
//! lock overtakes.

use crate::capture::CaptureLifecycle as _;
use crate::capture::HiddenWindowCapture as _;
use crate::capture::StreamPacing as _;
use crate::handlers::SharePools as _;
use crate::handlers::ShareSessions as _;
pub(crate) use wm_capture::jobs::*;

use super::{StopReason, handoff, pace};
use crate::capture::ApplyExclusions as _;
use crate::{state::State, trace::Event};
use wm_capture_model::Failed;

pub(crate) trait CaptureJobsDone {
    /// Keep portal pools across a canvas resize, discarding copies of the old canvas.
    fn capture_canvas_changed(&mut self);

    /// Keep a copy that crossed the lock boundary from announcing old pixels.
    fn capture_lock_changed(&mut self);

    /// The worker finished copies: complete their frames, stop what failed.
    fn capture_jobs_ready(&mut self);
}

impl CaptureJobsDone for State {
    fn capture_canvas_changed(&mut self) {
        self.capture.invalidate_frame();
        for stream in &mut self.capture.streams {
            if let Some(copy) = &mut stream.copying {
                copy.masked = true;
            }

            stream.damage_all();
        }
    }

    fn capture_lock_changed(&mut self) {
        self.capture.invalidate_frame();
        let locked = self.session.lock.locked();
        self.capture.sprite_generation = None;

        for session in &mut self.capture.sessions {
            if let Some(copy) = &mut session.copying {
                copy.masked |= locked;
            }

            // Every pixel of every buffer turns black at lock and back at unlock.
            session.damage_all();
        }

        for stream in &mut self.capture.streams {
            if let Some(copy) = &mut stream.copying {
                copy.masked |= locked;
            }

            stream.damage_all();
        }

        self.sync_stream_states();
    }

    #[inline]
    fn capture_jobs_ready(&mut self) {
        let mut finished = std::mem::take(&mut self.capture.finished);
        self.capture.jobs.finished(&mut finished);

        for mut done in finished.drain(..) {
            match done.owner {
                Owner::Pool(id, pool) => self.pool_allocated(id, pool, done.ring.take()),
                Owner::Release => {}
                Owner::Session(id) => {
                    let Some(session) = self.capture.session_mut(id) else {
                        continue;
                    };

                    if handoff::finish(session, &done, &mut self.trace).is_err() {
                        self.stop_failed_session(id);
                    }
                }
                Owner::Stream(id) => {
                    let Some(stream) = self
                        .capture
                        .streams
                        .iter_mut()
                        .find(|stream| stream.id == id)
                    else {
                        continue;
                    };

                    let mut window_root = None;

                    if let Some(copy) = &mut stream.copying
                        && copy.live
                        && let Some(window) = &stream.window
                    {
                        let root = super::window::find(&self.surfaces, window.key());
                        copy.masked |= root.is_none_or(|root| {
                            let surface = &self.surfaces[root];
                            super::window::buffer_bounds(surface) != window.bounds()
                                || self.capture.exclude.mode(surface, &self.surfaces)
                                    != stream.window_exclusion
                        });

                        if !copy.masked {
                            window_root = root;
                        }
                    }

                    let old_seq = stream.seq;

                    match pace::finish(stream, &done) {
                        Ok(Some(event)) => self.trace.push(Event::Capture(event)),
                        Ok(None) => {}
                        Err(Failed) => {
                            self.stop_stream(id, StopReason::Error);
                            continue;
                        }
                    }

                    if let Some(root) = window_root
                        && old_seq != stream.seq
                    {
                        self.present_hidden(root);
                    }
                }
            }
        }

        // Keep the buffer's capacity for the next results.
        self.capture.finished = finished;
    }
}
