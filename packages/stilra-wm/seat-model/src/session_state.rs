//! What the compositor keeps for the session.
use crate::{idle::Idle, session_lock::SessionLock};
use std::io;
use wm_spawn::Programs;

/// The session: its lock, its idle timers and the programs it starts.
pub struct SessionState {
    pub lock: SessionLock,
    pub idle: Idle,
    pub programs: Programs,
    /// This compositor only shows the login screen.
    pub greeter: bool,
    pub exit: bool,
}

impl SessionState {
    pub fn new(programs: Programs) -> io::Result<Self> {
        Ok(Self {
            lock: Default::default(),
            idle: Idle::new()?,
            programs,
            greeter: false,
            exit: false,
        })
    }
}
