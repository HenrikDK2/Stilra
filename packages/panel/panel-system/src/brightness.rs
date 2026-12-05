use crate::{System, unavailable};
use std::{io, path::Path};
use stilra_backlight::Backlight;
use stilra_login::SessionControl;

pub(super) fn discover(root: &Path) -> Option<Backlight> {
    Backlight::builder().directory_order().discover(root)
}

/// Brightness state shown for one output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brightness {
    /// No backlight or no logind session yet.
    Unavailable,
    /// This system service controls hardware backlights only.
    Unsupported,
    Percent(u8),
}

impl System {
    /// Whether a usable hardware backlight was found, independent of logind.
    pub fn has_backlight(&self) -> bool {
        self.backlight.is_some()
    }

    pub fn brightness(&self, external: bool) -> Brightness {
        if external {
            return Brightness::Unsupported;
        }

        match (
            &self.backlight,
            self.session
                .as_ref()
                .is_some_and(SessionControl::has_session),
        ) {
            (Some(light), true) => Brightness::Percent(light.percent_ceil()),
            _ => Brightness::Unavailable,
        }
    }

    pub fn refresh_brightness(&mut self) -> io::Result<()> {
        self.backlight.as_mut().ok_or_else(unavailable)?.refresh()
    }

    pub fn set_brightness(&mut self, percent: u8) -> io::Result<()> {
        let light = self.backlight.as_ref().ok_or_else(unavailable)?;
        let raw = light.raw_for_percent(percent);
        let session = self.session.as_mut().ok_or_else(unavailable)?;

        session.set_brightness(
            self.bus.as_mut().ok_or_else(unavailable)?,
            light.name(),
            raw,
        )
    }
}
