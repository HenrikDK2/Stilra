//! Key routing to X11 windows: `--xwayland-keys all` seat keys, per-rule combos and keys
//! held until Xwayland applies a focus change.

use super::{Keys, Peer, RoutedKey};

impl crate::State {
    /// Only recheck the managed X window already holding the seat. A click
    /// elsewhere (including an override-redirect popup) grants no activation.
    pub(crate) fn check_clicked_xfocus(&mut self) {
        let Some(over) = self.hover.over.as_ref() else {
            return;
        };
        if self.focused.as_ref() != Some(over) || self.session_lock.locked() {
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

    pub fn pass_xkey(&mut self, time: u32, key: u32, down: bool) {
        use wayland_server::{Resource, protocol::wl_keyboard::KeyState};

        if self.x.keys != Keys::All {
            return;
        }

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
            }
        }
    }
}

impl crate::State {
    pub fn route_xrule(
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
                    && (!exclusive || s.pass_combos.binary_search(&combo).is_ok())
            })
            .map(|s| s.x.owner);
        for i in 0..self.surfaces.len() {
            let (previous, rest) = self.surfaces.split_at_mut(i);
            let s = &mut rest[0];
            let Some(window) = s.x.window else { continue };

            if down {
                if !s.mapped
                    || Some(&s.obj) == self.focused.as_ref()
                    || s.pass_combos.binary_search(&combo).is_err()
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

impl crate::State {
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    pub fn finish_xfocus(&mut self, window: u32) {
        use wayland_server::{Resource, protocol::wl_keyboard::KeyState};

        if self.x.focus.window != Some(window) {
            return;
        }

        if !self.surfaces.iter().any(|surface| {
            surface.x.window == Some(window)
                && surface.mapped
                && surface.rect.is_some()
                && Some(&surface.obj) == self.focused.as_ref()
        }) {
            self.x.focus.change(None);
            return;
        }

        if self.x.focus.keys.is_empty() {
            self.x.focus.finish();
            return;
        }

        for keyboard in &self.seat.keyboards {
            let k = &keyboard.object;

            if !self
                .focused
                .as_ref()
                .is_some_and(|s| k.id().same_client_as(&s.id()))
            {
                continue;
            }

            for event in &self.x.focus.keys {
                let [d, l, b, g] = event.mods;
                k.modifiers(event.serial, d, l, b, g);
                k.key(
                    event.serial,
                    event.time,
                    event.key,
                    if event.down {
                        KeyState::Pressed
                    } else {
                        KeyState::Released
                    },
                );
            }

            let [d, l, b, g] = self.seat.mods;
            k.modifiers(self.serial, d, l, b, g);
        }

        self.x.focus.finish();
    }
}
