use super::idle::Idle;
use crate::spawn::Programs;
use std::io;

/// The session: its lock, its idle timers and the programs it starts.
pub(crate) struct SessionState {
    pub(crate) lock: crate::handlers::session_lock::SessionLock,
    pub(crate) idle: Idle,
    pub(crate) programs: Programs,
    /// This compositor only shows the login screen.
    pub(crate) greeter: bool,
    pub(crate) exit: bool,
}

impl SessionState {
    pub(crate) fn new(programs: Programs) -> io::Result<Self> {
        Ok(Self {
            lock: Default::default(),
            idle: Idle::new()?,
            programs,
            greeter: false,
            exit: false,
        })
    }
}
