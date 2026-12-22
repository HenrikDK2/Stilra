use super::{CONTROLS, Command, SLIDERS};
use crate::dashboard::details::Kind;

/// Keyboard adjustments shared by dashboard and card sliders.
#[derive(Clone, Copy)]
pub enum SliderKey {
    Step(i16),
    Minimum,
    Maximum,
}

impl SliderKey {
    pub fn percent(self, current: u8) -> u8 {
        match self {
            Self::Step(delta) => (i16::from(current) + delta).clamp(0, 100) as u8,
            Self::Minimum => 0,
            Self::Maximum => 100,
        }
    }
}

impl crate::Screen {
    pub fn adjust_slider(&mut self, key: SliderKey) -> bool {
        if self.drawer.is_none() {
            return false;
        }

        if self.detail.is_some() {
            if self.options.focus == crate::dashboard::details::CardFocus::Row
                && let Some(row) = self.options.rows.get(self.options.selected)
                && let Kind::Level(target, current, _) = row.kind
            {
                self.commands
                    .push(Command::CardLevel(target, key.percent(current)));
                return true;
            }

            return false;
        }

        if self.media_key(key) {
            return true;
        }

        let Some(slot) = self
            .drawer_input
            .focus
            .current()
            .filter(|slot| SLIDERS.contains(slot))
        else {
            return false;
        };

        self.commands
            .push(Command::AdjustSlider(CONTROLS[slot], key));

        true
    }
}
