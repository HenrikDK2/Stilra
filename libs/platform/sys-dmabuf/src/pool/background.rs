//! One persistent thread for owned jobs whose results the event loop collects.
//!
//! The pool's row workers serve one blocking dispatch at a time; a job here
//! runs while the caller goes on, and its result wakes the caller's poll
//! through an eventfd.

use std::{
    collections::VecDeque,
    io,
    os::fd::{AsFd, BorrowedFd},
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    sync::{Arc, Condvar, Mutex},
    thread::{self, Builder, JoinHandle},
};

use stilra_sys::eventfd::EventFd;

/// A queued job: runs once on the worker thread and returns its result.
type Job<T> = Box<dyn FnOnce() -> T + Send>;

/// Jobs waiting for the worker, and the stop request.
struct Inbox<J> {
    jobs: VecDeque<J>,
    stop: bool,
}

/// State shared by the owner and the worker thread.
struct Shared<T, J> {
    inbox: Mutex<Inbox<J>>,
    /// Signals a new job or the stop request.
    wake: Condvar,
    /// Results of finished jobs, oldest first; `Err` holds a job's panic.
    done: Mutex<Vec<thread::Result<T>>>,
    /// Readable while `done` holds results.
    ready: EventFd,
}

/// A worker thread that runs jobs in submission order.
///
/// Watch the descriptor behind `AsFd` in the event loop; when it is readable,
/// [`Background::finished`] collects the results.
///
/// ```no_run
/// use stilra_sys_dmabuf::pool::Background;
///
/// let worker = Background::new("example")?;
/// worker.spawn(|| 6 * 7);
/// // ... poll worker.as_fd() for readability ...
/// let mut results = Vec::new();
/// worker.finished(&mut results);
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Background<T: Send + 'static, J: Send + 'static = Job<T>> {
    shared: Arc<Shared<T, J>>,
    thread: Option<JoinHandle<()>>,
}

impl<T: Send + 'static> Background<T> {
    /// Start the worker thread, named `wm-{name}`.
    pub fn new(name: &str) -> io::Result<Self> {
        Self::with_jobs(name, |job| job())
    }

    /// Queue a closure; it runs after every job queued before it.
    pub fn spawn(&self, job: impl FnOnce() -> T + Send + 'static) {
        self.submit(Box::new(job));
    }
}

impl<T: Send + 'static, J: Send + 'static> Background<T, J> {
    /// Start a worker that stores jobs by value in its reusable queue.
    ///
    /// ```no_run
    /// use stilra_sys_dmabuf::pool::Background;
    ///
    /// let worker = Background::with_jobs("double", |value: u32| value * 2)?;
    /// worker.submit(7);
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn with_jobs(name: &str, run: fn(J) -> T) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            inbox: Mutex::new(Inbox {
                jobs: VecDeque::new(),
                stop: false,
            }),
            wake: Condvar::new(),
            done: Mutex::new(Vec::new()),
            ready: EventFd::new(0, false)?,
        });

        let worker = shared.clone();
        let thread = Builder::new()
            .name(format!("wm-{name}"))
            .spawn(move || work(&worker, run))?;

        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Queue `job`; it runs after every job queued before it.
    pub fn submit(&self, job: J) {
        let mut inbox = self.shared.inbox.lock().unwrap();
        inbox.jobs.push_back(job);
        drop(inbox);

        self.shared.wake.notify_one();
    }

    /// Withdraw the first matching job before the worker takes it. The predicate
    /// runs under the queue lock. The caller owns the job again on success and
    /// no completion will be posted for it.
    pub fn remove_queued(&self, matches: impl FnMut(&J) -> bool) -> Option<J> {
        let mut inbox = self.shared.inbox.lock().unwrap();
        let index = inbox.jobs.iter().position(matches)?;

        inbox.jobs.remove(index)
    }

    /// Take the results of every job finished so far, oldest first.
    ///
    /// Also resets the descriptor's readiness; results that arrive later make
    /// it readable again. A job's panic resumes here, on the owner's thread.
    ///
    /// Results are appended to `into`; reusing it keeps steady state free of allocations.
    pub fn finished(&self, into: &mut Vec<T>) {
        let _ = self.shared.ready.read();
        let mut done = self.shared.done.lock().unwrap();

        let completed = done.iter().position(Result::is_err).unwrap_or(done.len());
        into.extend(
            done.drain(..completed)
                .map(|result| result.expect("checked successful job")),
        );
        if !done.is_empty() {
            let Err(payload) = done.remove(0) else {
                unreachable!()
            };

            let remaining = !done.is_empty();
            drop(done);
            if remaining {
                let _ = self.shared.ready.signal(1);
            }

            resume_unwind(payload);
        }
    }
}

impl<T: Send + 'static, J: Send + 'static> AsFd for Background<T, J> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.shared.ready.as_fd()
    }
}

impl<T: Send + 'static, J: Send + 'static> Drop for Background<T, J> {
    /// Finish queued jobs, then join the thread; results nobody took are dropped.
    fn drop(&mut self) {
        self.shared.inbox.lock().unwrap().stop = true;
        self.shared.wake.notify_one();

        if let Some(thread) = self.thread.take() {
            thread.join().expect("background worker terminated");
        }
    }
}

/// Worker loop: run queued jobs in order until stopped with an empty queue.
fn work<T, J>(shared: &Shared<T, J>, run: fn(J) -> T) {
    loop {
        let job = {
            let inbox = shared.inbox.lock().unwrap();
            let mut inbox = shared
                .wake
                .wait_while(inbox, |inbox| inbox.jobs.is_empty() && !inbox.stop)
                .unwrap();

            match inbox.jobs.pop_front() {
                Some(job) => job,
                None => return,
            }
        };

        let result = catch_unwind(AssertUnwindSafe(|| run(job)));
        shared.done.lock().unwrap().push(result);

        // Overflow needs 2^64 unread signals; a failed signal only delays the wake.
        let _ = shared.ready.signal(1);
    }
}

#[test]
fn caught_panic_preserves_later_results_and_worker() {
    use std::time::Duration;
    use stilra_sys::event::wait_readable;

    let worker = Background::<u32>::new("recover").unwrap();
    let (release, blocked) = std::sync::mpsc::channel();
    let (sent, received) = std::sync::mpsc::channel();
    worker.spawn(|| 1);
    worker.spawn(|| panic!("job failed"));
    worker.spawn(|| 3);
    worker.spawn(move || {
        // Keep job 4 from signalling until we verify the wake for job 3.
        sent.send(()).unwrap();
        blocked.recv().unwrap();
        4
    });

    received.recv().unwrap();
    let mut results = Vec::new();
    assert!(catch_unwind(AssertUnwindSafe(|| worker.finished(&mut results))).is_err());
    assert!(wait_readable(worker.as_fd(), Duration::ZERO).unwrap());
    worker.finished(&mut results);
    assert_eq!(results, [1, 3]);
    assert!(!wait_readable(worker.as_fd(), Duration::ZERO).unwrap());

    release.send(()).unwrap();
    assert!(wait_readable(worker.as_fd(), Duration::from_secs(2)).unwrap());
    worker.finished(&mut results);
    assert_eq!(results, [1, 3, 4]);

    worker.spawn(|| 5);
    assert!(wait_readable(worker.as_fd(), Duration::from_secs(2)).unwrap());
    worker.finished(&mut results);
    assert_eq!(results, [1, 3, 4, 5]);
}
