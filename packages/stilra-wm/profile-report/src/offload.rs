//! Runs profile dump file work off the main loop.
//!
//! The main loop runs under realtime scheduling, and the kernel kills a realtime thread that
//! burns more than RLIMIT_RTTIME without blocking. The dump copies and serializes a ring that
//! can hold millions of samples, so its CPU work goes to a worker thread; the main thread only
//! renders state it owns, yields (a blocking sleep resets the realtime budget) between steps and
//! hands the reply to the worker, which answers once the files exist.
use std::{
    io::{self, BufWriter},
    path::PathBuf,
    sync::mpsc,
    thread::JoinHandle,
    time::Duration,
};

use stilra_os_api::AtomicWrite;

type Job = Box<dyn FnOnce() -> io::Result<()> + Send>;
type Done = Box<dyn FnOnce(io::Result<()>) + Send>;

enum Message {
    Job(Job),
    /// Last message: report the first error (or success) to the callback, on the worker.
    Done(Done),
}

/// Blocking yield between main-thread steps; resets the kernel's continuous-realtime counter.
const YIELD: Duration = Duration::from_micros(100);

/// Files written by a worker thread in submission order.
pub struct Writer {
    jobs: mpsc::Sender<Message>,
    worker: JoinHandle<io::Result<()>>,
}

impl Writer {
    pub fn start() -> io::Result<Self> {
        let (jobs, queue) = mpsc::channel::<Message>();
        let builder = std::thread::Builder::new().name("profile-dump".into());
        let worker = stilra_sys::event::spawn_signal_blocked(builder, move || {
            let mut result = Ok(());

            for message in queue {
                match message {
                    Message::Job(job) => {
                        if let Err(error) =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(job))
                                .unwrap_or_else(|_| {
                                    Err(io::Error::other("profile dump job panicked"))
                                })
                            && result.is_ok()
                        {
                            result = Err(error);
                        }
                    }
                    Message::Done(done) => {
                        done(std::mem::replace(&mut result, Ok(())));
                        break;
                    }
                }
            }

            result
        })?;

        Ok(Self { jobs, worker })
    }

    /// Queue a file whose contents `write` produces on the worker thread.
    pub fn file(
        &self,
        path: PathBuf,
        write: impl FnOnce(&mut BufWriter<&mut std::fs::File>) -> io::Result<()> + Send + 'static,
    ) {
        let job: Job = Box::new(move || {
            AtomicWrite::private(path).write_with(|file| {
                let mut out = BufWriter::new(file);
                write(&mut out)?;
                io::Write::flush(&mut out)
            })
        });
        self.send(job);
    }

    /// Queue work that writes its own files.
    pub fn job(&self, run: impl FnOnce() -> io::Result<()> + Send + 'static) {
        self.send(Box::new(run));
    }

    /// The worker only stops after `Done`, which consumes the writer, so a failed send means
    /// it died and the file will be missing.
    fn send(&self, job: Job) {
        if self.jobs.send(Message::Job(job)).is_err() {
            stilra_log::warn!("profile", "dump worker stopped: a file job was dropped");
        }
    }

    /// Render on the calling thread, then queue the bytes. Yields first and last.
    pub fn rendered(
        &self,
        path: PathBuf,
        render: impl FnOnce(&mut Vec<u8>) -> io::Result<()>,
    ) -> io::Result<()> {
        std::thread::sleep(YIELD);
        let mut bytes = Vec::new();
        render(&mut bytes)?;
        std::thread::sleep(YIELD);
        self.file(path, move |out| io::Write::write_all(out, &bytes));

        Ok(())
    }

    /// Return at once; `done` runs on the worker after every queued file is on disk.
    pub fn finish_async(self, done: impl FnOnce(io::Result<()>) + Send + 'static) {
        if let Err(mpsc::SendError(Message::Done(done))) =
            self.jobs.send(Message::Done(Box::new(done)))
        {
            done(Err(io::Error::other("profile dump worker stopped")));
        }

        // The worker ends itself after `done`; nothing joins it.
        drop(self.worker);
    }

    /// Block until every queued file is on disk.
    #[cfg(test)]
    pub fn finish(self) -> io::Result<()> {
        drop(self.jobs);
        self.worker
            .join()
            .map_err(|_| io::Error::other("profile dump thread panicked"))?
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn panicking_job_still_replies() {
        let writer = Writer::start().unwrap();
        let (send, recv) = mpsc::channel();
        writer.job(|| panic!("job failed"));
        writer.finish_async(move |result| send.send(result).unwrap());
        assert!(recv.recv().unwrap().is_err());
    }
    #[test]
    fn first_error_is_reported_after_the_rest_ran() {
        let writer = Writer::start().unwrap();
        writer.file(PathBuf::from("/dev/null/a"), |_| Ok(()));
        writer.file(PathBuf::from("/dev/null/b"), |_| Ok(()));

        assert!(writer.finish().is_err());
    }
}
