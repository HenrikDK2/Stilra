//! The mode the config sets for a monitor: `output NAME { mode = 2560x1440@144 }`.
use super::{Options, Result, hz, select, valid_mode};
use stilra_display::Capabilities;
use stilra_sys_display::drm::Mode;
use wm_settings::config::{self, NamedOutput, monitor_settings};

#[cfg(test)]
mod tests;

/// Refresh rates the config rounds count as the same.
const SAME_MHZ: i32 = 510;

/// What the config asks of the monitor `description` on `connector`.
pub fn wanted(named: &[NamedOutput], connector: &str, description: &str) -> Option<config::Mode> {
    monitor_settings(named, connector, description).and_then(|settings| settings.mode)
}

/// The mode of the monitor that comes closest to `asked`: the same size, and the asked
/// refresh rate or else the highest.
pub fn matching(modes: &[Mode], asked: config::Mode) -> Option<Mode> {
    let mhz = |mode: &Mode| (hz(mode) * 1000.).round() as i32;
    let sized = modes.iter().filter(|mode| {
        valid_mode(mode)
            && (i32::from(mode.hdisplay), i32::from(mode.vdisplay)) == (asked.width, asked.height)
    });

    match asked.refresh_mhz {
        Some(refresh) => sized
            .filter(|mode| (mhz(mode) - refresh).abs() < SAME_MHZ)
            .min_by_key(|mode| (mhz(mode) - refresh).abs()),
        None => sized.max_by_key(|mode| mhz(mode)),
    }
    .copied()
}

impl Options {
    /// The mode for the monitor on `connector`: `--mode`, the config, else its own choice.
    pub fn mode_of(
        &self,
        connector: &str,
        caps: Option<&Capabilities>,
        modes: &[Mode],
    ) -> Result<Mode> {
        let description = caps.map(Capabilities::description).unwrap_or_default();
        let asked = wanted(&self.named, connector, &description).filter(|_| self.mode.is_none());

        if let Some(asked) = asked {
            if let Some(mode) = matching(modes, asked) {
                return Ok(mode);
            }

            stilra_log::warn!(
                "kms",
                output = connector,
                size = (asked.width, asked.height),
                refresh_mhz = asked.refresh_mhz,
                "the monitor has no such mode; using its own choice"
            );
        }

        select(modes, caps, self.mode.as_deref())
    }
}
