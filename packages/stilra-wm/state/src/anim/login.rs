//! What is held about a login while its picture stays on screen.

use super::report::Report;
use std::collections::HashSet;
use wayland_server::{
    Resource,
    backend::{ClientId, WeakHandle},
    protocol::wl_surface::WlSurface,
};

/// The longest the first present waits for the wallpaper's first buffer.
pub const HOLD_NS: u64 = 500_000_000;
/// The longest the greeter's compositor waits for the greeter to end once its
/// connection closed.
pub const EXIT_NS: u64 = 2_000_000_000;

#[derive(Default)]
pub struct Login {
    /// Output ids whose neutral frame was retained and holds content.
    pub content: HashSet<u32>,
    pub until: Option<u64>,
    pub screen: Screen,
    pub report: Report,
}

/// The login screen, as the greeter's own compositor sees it.
#[derive(Default)]
pub enum Screen {
    #[default]
    Absent,
    /// A lock surface was mapped, drawn over this connection.
    Shown(Connection),
    /// The connection closed: the last frame stays from `since` `until` then.
    Leaving { since: u64, until: u64 },
}

pub struct Connection {
    pub client: ClientId,
    pub display: WeakHandle,
}

impl Connection {
    pub fn of(surface: &WlSurface) -> Option<Self> {
        Some(Self {
            client: surface.client()?.id(),
            display: surface.handle().clone(),
        })
    }

    pub fn open(&self) -> bool {
        self.display
            .upgrade()
            .is_some_and(|display| display.get_client_data(self.client.clone()).is_ok())
    }
}
