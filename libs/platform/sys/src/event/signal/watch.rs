use std::{
    fs::File,
    io,
    marker::PhantomData,
    os::fd::{AsFd, BorrowedFd},
    process::Command,
    rc::Rc,
};

use super::{
    SIG_BLOCK, SIG_SETMASK, SIGCHLD, SIGHUP, SIGINT, SIGTERM, SignalSet, change_mask, read_signal,
    restore_child_mask, signal_file,
};

/// A process lifecycle event delivered through [`SignalWatch`].
///
/// ```
/// assert_ne!(stilra_sys::event::SignalEvent::Child, stilra_sys::event::SignalEvent::Stop);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalEvent {
    Child,
    Stop,
}

/// Event-loop-only child exit and shutdown signals. Open before spawning threads.
///
/// ```no_run
/// let mut signals = stilra_sys::event::SignalWatch::new()?;
/// // Watch the descriptor, then drain pending signals on readiness.
/// while let Some(signal) = signals.read()? {
///     println!("{signal:?}");
/// }
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct SignalWatch {
    file: File,
    previous_mask: SignalSet,
    thread_bound: PhantomData<Rc<()>>,
}

impl SignalWatch {
    pub fn new() -> io::Result<Self> {
        let mut blocked = SignalSet::default();
        let mut previous_mask = SignalSet::default();
        blocked.clear();

        for signal in [SIGCHLD, SIGHUP, SIGINT, SIGTERM] {
            blocked.add(signal);
        }

        let file = signal_file(&blocked)?;
        change_mask(SIG_BLOCK, &blocked, Some(&mut previous_mask))?;

        Ok(Self {
            file,
            previous_mask,
            thread_bound: PhantomData,
        })
    }

    pub fn read(&mut self) -> io::Result<Option<SignalEvent>> {
        match read_signal(&mut self.file) {
            Ok((signal, _)) => Ok(Some(if signal == SIGCHLD as u32 {
                SignalEvent::Child
            } else {
                SignalEvent::Stop
            })),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn restore_in_child(&self, command: &mut Command) {
        restore_child_mask(command, self.previous_mask);
    }
}

impl AsFd for SignalWatch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.file.as_fd()
    }
}

impl Drop for SignalWatch {
    fn drop(&mut self) {
        let _ = change_mask(SIG_SETMASK, &self.previous_mask, None);
    }
}
