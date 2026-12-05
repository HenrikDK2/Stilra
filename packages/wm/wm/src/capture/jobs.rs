//! Capture worker: output and stream copies run off the main thread.
//!
//! A copy reads the composed frame through a [`PixelLease`]. The next compose
//! reclaims the frame: a running copy stops at its next row band, its damage
//! returns to the buffer and the newest frame is copied instead. A copy that
//! follows a stopped one is protected and runs to the end (compose waits), so
//! a stream never starves under constant redraws.
//!
//! [`PixelLease`]: stilra_sys::memory::PixelLease

use std::{io, os::fd::AsFd};

use stilra_sys::{event::Poll, pool::Background};

use super::{StopReason, handoff, pace};
use crate::{state::State, trace::Event};

/// The worker's completion eventfd shares the capture token on `State.dma_poll`.
const TOKEN: u64 = super::TOKEN;

/// Who waits for a job's result.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Owner {
    /// An ext-image-copy-capture or wlr-screencopy session.
    Session(u32),
    /// A portal stream.
    Stream(u32),
}

/// How a job ended.
pub(crate) enum Outcome {
    Copied,
    /// The main thread reclaimed the frame first; nothing was delivered.
    Revoked,
    Failed,
}

/// A finished job, as the main thread collects it.
pub(crate) struct Finished {
    pub(crate) owner: Owner,
    pub(crate) outcome: Outcome,
    /// Worker time spent in the job.
    pub(crate) worker_ns: u64,
}

impl State {
    /// The worker finished copies: complete their frames, stop what failed.
    pub(crate) fn capture_jobs_ready(&mut self) {
        let mut finished = std::mem::take(&mut self.capture.finished);
        self.capture.jobs.finished(&mut finished);

        for done in finished.drain(..) {
            match done.owner {
                Owner::Session(id) => {
                    let Some(session) = self.capture.session_mut(id) else {
                        continue;
                    };

                    if handoff::finish(session, &done, &mut self.trace).is_err() {
                        self.stop_failed_session(id);
                    }
                }
                Owner::Stream(id) => {
                    let Some(stream) = self.capture.stream_mut(id) else {
                        continue;
                    };

                    match pace::finish(stream, &done) {
                        Ok(Some(event)) => self.trace.push(Event::Capture(event)),
                        Ok(None) => {}
                        Err(()) => self.stop_stream(id, StopReason::Error),
                    }
                }
            }
        }

        // Keep the buffer's capacity for the next results.
        self.capture.finished = finished;
    }
}

/// The worker thread, started with the first job and kept while wm runs.
#[derive(Default)]
pub(crate) struct Jobs {
    worker: Option<Background<Finished>>,
    /// Jobs queued or running.
    pending: usize,
}

impl Jobs {
    /// Queue `job` for `owner`; `Err` when the worker cannot start.
    pub(crate) fn spawn(
        &mut self,
        poll: &Poll,
        owner: Owner,
        job: impl FnOnce() -> io::Result<()> + Send + 'static,
    ) -> io::Result<()> {
        if self.worker.is_none() {
            let worker = Background::new("capture")?;
            poll.watch(worker.as_fd(), TOKEN)?;
            self.worker = Some(worker);
        }

        let worker = self.worker.as_ref().expect("worker started above");

        worker.spawn(move || {
            let start = stilra_sys::time::monotonic_ns();

            let outcome = match job() {
                Ok(()) => Outcome::Copied,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => Outcome::Revoked,
                Err(_) => Outcome::Failed,
            };

            Finished {
                owner,
                outcome,
                worker_ns: stilra_sys::time::monotonic_ns() - start,
            }
        });

        self.pending += 1;

        Ok(())
    }

    /// Move the results of every job finished so far into `into`, oldest first.
    pub(crate) fn finished(&mut self, into: &mut Vec<Finished>) {
        let Some(worker) = &self.worker else {
            return;
        };

        let before = into.len();
        worker.finished(into);
        self.pending -= into.len() - before;
    }
}
