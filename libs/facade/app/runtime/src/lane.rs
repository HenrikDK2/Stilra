//! Bounded background work and a single readiness source for its replies.

use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
    sync::{Arc, mpsc},
    thread,
};

use stilra_sys::eventfd::EventFd;

/// One worker's bounded request endpoint. Sending never blocks the event thread.
///
/// ```no_run
/// let results = stilra_app_runtime::Completions::new(4)?;
/// let lane = results.lane("double", 2, |value: u32| value * 2)?;
/// lane.submit(3).unwrap();
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Lane<J>(mpsc::SyncSender<J>);

impl<J> Lane<J> {
    /// Returns the original job if the lane is full or closed.
    pub fn submit(&self, job: J) -> Result<(), mpsc::TrySendError<J>> {
        self.0.try_send(job)
    }
}

/// Runs workers with typed requests and collects their replies on a stable fd.
///
/// ```no_run
/// let results = stilra_app_runtime::Completions::new(4)?;
/// let lane = results.lane("double", 2, |value: u32| value * 2)?;
/// lane.submit(3).unwrap();
/// // Register results with the event loop and call this on readiness.
/// results.drain(|reply| println!("{reply}"))?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Completions<R> {
    workers: WorkerPool<R>,
    replies: mpsc::Receiver<R>,
}

impl<R: Send + 'static> Completions<R> {
    pub fn new(capacity: usize) -> io::Result<Self> {
        let (output, replies) = mpsc::sync_channel(capacity.max(1));

        Ok(Self {
            workers: WorkerPool {
                wake: Arc::new(EventFd::new(0, false)?),
                output,
            },
            replies,
        })
    }

    pub fn workers(&self) -> WorkerPool<R> {
        WorkerPool {
            wake: self.workers.wake.clone(),
            output: self.workers.output.clone(),
        }
    }

    pub fn lane<J: Send + 'static>(
        &self,
        name: &str,
        capacity: usize,
        perform: impl FnMut(J) -> R + Send + 'static,
    ) -> io::Result<Lane<J>> {
        self.workers.lane(name, capacity, perform)
    }

    pub fn drain(&self, mut receive: impl FnMut(R)) -> io::Result<()> {
        for _ in 0..self.workers.wake.read()?.unwrap_or_default() {
            let reply = self.replies.try_recv().map_err(io::Error::other)?;
            receive(reply);
        }

        Ok(())
    }
}

/// Starts new workers which report to a shared completion source.
///
/// ```no_run
/// let results = stilra_app_runtime::Completions::new(4)?;
/// let workers = results.workers();
/// let spare = workers.lane("triple", 2, |value: u32| value * 3)?;
/// spare.submit(3).unwrap();
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct WorkerPool<R> {
    wake: Arc<EventFd>,
    output: mpsc::SyncSender<R>,
}

impl<R: Send + 'static> WorkerPool<R> {
    pub fn lane<J: Send + 'static>(
        &self,
        name: &str,
        capacity: usize,
        mut perform: impl FnMut(J) -> R + Send + 'static,
    ) -> io::Result<Lane<J>> {
        self.reporting_lane(name, capacity, move |job, _| perform(job))
    }

    /// Start a lane whose work can send intermediate updates on the completion fd.
    /// Updates are dropped when the consumer is behind. The final reply is delivered.
    ///
    /// ```no_run
    /// # fn main() -> std::io::Result<()> {
    /// let replies = stilra_app_runtime::Completions::new(4)?;
    /// let lane = replies.workers().reporting_lane("count", 1, |total: u32, report| {
    ///     report(total / 2);
    ///     total
    /// })?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn reporting_lane<J: Send + 'static>(
        &self,
        name: &str,
        capacity: usize,
        mut perform: impl FnMut(J, &dyn Fn(R)) -> R + Send + 'static,
    ) -> io::Result<Lane<J>> {
        let (sender, jobs) = mpsc::sync_channel(capacity.max(1));
        let output = self.output.clone();
        let wake = self.wake.clone();
        thread::Builder::new().name(name.into()).spawn(move || {
            for job in jobs {
                let result = perform(job, &|update| {
                    if output.try_send(update).is_ok() {
                        let _ = wake.signal(1);
                    }
                });

                if output.send(result).is_err() || wake.signal(1).is_err() {
                    break;
                }
            }
        })?;

        Ok(Lane(sender))
    }
}

impl<R> AsFd for Completions<R> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.workers.wake.as_fd()
    }
}
