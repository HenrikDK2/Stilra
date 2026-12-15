//! A new LAN device in a notice is named by the name it announces (Bonjour,
//! NetBIOS or LLMNR, asked of the device only), with its hardware address as fallback.
//! Each new device is asked once, on its own short-lived thread bounded by
//! the lookup timeout; the answer wakes the guard's loop through an
//! eventfd. The loop itself never waits on the network.
use std::{
    io,
    net::IpAddr,
    os::fd::{AsFd, BorrowedFd},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
};
use stilra_announce::Lookup;
use stilra_sys::eventfd::EventFd;

/// More new devices at once than this get their address straight away.
const MAX_LOOKUPS: usize = 4;
const STACK: usize = 64 * 1024;

/// What the answer is for; handed back unchanged with the name.
pub struct Ask<T> {
    pub ip: IpAddr,
    pub then: T,
}

pub struct Names<T> {
    wake: EventFd,
    sender: Sender<(T, Option<String>)>,
    receiver: Receiver<(T, Option<String>)>,
    running: Arc<AtomicUsize>,
}

impl<T: Clone + Send + 'static> Names<T> {
    pub fn new() -> io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        Ok(Self {
            wake: EventFd::new(0, false)?,
            sender,
            receiver,
            running: Arc::default(),
        })
    }

    /// Start one lookup. When too many are running or no thread starts, the
    /// answer is `None` at once.
    pub fn ask(&self, ask: Ask<T>) -> io::Result<()> {
        let sender = self.sender.clone();
        let wake = self.wake.try_clone()?;
        if self.running.fetch_add(1, Ordering::AcqRel) >= MAX_LOOKUPS {
            self.running.fetch_sub(1, Ordering::AcqRel);
            let _ = sender.send((ask.then, None));
            return wake.signal(1);
        }
        let running = self.running.clone();
        let fallback = ask.then.clone();
        let spawned = thread::Builder::new()
            .name("share-names".into())
            .stack_size(STACK)
            .spawn(move || {
                let name = Lookup::system().name(ask.ip).map(|(name, _)| name);
                running.fetch_sub(1, Ordering::AcqRel);
                let _ = sender.send((ask.then, name));
                let _ = wake.signal(1);
            });
        if spawned.is_err() {
            self.running.fetch_sub(1, Ordering::AcqRel);
            let _ = self.sender.send((fallback, None));
            return self.wake.signal(1);
        }
        Ok(())
    }

    /// Answers that arrived since the last call.
    pub fn answers(&self) -> io::Result<Vec<(T, Option<String>)>> {
        self.wake.read()?;
        Ok(self.receiver.try_iter().collect())
    }
}

impl<T> AsFd for Names<T> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.wake.as_fd()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stilra_sys::event::Poll;

    #[test]
    fn answers_wake_the_loop_and_overflow_falls_back_at_once() {
        let names = Names::new().unwrap();
        let poll = Poll::new().unwrap();
        poll.watch(names.as_fd(), 1).unwrap();
        // Nothing listens on loopback's name ports: the lookup ends unanswered.
        let ip = IpAddr::from([127, 0, 0, 1]);
        for index in 0..MAX_LOOKUPS + 2 {
            names.ask(Ask { ip, then: index }).unwrap();
        }
        let mut got = Vec::new();
        while got.len() < MAX_LOOKUPS + 2 {
            assert_eq!(poll.wait().unwrap(), 1);
            got.extend(names.answers().unwrap());
        }
        got.sort();
        assert_eq!(
            got.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
            [0, 1, 2, 3, 4, 5]
        );
    }
}
