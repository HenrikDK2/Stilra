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

use crate::{ring::Ring, slot::StreamWrite};

/// Poll token for write fences of busy dma-buf targets and for worker completions.
pub const TOKEN: u64 = 12;

/// Who waits for a job's result.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Owner {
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
pub enum Outcome {
    Copied,
    /// The main thread reclaimed the frame first; nothing was delivered.
    Revoked,
    Failed,
}

/// A finished job, as the main thread collects it.
pub struct Finished {
    pub owner: Owner,
    pub outcome: Outcome,
    /// Worker time spent in the job.
    pub worker_ns: u64,
    /// The ring an allocation job built.
    pub ring: Option<Ring>,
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

/// The worker thread, started with the first job and kept from then on.
#[derive(Default)]
pub struct Jobs {
    worker: Option<Background<Finished, Job>>,
    /// Jobs queued or running.
    pending: usize,
}

impl Jobs {
    /// Queue `job` for `owner`; `Err` when the worker cannot start.
    pub fn spawn(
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
    pub fn write_stream(&mut self, poll: &Poll, id: u32, write: StreamWrite) -> io::Result<()> {
        self.start(poll, Owner::Stream(id), Work::Stream(write))
    }

    /// Queue a job that builds a slot ring; it arrives in [`Finished::ring`].
    pub fn allocate(
        &mut self,
        poll: &Poll,
        owner: Owner,
        job: impl FnOnce() -> io::Result<Ring> + Send + 'static,
    ) -> io::Result<()> {
        self.start(poll, owner, Work::Other(Box::new(move || job().map(Some))))
    }

    /// Drop `value` on the worker: unmapping and unpinning large buffers stays
    /// off the main thread. Without a worker it drops here.
    pub fn release(&mut self, poll: &Poll, value: impl Send + 'static) {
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
    pub fn finished(&mut self, into: &mut Vec<Finished>) {
        let Some(worker) = &self.worker else {
            return;
        };

        let before = into.len();
        worker.finished(into);
        self.pending -= into.len() - before;
    }
}
