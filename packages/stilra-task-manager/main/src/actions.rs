//! Process controls. A selection identifies an incarnation of a PID, never a PID alone.
use crate::Key;
use crate::Target;
pub use crate::protected;
use std::io;
use stilra_sys::{
    peercred::{PeerProcess, effective_uid},
    scheduling::set_thread_nice,
};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Suspend,
    Resume,
    End,
    ForceEnd,
    /// Linux nice value of the process's main thread.
    Priority(i32),
}

#[derive(Debug)]
pub enum Failure {
    PriorityDenied(io::Error),
    Other(io::Error),
    Unconfirmed,
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Other(error)
    }
}

#[cfg(test)]
pub fn apply(key: Key, action: Action) -> io::Result<()> {
    apply_local(key, action).map_err(|error| match error {
        Failure::Unconfirmed => io::Error::other("Priority unconfirmed · Refresh to check"),
        Failure::Other(error) | Failure::PriorityDenied(error) => error,
    })
}

pub fn apply_local(key: Key, action: Action) -> Result<(), Failure> {
    apply_checked(key, effective_uid(), action)
}

pub fn apply_checked(key: Key, uid: u32, action: Action) -> Result<(), Failure> {
    apply_with(key, uid, action, set_thread_nice)
}

fn apply_with(
    key: Key,
    uid: u32,
    action: Action,
    set_nice: impl FnOnce(u32, i32) -> io::Result<()>,
) -> Result<(), Failure> {
    apply_with_hook(key, uid, action, || {}, set_nice)
}

fn apply_with_hook(
    key: Key,
    uid: u32,
    action: Action,
    after_check: impl FnOnce(),
    set_nice: impl FnOnce(u32, i32) -> io::Result<()>,
) -> Result<(), Failure> {
    if crate::reserved(key.pid) {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied).into());
    }
    if let Action::Priority(nice) = action
        && !(-20..=19).contains(&nice)
    {
        return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
    }

    // Acquire the pidfd before checking identity. Never signal a numeric PID.
    const ESRCH: i32 = 3;
    let process = PeerProcess::from_pid(key.pid).map_err(|error| {
        if error.raw_os_error() == Some(ESRCH) {
            io::Error::new(io::ErrorKind::NotFound, "Process has exited")
        } else {
            error
        }
    })?;
    let target = Target::open(key, uid)?;
    let state = target.check()?;
    after_check();
    // If the pidfd is still alive after Target::check succeeded, both handles
    // are guaranteed to reference the same live incarnation of key.pid.
    if !process.is_alive() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "Process has exited").into());
    }
    match action {
        Action::Suspend => process.suspend()?,
        Action::Resume => process.resume()?,
        Action::End => {
            process.terminate()?;
            // SIGTERM stays pending until a job-control stop is lifted.
            if state == 'T' {
                process.resume()?;
            }
        }
        Action::ForceEnd => process.force_terminate()?,
        Action::Priority(nice) => {
            if let Err(error) = set_nice(key.pid, nice) {
                if error.kind() == io::ErrorKind::PermissionDenied {
                    return Err(Failure::PriorityDenied(error));
                }
                return Err(error.into());
            }
            // The numeric setpriority interval remains; if the pidfd exited or
            // the pinned /proc directory no longer matches, mark unconfirmed.
            if !process.is_alive() || target.check().is_err() {
                return Err(Failure::Unconfirmed);
            }
        }
    }
    Ok(())
}
