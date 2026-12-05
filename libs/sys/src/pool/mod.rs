//! Persistent row workers. Linux std condvars park on private futexes.

mod background;

pub use background::Background;

use std::{
    any::Any,
    cell::Cell,
    io,
    marker::PhantomData,
    ops::Range,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread::{Builder, JoinHandle},
};

/// Work shared by all workers of one dispatch; the argument is the first band index.
type Job<'a> = dyn Fn(usize) + Sync + 'a;

/// Payload of a caught worker panic.
type Panic = Box<dyn Any + Send>;

/// Bands created per job, so fast workers can take over bands from busy cores.
const BANDS_PER_JOB: usize = 8;

/// State of one worker's mailbox.
enum Message {
    /// Nothing pending.
    Idle,
    /// Run the job starting at the band index. The job outlives the dispatch:
    /// `Pool::run_rows` waits for `Done` before its borrow ends.
    Run(&'static Job<'static>, usize),
    /// The worker finished the last job, with its panic if any.
    Done(Result<(), Panic>),
    /// Exit the worker thread.
    Stop,
}

/// Mailbox shared by the pool and one worker thread.
struct Slot {
    state: Mutex<Message>,
    /// Signals every change of `state`.
    changed: Condvar,
}

impl Slot {
    /// Replace the message and wake the other side.
    fn send(&self, message: Message) {
        *self.state.lock().unwrap() = message;
        self.changed.notify_one();
    }

    /// Wait until `ready` accepts the message, then take it and leave `Idle`.
    fn take(&self, ready: impl Fn(&Message) -> bool) -> Message {
        let state = self.state.lock().unwrap();
        let mut state = self.changed.wait_while(state, |s| !ready(s)).unwrap();

        std::mem::replace(&mut *state, Message::Idle)
    }

    /// Worker loop: run jobs and report completion until told to stop.
    fn work(&self) {
        while let Message::Run(job, first_band) =
            self.take(|s| matches!(s, Message::Run(..) | Message::Stop))
        {
            let result = catch_unwind(AssertUnwindSafe(|| job(first_band)));
            self.send(Message::Done(result));
        }
    }
}

/// View packed little-endian pixels when the whole frame is word aligned.
pub fn pixel_words(frame: &[u8]) -> Option<&[u32]> {
    // SAFETY: on x86_64 every four bytes form a valid little-endian u32.
    // align_to checks alignment; the view shares the frame's immutable borrow.
    let (prefix, words, suffix) = unsafe { frame.align_to::<u32>() };
    (prefix.is_empty() && suffix.is_empty()).then_some(words)
}

/// Fixed set of worker threads that split row ranges with the calling thread.
pub struct Pool {
    /// Mailbox and thread of each worker; the caller is not listed.
    workers: Vec<(Arc<Slot>, JoinHandle<()>)>,
    /// Makes the pool `!Sync`: only the owning thread can dispatch or wait on these slots.
    single_caller: PhantomData<Cell<()>>,
}

impl Pool {
    /// Count includes the caller, which computes the first range.
    pub fn new(count: usize) -> io::Result<Self> {
        let mut pool = Self {
            workers: Vec::new(),
            single_caller: PhantomData,
        };

        for index in 1..count {
            let slot = Arc::new(Slot {
                state: Mutex::new(Message::Idle),
                changed: Condvar::new(),
            });
            let worker = slot.clone();
            let handle = Builder::new()
                .name(format!("wm-pixel-{index}"))
                .spawn(move || worker.work())?;
            pool.workers.push((slot, handle));
        }

        Ok(pool)
    }

    /// Call `band_job` on disjoint ranges covering `0..rows` and return when all finish.
    ///
    /// Each range has at least `min_rows_per_job` rows unless `rows` is smaller.
    /// A panic in any range resumes on the caller after every worker is done.
    pub fn run_rows(
        &self,
        rows: usize,
        min_rows_per_job: usize,
        band_job: &(dyn Fn(Range<usize>) + Sync),
    ) {
        if rows == 0 {
            return;
        }

        let jobs = (rows / min_rows_per_job.max(1)).clamp(1, self.workers.len() + 1);

        if jobs == 1 {
            band_job(0..rows);
            return;
        }

        let bands = (rows / min_rows_per_job.max(1)).min(jobs.saturating_mul(BANDS_PER_JOB));
        // Let fast workers claim extra bands when other cores are busy.
        let next = AtomicUsize::new(jobs);
        let boundary = |i: usize| i * (rows / bands) + i.min(rows % bands);
        let distribute = |mut i: usize| {
            loop {
                band_job(boundary(i)..boundary(i + 1));

                if bands == jobs {
                    break;
                }

                i = next.fetch_add(1, Ordering::Relaxed);

                if i >= bands {
                    break;
                }
            }
        };

        let workers = &self.workers[..jobs - 1];
        // SAFETY: every dispatched invocation finishes before we return or resume
        // unwinding. Only this caller can dispatch. Range arithmetic fits in rows.
        let scoped = unsafe { std::mem::transmute::<&Job<'_>, &'static Job<'static>>(&distribute) };

        for (i, (slot, _)) in workers.iter().enumerate() {
            slot.send(Message::Run(scoped, i + 1));
        }

        let mut result = catch_unwind(AssertUnwindSafe(|| distribute(0)));
        let mut secondary = Vec::new();

        for (slot, _) in workers {
            if let Message::Done(Err(payload)) = slot.take(|s| matches!(s, Message::Done(_))) {
                if result.is_ok() {
                    result = Err(payload);
                } else {
                    // A payload destructor can panic. Defer it until all joins.
                    secondary.push(payload);
                }
            }
        }

        drop(secondary);

        if let Err(payload) = result {
            resume_unwind(payload);
        }
    }

    /// Distribute complete, disjoint rows of a mutable buffer.
    ///
    /// `job` receives the first row index and the rows' elements.
    pub fn run_rows_mut<T: Send>(
        &self,
        buffer: &mut [T],
        stride: usize,
        min_rows: usize,
        job: impl Fn(usize, &mut [T]) + Sync,
    ) {
        assert!(stride > 0 && buffer.len().is_multiple_of(stride));
        let ptr = buffer.as_mut_ptr().expose_provenance();
        self.run_rows(buffer.len() / stride, min_rows, &|range| {
            let start = range.start * stride;
            // SAFETY: run_rows assigns disjoint ranges within buffer, and joins
            // all users before its exclusive borrow ends. T can cross threads.
            let slice = unsafe {
                std::slice::from_raw_parts_mut(
                    std::ptr::with_exposed_provenance_mut::<T>(ptr).add(start),
                    range.len() * stride,
                )
            };

            job(range.start, slice);
        });
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        for (slot, thread) in self.workers.drain(..) {
            slot.send(Message::Stop);
            thread.join().expect("pixel worker terminated");
        }
    }
}
