use crate::{System, unavailable};
use std::{io, path::Path};
use stilra_backlight::Backlight;
use stilra_login::SessionControl;

pub(super) fn discover(root: &Path) -> Option<Backlight> {
    Backlight::discover(root)
}

/// Use the shared coarse-device stepping policy while retaining an observed reading
/// until logind acknowledges the write. A rejected request must not move the cache.
fn stepped_level(light: &mut Backlight, percent: i16) -> io::Result<u32> {
    let raw = light.next_level(percent);
    light.refresh()?;

    Ok(raw)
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
            (Some(light), true) => Brightness::Percent(light.percent()),
            _ => Brightness::Unavailable,
        }
    }

    pub fn refresh_brightness(&mut self) -> io::Result<()> {
        let _stall = stilra_log::StallGuard::start("panel-backlight", "refresh", 100);
        self.backlight.as_mut().ok_or_else(unavailable)?.refresh()
    }

    pub fn set_brightness(&mut self, percent: u8) -> io::Result<()> {
        let light = self.backlight.as_mut().ok_or_else(unavailable)?;
        let raw = light.raw_for_percent(percent);
        self.submit_brightness(raw)
    }

    /// Advance hardware brightness by at least one raw level for a nonzero step.
    pub fn step_brightness(&mut self, percent: i16) -> io::Result<()> {
        let light = self.backlight.as_mut().ok_or_else(unavailable)?;
        let raw = match stepped_level(light, percent) {
            Ok(raw) => raw,
            Err(error) => {
                self.backlight = None;
                return Err(error);
            }
        };
        self.submit_brightness(raw)
    }

    fn submit_brightness(&mut self, raw: u32) -> io::Result<()> {
        let _stall = stilra_log::StallGuard::start("panel-backlight", "submit", 100);
        let light = self.backlight.as_mut().ok_or_else(unavailable)?;
        let session = self.session.as_mut().ok_or_else(unavailable)?;

        session.set_brightness(
            self.bus.as_mut().ok_or_else(unavailable)?,
            light.name(),
            raw,
        )?;
        light.submitted(raw);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
