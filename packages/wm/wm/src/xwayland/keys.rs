use super::Peer;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    Off,
    On,
    #[default]
    Lazy,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Keys {
    None,
    #[default]
    Rules,
    All,
}

impl std::str::FromStr for Mode {
    type Err = &'static str;
    fn from_str(v: &str) -> Result<Self, Self::Err> {
        match v {
            "off" => Ok(Self::Off),
            "on" => Ok(Self::On),
            "lazy" => Ok(Self::Lazy),
            _ => Err("expected off, on or lazy"),
        }
    }
}

impl std::str::FromStr for Keys {
    type Err = &'static str;
    fn from_str(v: &str) -> Result<Self, Self::Err> {
        match v {
            "none" => Ok(Self::None),
            "rules" => Ok(Self::Rules),
            "all" => Ok(Self::All),
            _ => Err("expected none, rules or all"),
        }
    }
}

impl crate::State {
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

pub struct RoutedKey {
    pub window: u32,
    pub time: u32,
    pub key: u8,
    pub mods: u16,
    pub down: bool,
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
                mods: combo.modifiers as u16,
                down,
            });
            self.trace
                .push(crate::trace::Event::Number("pass", s.id.into()));
        }
    }
}

/// X focus and seat input travel over independent sockets. Hold early keys
/// until Xwayland has processed the focus request for the entered surface.
#[derive(Default)]
pub struct FocusDelivery {
    pub window: Option<u32>,
    keys: Vec<SeatKey>,
}

struct SeatKey {
    serial: u32,
    time: u32,
    key: u32,
    down: bool,
    mods: [u32; 4],
}

impl FocusDelivery {
    pub fn reserve(&mut self) {
        self.keys.reserve(16);
    }

    pub fn change(&mut self, window: Option<u32>) {
        self.window = window;
        self.keys.clear();
    }

    pub fn hold(&mut self, serial: u32, time: u32, key: u32, down: bool, mods: [u32; 4]) -> bool {
        if self.window.is_none() {
            return false;
        }

        self.keys.push(SeatKey {
            serial,
            time,
            key,
            down,
            mods,
        });

        true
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

        self.x.focus.window = None;

        if self.x.focus.keys.is_empty() {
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

        self.x.focus.keys.clear();
    }
}
