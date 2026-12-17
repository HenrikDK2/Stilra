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

use stilra_sys::event::Poll;
use stilra_sys_dmabuf::pool::Background;

use super::{StopReason, handoff, pace, pace::StreamWrite, ring::Ring};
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
    /// A portal stream's slot ring allocation: stream id, pool protocol id.
    Pool(u32, u32),
    /// Memory released off the main thread; nobody waits.
    Release,
}

/// How a job ended.
#[derive(Clone, Copy)]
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
    /// The ring an allocation job built.
    pub(crate) ring: Option<Ring>,
}

#[expect(
    clippy::large_enum_variant,
    reason = "Store per-frame stream writes inline"
)]
enum Work {
    Stream(StreamWrite),
    Other(Box<dyn FnOnce() -> io::Result<Option<Ring>> + Send>),
}

struct Job {
    owner: Owner,
    work: Work,
}

impl Job {
    fn run(self) -> Finished {
        let start = match &self.work {
            Work::Stream(write) if !write.trace => None,
            _ => Some(stilra_sys::time::monotonic_ns()),
        };

        let result = match self.work {
            Work::Stream(write) => write.run().map(|()| None),
            Work::Other(job) => job(),
        };

        let (outcome, ring) = match result {
            Ok(ring) => (Outcome::Copied, ring),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => (Outcome::Revoked, None),
            Err(_) => (Outcome::Failed, None),
        };

        Finished {
            owner: self.owner,
            outcome,
            worker_ns: start.map_or(0, |start| stilra_sys::time::monotonic_ns() - start),
            ring,
        }
    }
}

impl State {
    /// Keep portal pools across a canvas resize, discarding copies of the old canvas.
    pub(crate) fn capture_canvas_changed(&mut self) {
        for stream in &mut self.capture.streams {
            if let Some(copy) = &mut stream.copying {
                copy.masked = true;
            }

            stream.damage_all();
        }
    }

    /// Keep a copy that crossed the lock boundary from announcing old pixels.
    pub(crate) fn capture_lock_changed(&mut self) {
        let locked = self.session_lock.locked();
        self.capture.sprite_generation = None;

        for session in &mut self.capture.sessions {
            if let Some(copy) = &mut session.copying {
                copy.masked |= locked;
            }

            if let Some(bounds) = session.window.as_deref().map(super::window::Window::bounds) {
                session.damage(bounds);
            }
        }

        for stream in &mut self.capture.streams {
            if let Some(copy) = &mut stream.copying {
                copy.masked |= locked;
            }

            stream.damage_all();
        }

        self.sync_stream_states();
    }

    /// The worker finished copies: complete their frames, stop what failed.
    pub(crate) fn capture_jobs_ready(&mut self) {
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
                        Err(()) => {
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

/// The worker thread, started with the first job and kept while wm runs.
#[derive(Default)]
pub(crate) struct Jobs {
    worker: Option<Background<Finished, Job>>,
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
        self.start(
            poll,
            owner,
            Work::Other(Box::new(move || job().map(|()| None))),
        )
    }

    /// Queue a stream write inline in the worker's existing FIFO.
    pub(super) fn write_stream(
        &mut self,
        poll: &Poll,
        id: u32,
        write: StreamWrite,
    ) -> io::Result<()> {
        self.start(poll, Owner::Stream(id), Work::Stream(write))
    }

    /// Queue a job that builds a slot ring; it arrives in [`Finished::ring`].
    pub(crate) fn allocate(
        &mut self,
        poll: &Poll,
        owner: Owner,
        job: impl FnOnce() -> io::Result<Ring> + Send + 'static,
    ) -> io::Result<()> {
        self.start(poll, owner, Work::Other(Box::new(move || job().map(Some))))
    }

    /// Drop `value` on the worker: unmapping and unpinning large buffers stays
    /// off the main thread. Without a worker it drops here.
    pub(crate) fn release(&mut self, poll: &Poll, value: impl Send + 'static) {
        let queued = self.spawn(poll, Owner::Release, move || {
            drop(value);
            Ok(())
        });

        // A worker that cannot start already dropped the job, and the value with it.
        drop(queued);
    }

    fn start(&mut self, poll: &Poll, owner: Owner, work: Work) -> io::Result<()> {
        if self.worker.is_none() {
            let worker = Background::with_jobs("capture", Job::run)?;
            poll.watch(worker.as_fd(), TOKEN)?;
            self.worker = Some(worker);
        }

        let worker = self.worker.as_ref().expect("worker started above");

        worker.submit(Job { owner, work });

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
