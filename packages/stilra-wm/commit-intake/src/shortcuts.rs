//! Portal GlobalShortcuts: the combos `bind_shortcut` registered and the keys
//! currently held for them. wm key binds win; the key path in `input.rs` asks
//! here only when no wm action matched. A pointer button takes the same path
//! (`Combo.key` is its evdev code) and, like a bound key, is not delivered to
//! the focused client on press or release. Local bindings observe ordinary
//! focused delivery only and never consume the key or button.

use wm_links::contracts::SeatInputLockState as _;
use wm_state::State;
use wm_trace_model::Event;

use stilra_protocols::server::share::wm_share_v1::WmShareV1;
use wm_settings::config::Combo;
pub mod owner;
pub use owner::ShortcutOwners;

use wm_capture_model::{share::shortcuts::owns, shortcut_policy::Policy};

#[derive(Clone, Copy)]
pub enum Delivery {
    Global,
    FocusedKey,
    FocusedButton,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Check,
    Global,
    Focused,
}

pub trait PortalShortcuts {
    /// `bind_shortcut`: registers the trigger and answers `shortcut_status`.
    fn bind_shortcut(
        &mut self,
        bind: &WmShareV1,
        session: String,
        id: String,
        trigger: &str,
        scope: Scope,
    );

    /// `unbind_shortcuts`: drops every shortcut of one session of this portal.
    fn unbind_shortcuts(&mut self, bind: &WmShareV1, session: &str);

    fn global_shortcut_press(&mut self, time: u32, combo: Combo) -> bool;

    fn portal_shortcut_press(&mut self, time: u32, combo: Combo, delivery: Delivery) -> bool;

    /// A pointer button went down: true when a portal shortcut took it. Not during a
    /// drag, a locked session or a shortcut inhibitor, as for keys.
    fn portal_shortcut_button(&mut self, time: u32, button: u32) -> bool;

    /// A key or button went up: ends its activation. Only global bindings consume releases.
    fn portal_shortcut_release(&mut self, time: u32, key: u32) -> bool;

    /// Input state reset (focus loss, lock): ends every held shortcut.
    fn portal_shortcuts_release_all(&mut self);
}

impl PortalShortcuts for State {
    fn bind_shortcut(
        &mut self,
        bind: &WmShareV1,
        session: String,
        id: String,
        trigger: &str,
        scope: Scope,
    ) {
        let shortcuts = &mut self.consent.share.shortcuts;

        // A new trigger replaces the old one even when it is then rejected.
        shortcuts.forget(bind, &session, &id);

        let owner = if scope == Scope::Focused {
            let Some(owner) = shortcuts.owner(bind, &session) else {
                bind.shortcut_status(session, id, 0);
                return;
            };
            Some(owner)
        } else {
            None
        };
        let binding = self.seat.binding();
        let policy = Policy::parse(trigger, binding).filter(|policy| {
            !shortcuts.taken(*policy, owner.as_ref())
                && !policy.conflicts(|combo| {
                    (matches!(combo.key, 272 | 273) && combo.modifiers == binding)
                        || self.seat.keys.action(binding, combo).is_some()
                })
        });

        // A check only asks; anything else reports what the table took.
        let accepted = match policy {
            Some(policy) if scope != Scope::Check => {
                shortcuts.register(bind, &session, &id, policy, owner)
            }
            policy => policy.is_some(),
        };

        bind.shortcut_status(session, id, accepted.into());
    }

    fn unbind_shortcuts(&mut self, bind: &WmShareV1, session: &str) {
        self.consent.share.shortcuts.unbind(bind, session);
    }

    fn global_shortcut_press(&mut self, time: u32, combo: Combo) -> bool {
        self.portal_shortcut_press(time, combo, Delivery::Global)
    }

    fn portal_shortcut_press(&mut self, time: u32, combo: Combo, delivery: Delivery) -> bool {
        let key = combo.key;
        let num_lock = self.seat.mods[2] & wm_input::NUM_LOCK_MODIFIER != 0;

        let shortcuts = &mut self.consent.share.shortcuts;
        if let Some(global) = shortcuts.holding(key) {
            return global;
        }

        let Some(pressed) = shortcuts.press(key, time, |policy, owner| {
            policy.matches(combo)
                && (!policy.num || num_lock)
                && match (delivery, owner) {
                    (Delivery::Global, None) => true,
                    (Delivery::FocusedKey, Some(client)) => owns(client, self.focused.as_ref()),
                    (Delivery::FocusedButton, Some(client)) => {
                        owns(client, self.focused.as_ref())
                            && owns(client, self.pointer.hover.over.as_ref())
                    }
                    _ => false,
                }
        }) else {
            return false;
        };

        if self.trace.enabled() {
            let text = format!("shortcut {}:1", pressed.id);

            self.trace.push(Event::Text(text.into()));
        }

        pressed.global
    }

    fn portal_shortcut_button(&mut self, time: u32, button: u32) -> bool {
        if self.drag.is_some()
            || self.selection.drag_drop.is_some()
            || self.session.lock.locked()
            || self.shortcuts_inhibited()
        {
            return false;
        }

        let combo = Combo {
            modifiers: wm_core_api::keymap::Mods::from_xkb(self.seat.mods[0]),
            key: button,
        };

        self.global_shortcut_press(time, combo)
    }

    fn portal_shortcut_release(&mut self, time: u32, key: u32) -> bool {
        let release_time = if self.session.lock.locked() { 0 } else { time };
        let Some(released) = self.consent.share.shortcuts.release(key, release_time) else {
            return false;
        };

        if self.trace.enabled() {
            let text = format!("shortcut {}:0", released.id);

            self.trace.push(Event::Text(text.into()));
        }

        released.global
    }

    fn portal_shortcuts_release_all(&mut self) {
        for key in self.consent.share.shortcuts.held_keys() {
            self.portal_shortcut_release(0, key);
        }
    }
}
