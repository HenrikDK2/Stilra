//! Process controls. A selection identifies an incarnation of a PID, never a PID alone.
use crate::metrics::Key;
use std::io;
use stilra_sys::{
    peercred::{PeerProcess, effective_uid},
    scheduling::set_thread_nice,
};
use stilra_task_manager::Target;
pub use stilra_task_manager::protected;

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
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Other(error)
    }
}

#[cfg(test)]
pub fn apply(key: Key, action: Action) -> io::Result<()> {
    apply_local(key, action).map_err(|error| match error {
        Failure::Other(error) | Failure::PriorityDenied(error) => error,
    })
}

pub fn apply_local(key: Key, action: Action) -> Result<(), Failure> {
    apply_with(key, action, set_thread_nice)
}

fn apply_with(
    key: Key,
    action: Action,
    set_nice: impl FnOnce(u32, i32) -> io::Result<()>,
) -> Result<(), Failure> {
    // Acquire the pidfd before checking identity. Never signal a numeric PID.
    let process = PeerProcess::from_pid(key.pid)?;
    let target = Target::open(key, effective_uid())?;
    let state = target.check()?;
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
            // The numeric setpriority interval remains; a failed postcheck is unconfirmed.
            target.check().map_err(|_| {
                Failure::Other(io::Error::other("Priority unconfirmed · Refresh to check"))
            })?;
        }
    }
    Ok(())
}
