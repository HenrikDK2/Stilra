//! Listening sockets sandboxes are accepted on.

use std::os::fd::OwnedFd;
use std::os::unix::net::UnixListener;
use std::sync::Arc;
use wm_capture::policy::Sandbox;

pub struct Listener {
    pub token: u64,
    pub socket: UnixListener,
    pub close: OwnedFd,
    pub sandbox: Arc<Sandbox>,
}

/// Listening sockets created by `commit`.
#[derive(Default)]
pub struct Listeners {
    pub next: u64,
    pub active: Vec<Listener>,
}
