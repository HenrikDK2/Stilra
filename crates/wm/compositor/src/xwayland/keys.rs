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
        if self.xkeys != Keys::All {
            return;
        }
        for k in &self.keyboards {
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
        if self.xkeys != Keys::Rules || combo.key > 247 {
            return;
        }
        let idx = combo.key as usize / 64;
        let bit = 1u64 << (combo.key % 64);
        let focused_owner = self
            .surfaces
            .iter()
            .find(|s| {
                Some(&s.obj) == self.focused.as_ref()
                    && s.xwindow.is_some()
                    && (!exclusive || s.pass_combos.binary_search(&combo).is_ok())
            })
            .map(|s| s.xowner);
        for i in 0..self.surfaces.len() {
            let (previous, rest) = self.surfaces.split_at_mut(i);
            let s = &mut rest[0];
            let Some(window) = s.xwindow else { continue };
            if down {
                if !s.mapped
                    || Some(&s.obj) == self.focused.as_ref()
                    || s.pass_combos.binary_search(&combo).is_err()
                {
                    continue;
                }
                if focused_owner == Some(s.xowner)
                    || previous.iter().any(|p| {
                        p.xwindow.is_some() && p.xowner == s.xowner && p.xpressed[idx] & bit != 0
                    })
                    || s.xpressed[idx] & bit != 0
                {
                    continue;
                }
                s.xpressed[idx] |= bit;
            } else {
                if s.xpressed[idx] & bit == 0 {
                    continue;
                }
                s.xpressed[idx] &= !bit;
            }
            self.xevents.push(RoutedKey {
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
