//! Work that waits on the network, such as asking a new LAN device for its
//! name or a router for its key, runs on short-lived threads bounded by the
//! work's own timeout; each answer wakes the guard's loop through an
//! eventfd. The loop itself never waits on the network.
use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
};
use stilra_sys::eventfd::EventFd;

const STACK: usize = 64 * 1024;

pub struct Jobs<T, R> {
    name: &'static str,
    /// More jobs at once than this get the fallback answer straight away.
    limit: usize,
    wake: EventFd,
    sender: Sender<(T, R)>,
    receiver: Receiver<(T, R)>,
    running: Arc<AtomicUsize>,
}

impl<T: Send + 'static, R: Send + 'static> Jobs<T, R> {
    pub fn new(name: &'static str, limit: usize) -> io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        Ok(Self {
            name,
            limit,
            wake: EventFd::new(0, false)?,
            sender,
            receiver,
            running: Arc::default(),
        })
    }

    /// Start `job`; `then` comes back with its answer. When too many run or
    /// no thread starts, the answer is `fallback` at once.
    pub fn run(
        &self,
        then: T,
        job: impl FnOnce() -> R + Send + 'static,
        fallback: impl FnOnce() -> R,
    ) -> io::Result<()> {
        if self.running.fetch_add(1, Ordering::AcqRel) >= self.limit {
            self.running.fetch_sub(1, Ordering::AcqRel);
            if self.sender.send((then, fallback())).is_err() {
                stilra_log::warn!("jobs", name = self.name, "job fallback channel closed");
            }
            return self.wake.signal(1);
        }
        let wake = match self.wake.try_clone() {
            Ok(wake) => wake,
            Err(error) => {
                self.running.fetch_sub(1, Ordering::AcqRel);
                return Err(error);
            }
        };

        let (sender, running, job_name) = (self.sender.clone(), self.running.clone(), self.name);
        // The thread owns `then` only once it started; a failed start hands it back.
        let (handoff, start) = mpsc::sync_channel::<T>(1);
        let spawned = thread::Builder::new()
            .name(self.name.into())
            .stack_size(STACK)
            .spawn(move || {
                let Ok(then) = start.recv() else {
                    running.fetch_sub(1, Ordering::AcqRel);
                    return;
                };
                let answer = job();
                running.fetch_sub(1, Ordering::AcqRel);
                if sender.send((then, answer)).is_err() {
                    stilra_log::warn!("jobs", name = job_name, "job result channel closed");
                }
                if let Err(error) = wake.signal(1) {
                    stilra_log::warn!("jobs", name = job_name, error = error, "job wake failed");
                }
            });
        if spawned.is_err() {
            self.running.fetch_sub(1, Ordering::AcqRel);
            if self.sender.send((then, fallback())).is_err() {
                stilra_log::warn!(
                    "jobs",
                    name = self.name,
                    "job spawn fallback channel closed"
                );
            }
            return self.wake.signal(1);
        }

        if handoff.send(then).is_err() {
            stilra_log::warn!("jobs", name = self.name, "job handoff failed");
        }
        Ok(())
    }

    /// Answers that arrived since the last call.
    pub fn answers(&self) -> io::Result<Vec<(T, R)>> {
        self.wake.read()?;
        Ok(self.receiver.try_iter().collect())
    }
}

impl<T, R> AsFd for Jobs<T, R> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.wake.as_fd()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;
    use stilra_sys::event::Poll;

    #[test]
    fn answers_wake_the_loop_and_overflow_falls_back_at_once() {
        let jobs = Jobs::new("test-jobs", 4).unwrap();
        let poll = Poll::new().unwrap();
        poll.watch(jobs.as_fd(), 1).unwrap();
        // Jobs hold until released, so four are running when the rest arrive.
        let (release, gate) = mpsc::channel::<()>();
        let gate = Arc::new(std::sync::Mutex::new(gate));
        for index in 0..6 {
            let gate = gate.clone();
            let held = move || {
                let _recv = gate.lock().unwrap().recv().is_ok();
                Some(index)
            };
            jobs.run(index, held, || None).unwrap();
        }
        for _ in 0..4 {
            release.send(()).unwrap();
        }
        let mut got = Vec::new();
        while got.len() < 6 {
            assert_eq!(poll.wait().unwrap(), 1);
            got.extend(jobs.answers().unwrap());
        }
        got.sort();
        let answered = got.iter().filter(|(_, answer)| answer.is_some()).count();
        assert_eq!(
            got.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
            [0, 1, 2, 3, 4, 5]
        );
        assert_eq!(answered, 4);
    }
}
