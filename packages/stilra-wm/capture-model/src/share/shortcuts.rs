//! Registered portal shortcuts and held keys. The tables change only through these
//! methods; parsing triggers and verifying processes is `stilra-wm`'s
//! `capture/share/shortcuts.rs`.

use crate::shortcut_policy::Policy;
use stilra_protocols::server::share::wm_share_v1::WmShareV1;
use wayland_server::{Resource, backend::ClientId, protocol::wl_surface::WlSurface};

/// A portal session verified to belong to one Wayland client.
struct Owner {
    bind: WmShareV1,
    session: String,
    client: ClientId,
}

/// Whether `surface` belongs to `client`.
#[inline]
pub fn owns(client: &ClientId, surface: Option<&WlSurface>) -> bool {
    surface
        .and_then(Resource::client)
        .is_some_and(|peer| &peer.id() == client)
}

/// One registered shortcut of a portal session.
struct Shortcut {
    bind: WmShareV1,
    session: String,
    id: String,
    policy: Policy,
    owner: Option<ClientId>,
}

/// A shortcut whose key is down; its release is sent to the same portal even
/// after the shortcut was unbound or the modifiers changed.
struct Held {
    key: u32,
    bind: WmShareV1,
    session: String,
    id: String,
    owner: Option<ClientId>,
    ended: bool,
}

impl Held {
    fn end(&mut self, time: u32) {
        if !self.ended {
            self.bind
                .shortcut_activated(self.session.clone(), self.id.clone(), time, 0);
            self.ended = true;
        }
    }
}

/// A shortcut a press just activated.
pub struct Activation<'a> {
    pub id: &'a str,
    /// A global binding consumes its key.
    pub global: bool,
}

/// A shortcut whose key went up.
pub struct Released {
    pub id: String,
    pub global: bool,
}

/// Registered portal shortcuts and held keys.
#[derive(Default)]
pub struct Shortcuts {
    owners: Vec<Owner>,
    entries: Vec<Shortcut>,
    held: Vec<Held>,
    pub num_lock_led: Option<bool>,
}

impl Shortcuts {
    #[inline]
    pub fn has_owners(&self) -> bool {
        !self.owners.is_empty()
    }

    /// The verified client of a portal session.
    pub fn owner(&self, bind: &WmShareV1, session: &str) -> Option<ClientId> {
        self.owners
            .iter()
            .find(|owner| &owner.bind == bind && owner.session == session)
            .map(|owner| owner.client.clone())
    }

    /// Record `client`, verified by the caller, as the session's owner. A session
    /// keeps its first owner: `false` for another client or none.
    pub fn claim(&mut self, bind: &WmShareV1, session: &str, client: Option<ClientId>) -> bool {
        match (self.owner(bind, session), client) {
            (Some(owner), Some(client)) => owner == client,
            (None, Some(client)) => {
                self.owners.push(Owner {
                    bind: bind.clone(),
                    session: session.to_owned(),
                    client,
                });
                true
            }
            (_, None) => false,
        }
    }

    /// Drop one shortcut before its new trigger is judged. An older activation
    /// must not report a release to a replacement binding.
    pub fn forget(&mut self, bind: &WmShareV1, session: &str, id: &str) {
        self.entries
            .retain(|entry| !(&entry.bind == bind && entry.session == session && entry.id == id));
        for held in &mut self.held {
            if &held.bind == bind && held.session == session && held.id == id {
                held.end(0);
            }
        }
    }

    /// Whether a registered shortcut already answers `policy` for `owner`.
    pub fn taken(&self, policy: Policy, owner: Option<&ClientId>) -> bool {
        self.entries.iter().any(|entry| {
            entry.policy.overlaps(policy)
                && (entry.owner.is_none() || entry.owner.as_ref() == owner)
        })
    }

    /// Add a shortcut unless its trigger is taken; `false` when it was not added.
    #[must_use]
    pub fn register(
        &mut self,
        bind: &WmShareV1,
        session: &str,
        id: &str,
        policy: Policy,
        owner: Option<ClientId>,
    ) -> bool {
        if self.taken(policy, owner.as_ref()) {
            return false;
        }

        self.entries.push(Shortcut {
            bind: bind.clone(),
            session: session.to_owned(),
            id: id.to_owned(),
            policy,
            owner,
        });
        true
    }

    /// `Some(global)` while `key` already holds a shortcut down.
    pub fn holding(&self, key: u32) -> Option<bool> {
        let held = self.held.iter().find(|held| held.key == key)?;
        Some(held.owner.is_none())
    }

    /// Activate the first shortcut `matches` accepts and hold `key` for it.
    pub fn press(
        &mut self,
        key: u32,
        time: u32,
        matches: impl Fn(Policy, Option<&ClientId>) -> bool,
    ) -> Option<Activation<'_>> {
        let entry = self
            .entries
            .iter()
            .find(|entry| matches(entry.policy, entry.owner.as_ref()))?;

        self.held.push(Held {
            key,
            bind: entry.bind.clone(),
            session: entry.session.clone(),
            id: entry.id.clone(),
            owner: entry.owner.clone(),
            ended: false,
        });
        entry
            .bind
            .shortcut_activated(entry.session.clone(), entry.id.clone(), time, 1);

        Some(Activation {
            id: &entry.id,
            global: entry.owner.is_none(),
        })
    }

    /// End the activation `key` holds, if any.
    pub fn release(&mut self, key: u32, time: u32) -> Option<Released> {
        let index = self.held.iter().position(|held| held.key == key)?;
        let mut held = self.held.remove(index);
        held.end(time);

        Some(Released {
            global: held.owner.is_none(),
            id: held.id,
        })
    }

    pub fn held_keys(&self) -> Vec<u32> {
        self.held.iter().map(|held| held.key).collect()
    }

    /// `unbind_shortcuts`: drops every shortcut of one session of this portal.
    pub fn unbind(&mut self, bind: &WmShareV1, session: &str) {
        self.owners
            .retain(|owner| !(&owner.bind == bind && owner.session == session));
        for held in &mut self.held {
            if &held.bind == bind && held.session == session {
                held.end(0);
            }
        }

        self.entries
            .retain(|entry| !(&entry.bind == bind && entry.session == session));
    }

    /// A portal connection ended: its shortcuts and held keys go with it.
    pub fn drop_bind(&mut self, bind: &WmShareV1) {
        self.owners.retain(|owner| &owner.bind != bind);
        self.entries.retain(|entry| &entry.bind != bind);
        self.held.retain(|held| &held.bind != bind);
    }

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

    /// A held key no press made, to test the release path by itself.
    #[cfg(feature = "unit-tests")]
    pub fn hold_for_test(&mut self, key: u32, bind: &WmShareV1, session: &str, id: &str) {
        self.held.push(Held {
            key,
            bind: bind.clone(),
            session: session.to_owned(),
            id: id.to_owned(),
            owner: None,
            ended: false,
        });
    }
}
