//! Key routing to X11 windows: `--xwayland-keys all` seat keys, per-rule combos and keys
//! held until Xwayland applies a focus change.

use super::{Keys, Peer, RoutedKey};
use crate::handlers::input_lock::SeatInputLockState as _;
use crate::input::key_delivery::KeyDeliveryState as _;

pub(crate) trait XKeyState {
    /// Only recheck the managed X window already holding the seat. A click
    /// elsewhere (including an override-redirect popup) grants no activation.
    fn check_clicked_xfocus(&mut self);

    fn pass_xkey(&mut self, time: u32, key: u32, down: bool);
}

impl XKeyState for crate::State {
    fn check_clicked_xfocus(&mut self) {
        let Some(over) = self.pointer.hover.over.as_ref() else {
            return;
        };
        if self.focused.as_ref() != Some(over) || self.session.lock.locked() {
            return;
        }

        if let Some(window) = self
            .surfaces
            .iter()
            .find(|s| &s.obj == over && s.mapped && s.rect.is_some() && !s.x.override_redirect)
            .and_then(|s| s.x.window)
        {
            self.x.focus.clicked(window);
        }
    }

    fn pass_xkey(&mut self, time: u32, key: u32, down: bool) {
        use wayland_server::Resource;
        use wayland_server::protocol::wl_keyboard::KeyState;

        if self.x.keys != Keys::All {
            return;
        }

        let slot = (key as usize) / 64;
        let bit = 1u64 << (key % 64);

        if down {
            if self.shortcuts_inhibited() {
                return;
            }
        } else if let Some(word) = self.x.passed_keys.get_mut(slot) {
            if *word & bit == 0 {
                return;
            }
            *word &= !bit;
        } else {
            return;
        }

        let mut sent = false;
        for k in &self.seat.keyboards {
            let keyboard = &k.object;

            if keyboard
                .client()
                .is_some_and(|c| c.get_data::<Peer>().is_some())
                && !self
                    .focused
                    .as_ref()
                    .is_some_and(|f| keyboard.id().same_client_as(&f.id()))
            {
                self.serial = self.serial.wrapping_add(1);
                keyboard.key(
                    self.serial,
                    time,
                    key,
                    if down {
                        KeyState::Pressed
                    } else {
                        KeyState::Released
                    },
                );
                sent = true;
            }
        }

        if down
            && sent
            && let Some(word) = self.x.passed_keys.get_mut(slot)
        {
            *word |= bit;
        }
    }
}

pub(crate) trait XKeyRouteState {
    fn route_xrule(
        &mut self,
        time: u32,
        combo: wm_core::config::Combo,
        down: bool,
        exclusive: bool,
    );
}

impl XKeyRouteState for crate::State {
    fn route_xrule(
        &mut self,
        time: u32,
        combo: wm_core::config::Combo,
        down: bool,
        exclusive: bool,
    ) {
        if self.x.keys != Keys::Rules || combo.key > 247 {
            return;
        }

        let idx = combo.key as usize / 64;
        let bit = 1u64 << (combo.key % 64);
        let focused_owner = self
            .surfaces
            .iter()
            .find(|s| {
                Some(&s.obj) == self.focused.as_ref()
                    && s.x.window.is_some()
                    && (!exclusive || s.window.pass_combos.binary_search(&combo).is_ok())
            })
            .map(|s| s.x.owner);
        for i in 0..self.surfaces.len() {
            let (previous, rest) = self.surfaces.split_at_mut(i);
            let s = &mut rest[0];
            let Some(window) = s.x.window else { continue };

            if down {
                if !s.mapped
                    || Some(&s.obj) == self.focused.as_ref()
                    || s.window.pass_combos.binary_search(&combo).is_err()
                {
                    continue;
                }

                if focused_owner == Some(s.x.owner)
                    || previous.iter().any(|p| {
                        p.x.window.is_some()
                            && p.x.owner == s.x.owner
                            && p.x.pressed[idx] & bit != 0
                    })
                    || s.x.pressed[idx] & bit != 0
                {
                    continue;
                }

                s.x.pressed[idx] |= bit;
            } else {
                if s.x.pressed[idx] & bit == 0 {
                    continue;
                }

                s.x.pressed[idx] &= !bit;
            }

            self.x.events.push(RoutedKey {
                window,
                time,
                key: combo.key as u8 + 8,
                mods: combo.modifiers.xkb() as u16,
                down,
            });
            self.trace
                .push(crate::trace::Event::Number("pass", s.id.into()));
        }
    }
}

pub(crate) trait XKeyFocusState {
    fn finish_xfocus(&mut self, window: u32);
}

impl XKeyFocusState for crate::State {
    fn finish_xfocus(&mut self, window: u32) {
        if self.x.focus.window != Some(window) {
            return;
        }

        if !self.surfaces.iter().any(|surface| {
            surface.x.window == Some(window)
                && surface.mapped
                && surface.rect.is_some()
                && Some(&surface.obj) == self.focused.as_ref()
        }) {
            self.change_xfocus(None);
            return;
        }

        let overflowed = self.x.focus.overflowed();
        let keys = std::mem::take(&mut self.x.focus.keys);
        self.x.focus.finish();
        for event in keys {
            self.replay_xkey(event);
        }
        // Lost queue history may include an up for an earlier delivered press.
        // Retire only client delivery; physical/source ownership remains intact.
        if overflowed {
            self.release_delivered_keys();
        }
        self.seat.send_modifiers(self.serial, self.focused.as_ref());
    }
}
