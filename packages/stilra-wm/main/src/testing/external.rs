//! What a harness needs beyond in-process test clients: clients in child processes
//! (real Stilra apps on a socket pair), the readiness descriptor to block on while
//! they work, and the mapped layer surfaces they create.

use super::{Fixture, LayerInfo};
use std::{
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::UnixStream,
    },
    sync::Arc,
};

/// Ring budget (MiB) of a case. The recorder grants a process without a control thread 2 MiB in
/// 16 lanes, which the software renderer's events of one unlock already overflow.
const RING_MIB: usize = 64;

pub(super) fn start_profile() {
    stilra_trace::profile::start_with(stilra_trace::profile::Settings {
        ring_mib: Some(RING_MIB),
        ..Default::default()
    });
}

/// The whole recording. A case that counts events must not pass or fail on a truncated one.
pub(super) fn stop_profile() -> stilra_trace::profile::Snapshot {
    let recording = stilra_trace::profile::stop();
    let lost = recording.dropped() + recording.overwritten();
    assert_eq!(lost, 0, "events the recording lost");

    recording
}

impl Fixture {
    /// Record compositor events in this isolated case until the caller stops it.
    pub fn record_profile(&self) -> impl FnOnce() -> stilra_trace::profile::Snapshot + use<> {
        start_profile();
        stop_profile
    }

    /// Supply the built lock client and isolated authentication helper for
    /// the next supervised recovery. The compositor owns its child and socket.
    pub fn set_lock_recovery(&mut self, command: std::process::Command) {
        self.state.session.lock.fixture = Some(command);
    }

    /// Inserts a client served like any accepted one and returns the other end of
    /// its socket pair, for a child process (`WAYLAND_SOCKET`).
    pub fn connect_external(&mut self) -> UnixStream {
        let (server, client) = UnixStream::pair().expect("socket pair");
        let origin = crate::capture::policy::Origin::new(&server, &self.state.consent.policy);
        self.display
            .handle()
            .insert_client(server, Arc::new(origin))
            .expect("insert client");

        client
    }

    /// Readable while a compositor wakeup is ready to serve (an epoll descriptor):
    /// a harness blocks on it while a child process works.
    pub fn wakeups(&self) -> BorrowedFd<'_> {
        self.poll.as_fd()
    }

    /// Mapped layer surfaces, sorted by id.
    pub fn layers(&self) -> Vec<LayerInfo> {
        let mut layers: Vec<_> = self
            .state
            .surfaces
            .iter()
            .filter(|surface| surface.layer_shell.role.is_some() && surface.mapped)
            .map(|surface| LayerInfo {
                id: surface.id,
                namespace: surface.layer_shell.namespace.clone(),
                rect: surface.rect.map(|rect| [rect.x, rect.y, rect.w, rect.h]),
            })
            .collect();
        layers.sort_by_key(|layer| layer.id);

        layers
    }
}

impl Fixture {
    /// Inserts the private `wm-portal` connection, as wm does when it spawns the portal:
    /// the one client that sees `wm_share_v1` (scope requests, grant mirror, captures,
    /// consent, shortcuts). Returns the child's end for `WAYLAND_SOCKET`.
    pub fn connect_portal(&mut self) -> UnixStream {
        let (server, client) = UnixStream::pair().expect("socket pair");
        self.display
            .handle()
            .insert_client(server, Arc::new(crate::spawn::PortalPeer))
            .expect("insert the portal client");

        client
    }
}
