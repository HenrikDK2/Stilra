use std::{
    fs::File,
    io,
    marker::PhantomData,
    os::fd::{AsFd, BorrowedFd},
    process::{Child, Command, ExitStatus},
    rc::Rc,
};

use super::{
    SIG_BLOCK, SIG_SETMASK, SIGCHLD, SIGHUP, SIGINT, SIGTERM, SignalSet, change_mask, child,
    read_signal, restore_child_mask, signal_file,
};

use crate::event::{Poll, Timer};

const SIGNAL: u64 = 0;
const DEADLINE: u64 = 1;

unsafe extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}

/// A process lifecycle event delivered through [`SignalWatch`].
///
/// ```text
/// assert_ne!(stilra_sys_mapping::event::SignalEvent::Child, stilra_sys_mapping::event::SignalEvent::Stop);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalEvent {
    Child,
    Stop,
}

/// Event-loop-only child exit and shutdown signals. Open before spawning threads.
///
/// ```no_run
/// let mut signals = stilra_sys_mapping::event::SignalWatch::new()?;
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
    stop_requested: bool,
}

impl SignalWatch {
    /// Signals that request an orderly stop, including direct delivery to the child.
    pub fn is_stop_signal(signal: i32) -> bool {
        matches!(signal, SIGHUP | SIGINT | SIGTERM)
    }

    pub fn new() -> io::Result<Self> {
        Self::for_signals(&[SIGCHLD, SIGHUP, SIGINT, SIGTERM])
    }

    /// Watch only shutdown signals when child exit has its own readiness source.
    pub fn shutdown_only() -> io::Result<Self> {
        Self::for_signals(&[SIGHUP, SIGINT, SIGTERM])
    }

    fn for_signals(signals: &[i32]) -> io::Result<Self> {
        let mut blocked = SignalSet::default();
        let mut previous_mask = SignalSet::default();
        blocked.clear();

        for &signal in signals {
            blocked.add(signal);
        }

        let file = signal_file(&blocked)?;
        change_mask(SIG_BLOCK, &blocked, Some(&mut previous_mask))?;
        child::remember(previous_mask);

        Ok(Self {
            file,
            previous_mask,
            thread_bound: PhantomData,
            stop_requested: false,
        })
    }

    /// Whether a shutdown was requested, by signal or by [`Self::stop_child`].
    pub fn stop_requested(&self) -> bool {
        self.stop_requested
    }

    pub fn read(&mut self) -> io::Result<Option<SignalEvent>> {
        match read_signal(&mut self.file) {
            Ok((signal, _)) if signal == SIGCHLD as u32 => Ok(Some(SignalEvent::Child)),
            Ok(_) => {
                self.stop_requested = true;
                Ok(Some(SignalEvent::Stop))
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn restore_in_child(&self, command: &mut Command) {
        restore_child_mask(command, self.previous_mask);
        crate::file_limit::restore_in_child(command);
    }

    /// Reap a child, forwarding shutdown as SIGTERM and bounding its grace period.
    /// Restore the signal mask in the child before spawning it.
    pub fn wait_child(&mut self, mut child: Child, grace_ns: u64) -> io::Result<ExitStatus> {
        self.finish_child(&mut child, grace_ns, false)
    }

    /// Request shutdown immediately, then reap the child within its grace period.
    pub fn stop_child(&mut self, mut child: Child, grace_ns: u64) -> io::Result<ExitStatus> {
        self.finish_child(&mut child, grace_ns, true)
    }

    fn finish_child(
        &mut self,
        child: &mut Child,
        grace_ns: u64,
        stop: bool,
    ) -> io::Result<ExitStatus> {
        self.stop_requested |= stop;
        let result = self.wait_child_exit(child, grace_ns, stop);

        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }

        result
    }

    fn wait_child_exit(
        &mut self,
        child: &mut Child,
        grace_ns: u64,
        mut stop: bool,
    ) -> io::Result<ExitStatus> {
        let poll = Poll::new()?;
        poll.watch(self.as_fd(), SIGNAL)?;
        let deadline = Timer::registered(&poll, DEADLINE)?;
        let mut stopping = false;

        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }

            if stop && !stopping {
                // SAFETY: this PID belongs to our child until we reap it.
                unsafe { kill(child.id() as i32, SIGTERM) };
                deadline.set(grace_ns.max(1))?;
                stopping = true;
            }

            if poll.wait()? == DEADLINE {
                child.kill()?;
                return child.wait();
            }

            stop = self.read()? == Some(SignalEvent::Stop);
        }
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
