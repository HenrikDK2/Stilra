use super::{CONTROLS, View, slot_of};
use crate::popup::Control;
use crate::providers::Indicator;
use std::ops::Range;

/// Slots of the slider rows, the toggle grid and the rest, in `CONTROLS` order.
pub const SLIDERS: Range<usize> = 0..2;
pub const TOGGLES: Range<usize> = 2..8;
pub const MEDIA: usize = 8;

/// Which drawer tiles currently exist. A slot index stays the tile's identity
/// (values, dirty bits, hover); hidden slots take no layout space.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tiles {
    shown: [bool; CONTROLS.len()],
}

impl Tiles {
    pub fn all() -> Self {
        Self {
            shown: [true; CONTROLS.len()],
        }
    }

    /// Tiles whose device or service reports state.
    pub fn from_services(
        services: &crate::services::Services,
        indicators: &[Option<Indicator>],
    ) -> Self {
        let reported = |wanted: Control| {
            indicators
                .iter()
                .flatten()
                .any(|item| Control::from_icon(item.icon) == Some(wanted))
        };

        Self {
            shown: std::array::from_fn(|slot| match CONTROLS[slot] {
                Control::NightLight => services.color.night_light.is_some(),
                Control::Brightness => {
                    super::indicator(services, indicators, Control::Brightness).is_some()
                }
                Control::Dnd | Control::Notifications => reported(Control::Notifications),
                Control::Volume => {
                    reported(Control::Volume) || !services.media.audio().inputs.is_empty()
                }
                control => reported(control),
            }),
        }
    }

    pub fn shown(&self, slot: usize) -> bool {
        self.shown[slot]
    }

    /// Visible slots in order.
    pub fn slots(&self) -> impl Iterator<Item = usize> + '_ {
        (0..CONTROLS.len()).filter(|&slot| self.shown[slot])
    }
}

impl crate::Screen {
    pub fn drawer_tiles(&self) -> Tiles {
        match self.drawer {
            Some(View::Section(control)) => {
                let mut shown = [false; CONTROLS.len()];

                if let Some(slot) = slot_of(control) {
                    shown[slot] = self.tiles.shown(slot);
                }

                Tiles { shown }
            }
            _ => self.tiles,
        }
    }

    /// Applies a tile set after hardware or services changed, repainting the
    /// whole drawer because remaining tiles move.
    pub fn set_tiles(&mut self, tiles: Tiles) {
        if self.tiles == tiles {
            return;
        }

        self.tiles = tiles;

        match self.drawer {
            Some(View::Dashboard) => {}
            Some(View::Section(control)) => {
                if slot_of(control).is_some_and(|slot| !tiles.shown(slot)) {
                    self.close_drawer();
                }

                return;
            }
            None => return,
        }

        self.dirty[0] = true;
        self.drawer_click = None;
        self.drawer_pointer = Default::default();

        if self
            .drawer_focus
            .current()
            .is_some_and(|slot| !tiles.shown(slot))
        {
            self.drawer_focus.set(None);
        }

        let detail_slot = match self.detail {
            Some(crate::popup::Detail::Status(control)) => {
                CONTROLS.iter().position(|item| *item == control)
            }
            _ => None,
        };

        if detail_slot.is_some_and(|slot| !tiles.shown(slot)) {
            self.detail = None;
        }
    }
}
