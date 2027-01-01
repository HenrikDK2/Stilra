//! The background worker behind the report hotkey. The compositor gathers the snapshot
//! and writes the report.
use std::{io, os::fd::AsFd, path::PathBuf, time::SystemTime};
use stilra_sys::event::Poll;
use stilra_sys_dmabuf::pool::Background;

pub struct Snapshot {
    pub home: PathBuf,
    pub logs: PathBuf,
    pub config: PathBuf,
    pub now: SystemTime,
    pub stamp: String,
    pub facts: String,
}

/// Bounded background worker for hotkey issue reports (`stilra report` CLI stays synchronous).
#[derive(Default)]
pub struct Worker {
    worker: Option<Background<io::Result<PathBuf>, Snapshot>>,
    in_flight: bool,
    done: Vec<io::Result<PathBuf>>,
}

impl Worker {
    #[inline]
    pub fn in_flight(&self) -> bool {
        self.in_flight
    }

    /// The job thread, for tests that wait on it and drain it themselves.
    #[cfg(feature = "unit-tests")]
    pub fn background(&self) -> Option<&Background<io::Result<PathBuf>, Snapshot>> {
        self.worker.as_ref()
    }

    /// Marks a report a test drained itself as done.
    #[cfg(feature = "unit-tests")]
    pub fn settle(&mut self) {
        self.in_flight = false;
    }

    /// Starts the worker on first use, waking `poll` with `token` when it finishes.
    pub fn submit(
        &mut self,
        poll: &Poll,
        token: u64,
        run: fn(Snapshot) -> io::Result<PathBuf>,
        snapshot: Snapshot,
    ) -> io::Result<()> {
        let worker = match &self.worker {
            Some(worker) => worker,
            None => {
                let worker = Background::with_jobs("issue-report", run)?;
                poll.watch(worker.as_fd(), token)?;
                self.worker.insert(worker)
            }
        };

        self.in_flight = true;
        worker.submit(snapshot);

        Ok(())
    }

    /// The outcomes that arrived; `None` before the first report. Hand the emptied list
    /// back with [`Self::recycle`].
    pub fn take_finished(&mut self) -> Option<Vec<io::Result<PathBuf>>> {
        let worker = self.worker.as_ref()?;
        let mut done = std::mem::take(&mut self.done);
        worker.finished(&mut done);

        if !done.is_empty() {
            self.in_flight = false;
        }

        Some(done)
    }

    pub fn recycle(&mut self, done: Vec<io::Result<PathBuf>>) {
        self.done = done;
    }
}
