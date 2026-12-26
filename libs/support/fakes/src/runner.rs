//! Run a scripted service on its own thread, controlled from the test.
//!
//! The thread owns the bus connection and the service state. The test reaches both through
//! [`Handle::run`], which executes a closure on the service thread and returns its result, so
//! "set state" and "emit signal" are plain calls that have happened when they return.

use crate::bus::{Peer, TIMEOUT, Woke};
use std::collections::VecDeque;
use std::io::{Read, Result, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Condvar, Mutex};
use std::thread::JoinHandle;
use stilra_dbus::{Kind, Message, Value};

/// A call a fake received, kept for `expect`.
#[derive(Clone, Debug)]
pub struct Call {
    pub path: String,
    pub interface: String,
    pub member: String,
    pub body: Vec<Value>,
}

impl Call {
    pub fn of(message: &Message) -> Self {
        Self {
            path: message.path.clone().unwrap_or_default(),
            interface: message.interface.clone().unwrap_or_default(),
            member: message.member.clone().unwrap_or_default(),
            body: message.body.clone(),
        }
    }
}

/// Events a fake recorded, awaited without sleeping.
pub struct Log<T> {
    entries: Mutex<VecDeque<T>>,
    arrived: Condvar,
    failure: Mutex<Option<String>>,
}

impl<T> Default for Log<T> {
    fn default() -> Self {
        Self {
            entries: Mutex::new(VecDeque::new()),
            arrived: Condvar::new(),
            failure: Mutex::default(),
        }
    }
}

impl<T> Log<T> {
    pub(crate) fn fail(&self, reason: String) {
        let _entries = self.entries.lock().unwrap();
        *self.failure.lock().unwrap() = Some(reason);
        self.arrived.notify_all();
    }

    pub fn push(&self, entry: T) {
        self.entries.lock().unwrap().push_back(entry);
        self.arrived.notify_all();
    }

    /// Remove and return the oldest entry accepted by `matches`; earlier ones are kept.
    pub fn expect(&self, matches: impl Fn(&T) -> bool) -> T {
        let end = stilra_test::Deadline::after(TIMEOUT);
        let mut entries = self.entries.lock().unwrap();

        loop {
            if let Some(index) = entries.iter().position(&matches) {
                return entries.remove(index).expect("index found above");
            }

            let failure = self.failure.lock().unwrap().clone();
            if let Some(reason) = failure {
                drop(entries);
                panic!("service failed: {reason}");
            }

            let left = end.remaining();
            assert!(!left.is_zero(), "expected event never happened");
            let (guard, timeout) = self.arrived.wait_timeout(entries, left).unwrap();
            entries = guard;
            assert!(!timeout.timed_out(), "expected event never happened");
        }
    }

    /// Like [`Log::expect`] with no time limit, for a binary that serves until killed.
    pub fn take(&self, matches: impl Fn(&T) -> bool) -> T {
        let mut entries = self.entries.lock().unwrap();

        loop {
            if let Some(index) = entries.iter().position(&matches) {
                return entries.remove(index).expect("index found above");
            }

            entries = self.arrived.wait(entries).unwrap();
        }
    }

    /// Entries not yet taken by `expect`.
    pub fn pending(&self) -> usize {
        self.entries.lock().unwrap().len()
    }
}

/// A bus service: the names it owns and how it answers calls.
pub trait Service: Send + 'static {
    /// Well-known names to claim before the service reports ready.
    fn names(&self) -> Vec<String>;

    /// Answer one method call: send replies and signals through `peer`.
    fn handle(&mut self, peer: &mut Peer, call: &Message);

    /// Wake any outstanding call waiters when the service can no longer respond.
    fn failed(&self, _reason: String) {}
}

type Job<S> = Box<dyn FnOnce(&mut S, &mut Peer) + Send>;

pub struct Handle<S> {
    jobs: Option<Sender<Job<S>>>,
    wake: UnixStream,
    thread: Option<JoinHandle<Result<()>>>,
}

/// Start `service` on a thread connected to the bus at `address`. Returns once every name is
/// owned, so the first call from the peer under test cannot miss it.
pub fn start<S: Service>(address: &str, mut service: S) -> Result<Handle<S>> {
    let mut peer = Peer::connect(address)?;

    for name in service.names() {
        peer.claim(&name)?;
    }

    let (jobs, queue) = channel::<Job<S>>();
    let (wake, wait) = UnixStream::pair()?;
    wait.set_nonblocking(true)?;
    let thread = std::thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            serve(&mut service, &mut peer, &queue, wait)
        }));
        match outcome {
            Ok(result) => {
                if let Err(error) = &result {
                    service.failed(error.to_string());
                }
                result
            }
            Err(panic) => {
                service.failed(panic_message(&*panic));
                std::panic::resume_unwind(panic);
            }
        }
    });

    Ok(Handle {
        jobs: Some(jobs),
        wake,
        thread: Some(thread),
    })
}

fn serve<S: Service>(
    service: &mut S,
    peer: &mut Peer,
    queue: &Receiver<Job<S>>,
    mut wait: UnixStream,
) -> Result<()> {
    loop {
        while let Some(message) = peer.take_pending() {
            if message.kind == Kind::Call {
                service.handle(peer, &message);
            }
        }

        if peer.wait(Some(wait.as_fd()), None)? == Woke::Extra {
            let mut drained = [0; 64];
            if wait.read(&mut drained)? == 0 {
                return Ok(());
            }

            loop {
                match queue.try_recv() {
                    Ok(job) => job(service, peer),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
        }
    }
}

impl<S: Send + 'static> Handle<S> {
    /// Run `job` on the service thread and return what it returns.
    pub fn run<R: Send + 'static>(
        &self,
        job: impl FnOnce(&mut S, &mut Peer) -> R + Send + 'static,
    ) -> R {
        let (result, done) = channel();
        let job: Job<S> = Box::new(move |service, peer| {
            assert!(
                result.send(job(service, peer)).is_ok(),
                "service caller disconnected"
            );
        });
        self.jobs
            .as_ref()
            .expect("service running")
            .send(job)
            .expect("service thread alive");
        (&self.wake).write_all(&[1]).expect("wake service thread");

        done.recv_timeout(TIMEOUT).expect("service thread answered")
    }
}

fn finish(thread: JoinHandle<Result<()>>) -> std::result::Result<(), String> {
    match thread.join() {
        Ok(result) => result.map_err(|error| error.to_string()),
        Err(panic) => Err(panic_message(&*panic)),
    }
}

fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_else(|| "service panicked".into())
}

impl<S> Drop for Handle<S> {
    fn drop(&mut self) {
        self.jobs = None;
        let wake = self.wake.shutdown(std::net::Shutdown::Write);
        if let Some(thread) = self.thread.take()
            && let Err(reason) = finish(thread).and_then(|()| wake.map_err(|e| e.to_string()))
        {
            if std::thread::panicking() {
                eprintln!("service failed: {reason}");
            } else {
                panic!("service failed: {reason}");
            }
        }
    }
}

#[test]
fn service_errors_and_panics_reach_the_owner() {
    for thread in [
        std::thread::spawn(|| Err(std::io::Error::other("bus closed"))),
        std::thread::spawn(|| panic!("failed reply")),
    ] {
        let error = finish(thread).unwrap_err();
        assert!(
            error.contains("bus closed") || error.contains("failed reply"),
            "{error}"
        );
    }
}
