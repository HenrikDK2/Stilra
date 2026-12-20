//! One background filesystem check per completed picker. A cancelled worker
//! still occupies its slot until the current filesystem operation returns.
use super::MAX_CONCURRENT_PICKERS;
use std::{
    io,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

#[test]
fn a_slow_selection_does_not_block_another_and_close_cancels_work() {
    use std::{os::fd::AsFd, time::Duration};
    let pool = Pool::default();
    let (release, gate) = mpsc::channel();
    let (finished, seen) = mpsc::channel();
    let blocked = pool
        .start(move |cancel| {
            gate.recv().unwrap();
            finished.send(cancel.load(Ordering::Acquire)).unwrap();
            Ok(Vec::new())
        })
        .unwrap();
    let fast = pool.start(|_| Ok(vec![PathBuf::from("fast")])).unwrap();
    assert!(stilra_sys::event::wait_readable(fast.done.as_fd(), Duration::from_secs(2)).unwrap());
    assert_eq!(fast.result().unwrap(), [PathBuf::from("fast")]);
    drop(blocked);
    release.send(()).unwrap();
    assert!(seen.recv_timeout(Duration::from_secs(2)).unwrap());
}

#[test]
fn cancelled_checks_still_in_a_syscall_count_toward_the_cap() {
    let pool = Pool::default();
    let mut release = Vec::<mpsc::Sender<()>>::new();
    for _ in 0..MAX_CONCURRENT_PICKERS {
        let (tx, rx) = mpsc::channel();
        release.push(tx);
        drop(
            pool.start(move |_| {
                let _ = rx.recv();
                Ok(Vec::new())
            })
            .unwrap(),
        );
    }
    assert!(pool.start(|_| Ok(Vec::new())).is_err());
    drop(release);
}

type Paths = io::Result<Vec<PathBuf>>;

#[derive(Default)]
pub(super) struct Pool(Arc<()>);

pub(super) struct Work {
    pub done: UnixStream,
    cancelled: Arc<AtomicBool>,
    output: mpsc::Receiver<Paths>,
}

impl Pool {
    pub fn start(
        &self,
        resolve: impl FnOnce(&AtomicBool) -> Paths + Send + 'static,
    ) -> io::Result<Work> {
        // Only the portal thread can acquire slots. The pool owns one reference.
        if Arc::strong_count(&self.0) > MAX_CONCURRENT_PICKERS {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let slot = self.0.clone();
        let (done, signal) = UnixStream::pair()?;
        let (tx, output) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        std::thread::Builder::new()
            .name("picker-check".into())
            .spawn(move || {
                let _ = tx.send(resolve(&stop));
                drop(slot);
                // EOF wakes the poll even if the worker unwinds.
                drop(signal);
            })?;
        Ok(Work {
            done,
            cancelled,
            output,
        })
    }
}

impl Work {
    pub fn result(&self) -> Paths {
        self.output
            .try_recv()
            .map_err(|_| io::ErrorKind::BrokenPipe)?
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}
