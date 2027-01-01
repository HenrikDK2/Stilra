//! Portal GlobalShortcuts: the combos `bind_shortcut` registered and the keys
//! currently held for them. wm key binds win; the key path in `input.rs` asks
//! here only when no wm action matched. A pointer button takes the same path
//! (`Combo.key` is its evdev code) and, like a bound key, is not delivered to
//! the focused client on press or release. Local bindings observe ordinary
//! focused delivery only and never consume the key or button.

use crate::{state::State, trace::Event};

use stilra_protocols::server::share::wm_share_v1::WmShareV1;
use wayland_server::backend::ClientId;
use wm_core::config::Combo;
mod owner;
use wm_capture_model::shortcut_policy as policy;
use policy::Policy;

#[derive(Clone, Copy)]
enum Delivery {
    Global,
    FocusedKey,
    FocusedButton,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Check,
    Global,
    Focused,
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

/// Registered portal shortcuts and held keys.
#[derive(Default)]
pub(crate) struct Shortcuts {
    owners: Vec<owner::Owner>,
    entries: Vec<Shortcut>,
    held: Vec<Held>,
    pub(crate) num_lock_led: Option<bool>,
}

impl Shortcuts {
    /// A portal connection ended: its shortcuts and held keys go with it.
    pub(crate) fn drop_bind(&mut self, bind: &WmShareV1) {
        self.owners.retain(|owner| &owner.bind != bind);
        self.entries.retain(|entry| &entry.bind != bind);
        self.held.retain(|held| &held.bind != bind);
    }
}

impl State {
    /// `bind_shortcut`: registers the trigger and answers `shortcut_status`.
    pub(crate) fn bind_shortcut(
        &mut self,
        bind: &WmShareV1,
        session: String,
        id: String,
        trigger: &str,
        scope: Scope,
    ) {
        let shortcuts = &mut self.consent.share.shortcuts;

        // A new trigger replaces the old one even when it is then rejected.
        shortcuts
            .entries
            .retain(|entry| !(&entry.bind == bind && entry.session == session && entry.id == id));

        // An older activation must not report a release to a replacement binding.
        for held in &mut shortcuts.held {
            if &held.bind == bind && held.session == session && held.id == id {
                held.end(0);
            }
        }

        let owner = if scope == Scope::Focused {
            let Some(owner) = shortcuts
                .owners
                .iter()
                .find(|owner| &owner.bind == bind && owner.session == session)
            else {
                bind.shortcut_status(session, id, 0);
                return;
            };
            Some(owner.client.clone())
        } else {
            None
        };
        let binding = self.seat.binding();
        let policy = Policy::parse(trigger, binding).filter(|policy| {
            let taken = shortcuts.entries.iter().any(|entry| {
                entry.policy.overlaps(*policy) && (entry.owner.is_none() || entry.owner == owner)
            });
            !taken
                && !policy.conflicts(|combo| {
                    (matches!(combo.key, 272 | 273) && combo.modifiers == binding)
                        || self.seat.keys.action(binding, combo).is_some()
                })
        });

        if let Some(policy) = policy
            && scope != Scope::Check
        {
            shortcuts.entries.push(Shortcut {
                bind: bind.clone(),
                session: session.clone(),
                id: id.clone(),
                policy,
                owner,
            });
        }

        bind.shortcut_status(session, id, policy.is_some().into());
    }

    /// `unbind_shortcuts`: drops every shortcut of one session of this portal.
    pub(crate) fn unbind_shortcuts(&mut self, bind: &WmShareV1, session: &str) {
        let shortcuts = &mut self.consent.share.shortcuts;
        shortcuts
            .owners
            .retain(|owner| !(&owner.bind == bind && owner.session == session));
        for held in &mut shortcuts.held {
            if &held.bind == bind && held.session == session {
                held.end(0);
            }
        }
        shortcuts
            .entries
            .retain(|entry| !(&entry.bind == bind && entry.session == session));
    }

    pub(crate) fn global_shortcut_press(&mut self, time: u32, combo: Combo) -> bool {
        self.portal_shortcut_press(time, combo, Delivery::Global)
    }

