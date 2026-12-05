//! Portal GlobalShortcuts: the combos `bind_shortcut` registered and the keys
//! currently held for them. wm key binds win; the key path in `input.rs` asks
//! here only when no wm action matched.

use super::protocol::wm_share_v1::WmShareV1;
use crate::{state::State, trace::Event};

use wm_core::config::Combo;

/// One registered shortcut of a portal session.
struct Shortcut {
    bind: WmShareV1,
    session: String,
    id: String,
    combo: Combo,
}

/// A shortcut whose key is down; its release is sent to the same portal even
/// after the shortcut was unbound or the modifiers changed.
struct Held {
    key: u32,
    bind: WmShareV1,
    session: String,
    id: String,
}

/// Registered portal shortcuts and held keys.
#[derive(Default)]
pub(crate) struct Shortcuts {
    entries: Vec<Shortcut>,
    held: Vec<Held>,
}

impl Shortcuts {
    /// A portal connection ended: its shortcuts and held keys go with it.
    pub(crate) fn drop_bind(&mut self, bind: &WmShareV1) {
        self.entries.retain(|entry| &entry.bind != bind);
        self.held.retain(|held| &held.bind != bind);
    }
}

impl State {
    /// `bind_shortcut`: registers the trigger and answers `shortcut_status`.
    pub(super) fn bind_shortcut(
        &mut self,
        bind: &WmShareV1,
        session: String,
        id: String,
        trigger: &str,
    ) {
        let shortcuts = &mut self.share.shortcuts;

        // A new trigger replaces the old one even when it is then rejected.
        shortcuts
            .entries
            .retain(|entry| !(&entry.bind == bind && entry.session == session && entry.id == id));

        let combo = Combo::parse(trigger, self.binding_mod).filter(|combo| {
            let taken = shortcuts.entries.iter().any(|entry| entry.combo == *combo);

            !taken && self.keys.action(self.binding_mod, *combo).is_none()
        });

        if let Some(combo) = combo {
            shortcuts.entries.push(Shortcut {
                bind: bind.clone(),
                session: session.clone(),
                id: id.clone(),
                combo,
            });
        }

        bind.shortcut_status(session, id, combo.is_some().into());
    }

    /// `unbind_shortcuts`: drops every shortcut of one session of this portal.
    pub(super) fn unbind_shortcuts(&mut self, bind: &WmShareV1, session: &str) {
        self.share
            .shortcuts
            .entries
            .retain(|entry| !(&entry.bind == bind && entry.session == session));
    }

    /// A key went down with no wm action: true when a portal shortcut took it.
    pub(crate) fn portal_shortcut_press(&mut self, time: u32, key: u32, combo: Combo) -> bool {
        let shortcuts = &mut self.share.shortcuts;

        let Some(entry) = shortcuts.entries.iter().find(|entry| entry.combo == combo) else {
            return false;
        };

        shortcuts.held.push(Held {
            key,
            bind: entry.bind.clone(),
            session: entry.session.clone(),
            id: entry.id.clone(),
        });

        entry
            .bind
            .shortcut_activated(entry.session.clone(), entry.id.clone(), time, 1);

        if self.trace.enabled() {
            let text = format!("shortcut {}:1", entry.id);

            self.trace.push(Event::Text(text.into()));
        }

        true
    }

    /// A key went up: ends the shortcut it started, if any.
    pub(crate) fn portal_shortcut_release(&mut self, time: u32, key: u32) {
        let held = &mut self.share.shortcuts.held;

        let Some(index) = held.iter().position(|held| held.key == key) else {
            return;
        };

        let held = held.remove(index);

        held.bind
            .shortcut_activated(held.session, held.id.clone(), time, 0);

        if self.trace.enabled() {
            let text = format!("shortcut {}:0", held.id);

            self.trace.push(Event::Text(text.into()));
        }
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
