use super::CONTROLS;
use crate::Control;
use crate::Indicator;
use std::ops::Range;

/// Slots of the slider rows, the toggle grid and the rest, in `CONTROLS` order.
pub const SLIDERS: Range<usize> = 0..3;
pub const TOGGLES: Range<usize> = 3..9;
pub const MEDIA: usize = 9;

/// Which drawer tiles currently exist. A slot index stays the tile's identity
/// (values, dirty bits, hover); hidden slots take no layout space.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tiles {
    pub media: super::media::Media,
    pub shown: [bool; CONTROLS.len()],
}

impl Tiles {
    #[inline]
    pub fn all() -> Self {
        Self {
            media: Default::default(),
            shown: [true; CONTROLS.len()],
        }
    }

    /// Tiles whose device or service reports state.
    pub fn from_services(
        services: crate::ServiceView<'_>,
        indicators: &[Option<Indicator>],
    ) -> Self {
        let reported = |wanted: Control| {
            indicators
                .iter()
                .flatten()
                .any(|item| Control::from_icon(item.icon) == Some(wanted))
        };

        Self {
            media: services
                .media
                .players()
                .active()
                .map(super::media::Media::from_player)
                .unwrap_or_default(),
            shown: std::array::from_fn(|slot| match CONTROLS[slot] {
                Control::NightLight => services.color.night_light.is_some(),
                Control::Brightness => {
                    super::indicator(services, indicators, Control::Brightness).is_some()
                }
                Control::Dnd | Control::Notifications => reported(Control::Notifications),
                Control::Volume => {
                    reported(Control::Volume) || !services.media.audio().inputs.is_empty()
                }
                Control::Microphone => services.media.audio().default_source().is_some(),
                control => reported(control),
            }),
        }
    }

    #[inline]
    pub fn shown(&self, slot: usize) -> bool {
        self.shown[slot]
    }

    /// Visible slots in order.
    pub fn slots(&self) -> impl Iterator<Item = usize> + '_ {
        (0..CONTROLS.len()).filter(|&slot| self.shown[slot])
    }
}

/// What a dashboard row showed when it was last painted.
#[derive(Default)]
pub struct Value {
    pub indicator: Option<crate::Indicator>,
    pub subtitle: String,
    pub active: bool,
}