    fn portal_shortcut_press(&mut self, time: u32, combo: Combo, delivery: Delivery) -> bool {
        let key = combo.key;
        let num_lock = self.seat.mods[2] & crate::input::NUM_LOCK_MODIFIER != 0;

        let shortcuts = &mut self.consent.share.shortcuts;
        if let Some(held) = shortcuts.held.iter().find(|held| held.key == key) {
            return held.owner.is_none();
        }

        let Some(entry) = shortcuts.entries.iter().find(|entry| {
            entry.policy.matches(combo)
                && (!entry.policy.num || num_lock)
                && match (delivery, &entry.owner) {
                    (Delivery::Global, None) => true,
                    (Delivery::FocusedKey, Some(client)) => {
                        owner::owns(client, self.focused.as_ref())
                    }
                    (Delivery::FocusedButton, Some(client)) => {
                        owner::owns(client, self.focused.as_ref())
                            && owner::owns(client, self.pointer.hover.over.as_ref())
                    }
                    _ => false,
                }
        }) else {
            return false;
        };

        shortcuts.held.push(Held {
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

        if self.trace.enabled() {
            let text = format!("shortcut {}:1", entry.id);

            self.trace.push(Event::Text(text.into()));
        }

        entry.owner.is_none()
    }

    /// A pointer button went down: true when a portal shortcut took it. Not during a
    /// drag, a locked session or a shortcut inhibitor, as for keys.
    pub(crate) fn portal_shortcut_button(&mut self, time: u32, button: u32) -> bool {
        if self.drag.is_some()
            || self.selection.drag_drop.is_some()
            || self.session.lock.locked()
            || self.shortcuts_inhibited()
        {
            return false;
        }

        let combo = Combo {
            modifiers: wm_core::keymap::Mods::from_xkb(self.seat.mods[0]),
            key: button,
        };

        self.global_shortcut_press(time, combo)
    }

    /// A key or button went up: ends its activation. Only global bindings consume releases.
    pub(crate) fn portal_shortcut_release(&mut self, time: u32, key: u32) -> bool {
        let held = &mut self.consent.share.shortcuts.held;

        let Some(index) = held.iter().position(|held| held.key == key) else {
            return false;
        };

        let mut held = held.remove(index);
        let release_time = if self.session.lock.locked() { 0 } else { time };
        held.end(release_time);

        if self.trace.enabled() {
            let text = format!("shortcut {}:0", held.id);

            self.trace.push(Event::Text(text.into()));
        }

        held.owner.is_none()
    }

    /// Input state reset (focus loss, lock): ends every held shortcut.
    pub(crate) fn portal_shortcuts_release_all(&mut self) {
        let keys: Vec<u32> = self
            .consent
            .share
            .shortcuts
            .held
            .iter()
            .map(|held| held.key)
            .collect();

        for key in keys {
            self.portal_shortcut_release(0, key);
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::capture::share::Bind;
    use crate::user_data::Data;
    use std::{io::Read, os::unix::net::UnixStream, sync::Arc, time::Duration};

    #[stilra_unit::test]
    fn held_global_shortcut_is_released_when_locked_without_timestamp_leak() {
        let (harness, _peer) = crate::testing::PassHarness::new(false);
        let (mut display, mut state) = harness.into_parts();
        let mut handle = display.handle();
        let (server, mut portal_peer) = UnixStream::pair().unwrap();
        portal_peer
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let portal = handle
            .insert_client(server, Arc::new(crate::spawn::PortalPeer))
            .unwrap();
        let bind = portal
            .create_resource::<WmShareV1, _, State>(&handle, 5, Data(Bind::default()))
            .unwrap();
        let combo = Combo {
            modifiers: wm_core::keymap::Mods::default(),
            key: 30,
        };
        state.bind_shortcut(&bind, "s1".into(), "a".into(), "a", Scope::Global);
        assert!(state.global_shortcut_press(1234, combo));
        assert_eq!(state.consent.share.shortcuts.held.len(), 1);

        // Real lock transition path (`session_changed`) must release all held shortcuts.
        state.session.lock.set_locked(true);
        state.session_changed();
        assert!(state.consent.share.shortcuts.held.is_empty());
        assert!(!state.portal_shortcut_release(9999, 30));

        // Defense-in-depth: even if a held entry existed while locked, release must send time == 0.
        state.consent.share.shortcuts.held.push(Held {
            key: 30,
            bind: bind.clone(),
            session: "s1".into(),
            id: "a".into(),
            owner: None,
            ended: false,
        });
        let _ = display.flush_clients();
        let mut drain = [0u8; 512];
        let _ = portal_peer.read(&mut drain);

        let sentinel: u32 = 0x1234_5678;
        assert!(state.portal_shortcut_release(sentinel, 30));
        let _ = display.flush_clients();
        let mut wire = [0u8; 256];
        let n = portal_peer.read(&mut wire).unwrap_or(0);
        assert!(n > 0, "expected release event on wire");
        assert!(
            !wire[..n].windows(4).any(|w| w == sentinel.to_ne_bytes()),
            "locked release must not leak live timestamp"
        );
    }
}
