//! Pass routing: keys an app rule claims (`global-keys`, `exclusive-keys`) go to that
//! app's surface instead of the focused one, press and matching release.

use super::*;

impl State {
    pub(super) fn release_pass(&mut self, time: u32, key: u32) {
        self.route_xrule(
            time,
            Combo {
                key,
                modifiers: self.seat.mods[0],
            },
            false,
            false,
        );
        self.serial = self.serial.wrapping_add(1);

        for k in &mut self.seat.keyboards {
            let Some(recipients) = &mut k.recipients else {
                continue;
            };

            let id = std::mem::take(&mut recipients[key as usize]);

            if id != 0 {
                k.deliver(
                    id,
                    self.focused.as_ref(),
                    self.seat.mods,
                    self.serial,
                    (time, key, KeyState::Released),
                    &mut self.trace,
                );
            }
        }
    }

    pub(super) fn pass_press(&mut self, time: u32, combo: Combo, bound: bool) -> bool {
        let Some(exclusive) = self.seat.keys.pass_mode(combo) else {
            return false;
        };

        if bound && !exclusive {
            return false;
        }

        self.route_xrule(time, combo, true, exclusive);
        self.serial = self.serial.wrapping_add(1);

        for k in &mut self.seat.keyboards {
            let focused = self
                .focused
                .as_ref()
                .filter(|s| k.object.id().same_client_as(&s.id()));
            let target = self.surfaces.iter().find(|s| {
                s.mapped
                    && (s.x.window.is_none() || Some(&s.obj) == focused)
                    && s.pass_combos.binary_search(&combo).is_ok()
                    && k.object.id().same_client_as(&s.obj.id())
            });
            let id = target.map(|s| s.id).or_else(|| {
                if exclusive {
                    return None;
                }

                let f = focused?;
                self.surfaces.iter().find(|s| s.obj == *f).map(|s| s.id)
            });

            if let Some(id) = id {
                if let Some(surface) = focused.cloned() {
                    self.seat.grab_press = Some(crate::handlers::dnd_grab::Press::new(
                        surface,
                        self.serial,
                        crate::handlers::dnd_grab::Grab::Keyboard(combo.key),
                    ));
                }

                k.recipients.as_mut().unwrap()[combo.key as usize] = id;
                k.deliver(
                    id,
                    self.focused.as_ref(),
                    self.seat.mods,
                    self.serial,
                    (time, combo.key, KeyState::Pressed),
                    &mut self.trace,
                );
            }
        }

        true
    }
}
