//! Runs profile dump file work off the main loop.
//!
//! The main loop runs under realtime scheduling, and the kernel kills a realtime thread that
//! burns more than RLIMIT_RTTIME without blocking. The dump copies and serializes a ring that
//! can hold millions of samples, so its CPU work goes to a worker thread; the main thread only
//! renders state it owns, yields (a blocking sleep resets the realtime budget) between steps and
//! blocks until the files exist.
use std::{
    io::{self, BufWriter},
    path::PathBuf,
    sync::mpsc,
    thread::JoinHandle,
    time::Duration,
};

use stilra_os::AtomicWrite;

type Job = Box<dyn FnOnce() -> io::Result<()> + Send>;

/// Blocking yield between main-thread steps; resets the kernel's continuous-realtime counter.
const YIELD: Duration = Duration::from_micros(100);

/// Files written by a worker thread in submission order.
pub(super) struct Writer {
    jobs: mpsc::Sender<Job>,
    worker: JoinHandle<io::Result<()>>,
}

impl Writer {
    pub(super) fn start() -> io::Result<Self> {
        let (jobs, queue) = mpsc::channel::<Job>();
        let builder = std::thread::Builder::new().name("profile-dump".into());
        let worker = stilra_sys::event::spawn_signal_blocked(builder, move || {
            let mut result = Ok(());

            for job in queue {
                if let Err(error) = job()
                    && result.is_ok()
                {
                    result = Err(error);
                }
            }

            result
        })?;

        Ok(Self { jobs, worker })
    }

    /// Queue a file whose contents `write` produces on the worker thread.
    pub(super) fn file(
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
        let _ = self.jobs.send(job);
    }

    /// Render on the calling thread, then queue the bytes. Yields first and last.
    pub(super) fn rendered(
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

    /// Block until every queued file is on disk.
    pub(super) fn finish(self) -> io::Result<()> {
        drop(self.jobs);
        self.worker
            .join()
            .map_err(|_| io::Error::other("profile dump thread panicked"))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn thread_cpu() -> Duration {
        Duration::from_nanos(stilra_sys::scheduling::thread_cpu_ns())
    }

    fn burn(duration: Duration) {
        let start = thread_cpu();

        while thread_cpu() - start < duration {
            std::hint::black_box(0);
        }
    }

    /// A dump of a full ring costs the worker far more CPU than the loop thread may spend.
    #[test]
    fn dump_cpu_stays_off_the_calling_thread() {
        let directory = std::env::temp_dir().join(format!("stilra-dump-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();

        stilra_trace::profile::start();

        for index in 0..300_000u64 {
            stilra_trace::profile::instant!("fill", [index, 0, 0, 0]);
        }

        let snapshot = stilra_trace::profile::snapshot();
        stilra_trace::profile::stop();
        assert!(
            snapshot.samples().len() > 10_000,
            "{}",
            snapshot.samples().len()
        );

        let before = thread_cpu();
        let started = Instant::now();
        let writer = Writer::start().unwrap();
        writer.file(directory.join("wm.trace.json"), move |out| {
            snapshot.write_chrome(out)
        });
        writer.file(directory.join("spy"), |_| {
            burn(Duration::from_millis(60));
            Ok(())
        });
        writer
            .rendered(directory.join("state.json"), |out| {
                io::Write::write_all(out, b"{}")
            })
            .unwrap();
        writer.finish().unwrap();

        let on_loop_thread = thread_cpu() - before;
        let wall = started.elapsed();
        std::fs::remove_dir_all(&directory).unwrap();

        // The worker alone burned 60 ms plus the JSON; the loop thread stays far below the
        // 100 ms soft RTTIME limit and below half the work it handed off.
        assert!(wall >= Duration::from_millis(60), "{wall:?}");
        assert!(
            on_loop_thread < Duration::from_millis(15),
            "{on_loop_thread:?}"
        );
    }

    #[test]
    fn first_error_is_reported_after_the_rest_ran() {
        let writer = Writer::start().unwrap();
        writer.file(PathBuf::from("/dev/null/a"), |_| Ok(()));
        writer.file(PathBuf::from("/dev/null/b"), |_| Ok(()));

        assert!(writer.finish().is_err());
    }
}
