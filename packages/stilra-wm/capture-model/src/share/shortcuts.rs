//! Registered portal shortcuts and held keys; binding and matching them is
//! `stilra-wm`'s `capture/share/shortcuts.rs`.

use crate::shortcut_policy::Policy;
use stilra_protocols::server::share::wm_share_v1::WmShareV1;
use wayland_server::{Resource, backend::ClientId, protocol::wl_surface::WlSurface};

/// A portal session verified to belong to one Wayland client.
pub struct Owner {
    pub bind: WmShareV1,
    pub session: String,
    pub client: ClientId,
}

/// Whether `surface` belongs to `client`.
#[inline]
pub fn owns(client: &ClientId, surface: Option<&WlSurface>) -> bool {
    surface
        .and_then(Resource::client)
        .is_some_and(|peer| &peer.id() == client)
}

/// One registered shortcut of a portal session.
pub struct Shortcut {
    pub bind: WmShareV1,
    pub session: String,
    pub id: String,
    pub policy: Policy,
    pub owner: Option<ClientId>,
}

/// A shortcut whose key is down; its release is sent to the same portal even
/// after the shortcut was unbound or the modifiers changed.
pub struct Held {
    pub key: u32,
    pub bind: WmShareV1,
    pub session: String,
    pub id: String,
    pub owner: Option<ClientId>,
    pub ended: bool,
}

impl Held {
    pub fn end(&mut self, time: u32) {
        if !self.ended {
            self.bind
                .shortcut_activated(self.session.clone(), self.id.clone(), time, 0);
            self.ended = true;
        }
    }
}

/// Registered portal shortcuts and held keys.
#[derive(Default)]
pub struct Shortcuts {
    pub owners: Vec<Owner>,
    pub entries: Vec<Shortcut>,
    pub held: Vec<Held>,
    pub num_lock_led: Option<bool>,
}

impl Shortcuts {
    /// A portal connection ended: its shortcuts and held keys go with it.
    pub fn drop_bind(&mut self, bind: &WmShareV1) {
        self.owners.retain(|owner| &owner.bind != bind);
        self.entries.retain(|entry| &entry.bind != bind);
        self.held.retain(|held| &held.bind != bind);
    }
}

impl Shortcuts {
    /// Finish push-to-talk when focus leaves. Keep the physical release local without
    /// notifying the app of its timing, even if the user later returns to that app.
    pub fn leaving_focus(&mut self, next: Option<&WlSurface>) {
        for held in &mut self.held {
            if held
                .owner
                .as_ref()
                .is_some_and(|client| !owns(client, next))
            {
                held.end(0);
            }
        }
    }
}
