//! Portal GlobalShortcuts: the combos `bind_shortcut` registered and the keys
//! currently held for them. wm key binds win; the key path in `input.rs` asks
//! here only when no wm action matched. A pointer button takes the same path
//! (`Combo.key` is its evdev code) and, like a bound key, is not delivered to
//! the focused client on press or release. Local bindings observe ordinary
//! focused delivery only and never consume the key or button.

use super::protocol::wm_share_v1::WmShareV1;
use crate::{state::State, trace::Event};

use wayland_server::backend::ClientId;
use wm_core::config::Combo;
mod owner;

#[derive(Clone, Copy)]
enum Delivery {
    Global,
    FocusedKey,
    FocusedButton,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    Check,
    Global,
    Focused,
}

/// One registered shortcut of a portal session.
struct Shortcut {
    bind: WmShareV1,
    session: String,
    id: String,
    combo: Combo,
    owner: Option<ClientId>,
    /// The trigger has the `NUM` modifier: it fires only while Num Lock is on.
    num: bool,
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

/// The trigger without its `num` modifier, and whether it had one.
fn split_num(trigger: &str) -> (String, bool) {
    let mut num = false;
    let mut parts: Vec<&str> = trigger.split('+').collect();
    let key = parts.pop().unwrap_or("");

    parts.retain(|part| {
        let is_num = part.eq_ignore_ascii_case("num");

        num |= is_num;

        !is_num
    });
    parts.push(key);

    (parts.join("+"), num)
}

impl State {
    /// `bind_shortcut`: registers the trigger and answers `shortcut_status`.
    pub(super) fn bind_shortcut(
        &mut self,
        bind: &WmShareV1,
        session: String,
        id: String,
        trigger: &str,
        scope: Scope,
    ) {
        let shortcuts = &mut self.share.shortcuts;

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
        let (trigger, num) = split_num(trigger);

        // A pointer button is a trigger like a key; bare left and right are refused.
        let combo = Combo::parse(&trigger, self.seat.binding())
            .or_else(|| Combo::parse_button(&trigger, self.seat.binding()));

        if combo.is_none() && !trigger.is_empty() {
            stilra_log::info!(
                "input",
                trigger = trigger.as_str(),
                "portal shortcut trigger refused: unknown key or button, or bare left/right"
            );
        }

        let combo = combo.filter(|combo| {
            let taken = shortcuts.entries.iter().any(|entry| {
                entry.combo == *combo
                    && entry.num == num
                    && (entry.owner.is_none() || entry.owner == owner)
            });
            let drag = matches!(combo.key, 272 | 273) && combo.modifiers == self.seat.binding();

            !drag && !taken && self.seat.keys.action(self.seat.binding(), *combo).is_none()
        });

        if let Some(combo) = combo
            && scope != Scope::Check
        {
            shortcuts.entries.push(Shortcut {
                bind: bind.clone(),
                session: session.clone(),
                id: id.clone(),
                combo,
                owner,
                num,
            });
        }

        bind.shortcut_status(session, id, combo.is_some().into());
    }

    /// `unbind_shortcuts`: drops every shortcut of one session of this portal.
    pub(super) fn unbind_shortcuts(&mut self, bind: &WmShareV1, session: &str) {
        let shortcuts = &mut self.share.shortcuts;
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

        let shortcuts = &mut self.share.shortcuts;
        if let Some(held) = shortcuts.held.iter().find(|held| held.key == key) {
            return held.owner.is_none();
        }

        let Some(entry) = shortcuts.entries.iter().find(|entry| {
            entry.combo == combo
                && (!entry.num || num_lock)
                && match (delivery, &entry.owner) {
                    (Delivery::Global, None) => true,
                    (Delivery::FocusedKey, Some(client)) => {
                        owner::owns(client, self.focused.as_ref())
                    }
                    (Delivery::FocusedButton, Some(client)) => {
                        owner::owns(client, self.focused.as_ref())
                            && owner::owns(client, self.hover.over.as_ref())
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
            || self.drag_drop.is_some()
            || self.session_lock.locked()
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
        let held = &mut self.share.shortcuts.held;

        let Some(index) = held.iter().position(|held| held.key == key) else {
            return false;
        };

        let mut held = held.remove(index);
        held.end(time);

        if self.trace.enabled() {
            let text = format!("shortcut {}:0", held.id);

            self.trace.push(Event::Text(text.into()));
        }

        held.owner.is_none()
    }

    /// Input state reset (focus loss, lock): ends every held shortcut.
    pub(crate) fn portal_shortcuts_release_all(&mut self) {
        let keys: Vec<u32> = self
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
