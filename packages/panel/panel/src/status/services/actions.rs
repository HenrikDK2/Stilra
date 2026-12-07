//! Secondary rail actions: right click toggles and scroll steps.

use super::Services;
use crate::popup::Control;
use panel_media::{AudioCommand, VolumeRounding, volume_percent, volume_raw};
use panel_system::brightness::Brightness;
use std::io;
use stilra_panel_protocol::panel::wm_panel_v1::WmPanelV1;
use wayland_client::Proxy;

/// Level change of one scroll notch, in percent.
const STEP: i32 = 5;

impl Services {
    pub(super) fn slider_level(&self, control: Control) -> Option<u8> {
        match control {
            Control::Volume => {
                let sink = self.media.audio().default_sink()?;
                let volume = sink.volume.iter().copied().max()?;

                Some(volume_percent(volume, VolumeRounding::Down).min(100) as u8)
            }
            Control::Brightness => match self.system.brightness(false) {
                Brightness::Percent(level) => Some(level),
                _ => self.output_brightness(),
            },
            _ => None,
        }
    }

    /// Software brightness is only for outputs without a hardware backlight.
    pub(crate) fn output_brightness(&self) -> Option<u8> {
        self.color
            .brightness
            .filter(|_| !self.system.has_backlight())
    }

    pub(super) fn output_command(
        &self,
        panel: Option<&WmPanelV1>,
        command: &crate::drawer::Command,
    ) -> bool {
        use crate::drawer::Command;

        let Some(panel) = panel.filter(|panel| panel.version() >= 3) else {
            return false;
        };

        match *command {
            Command::Activate(Control::NightLight) => {
                if let Some(on) = self.color.night_light {
                    panel.set_night_light(u32::from(!on), 0);
                }
            }
            Command::Level(Control::Brightness, level) if self.output_brightness().is_some() => {
                panel.set_brightness(u32::from(level.clamp(10, 100)));
            }
            Command::Step(Control::Brightness, direction) if !self.system.has_backlight() => {
                if let Some(level) = self.output_brightness() {
                    let percent = (i32::from(level) + STEP * i32::from(direction)).clamp(10, 100);

                    if percent != i32::from(level) {
                        panel.set_brightness(percent as u32);
                    }
                }
            }
            _ => return false,
        }

        true
    }

    /// Right click on a rail icon: switch the service or mute.
    pub(super) fn secondary(&mut self, control: Control) -> io::Result<()> {
        match control {
            Control::Wifi => self.system.toggle_wifi(),
            Control::Bluetooth => self.system.toggle_bluetooth(),
            Control::Notifications => {
                self.media.set_dnd(!self.media.notifications().dnd());

                Ok(())
            }
            Control::Vpn => {
                // The active profile goes down; with none active the first comes up.
                let target = self.system.network().and_then(|network| {
                    let active = network.vpns().find(|vpn| vpn.active.is_some());

                    active
                        .or_else(|| network.vpns().next())
                        .map(|vpn| vpn.path.to_owned())
                });

                match target {
                    Some(path) => self.system.toggle_vpn(&path),
                    None => Ok(()),
                }
            }
            Control::Volume => {
                let muted = self.media.audio().default_sink().map(|sink| sink.muted);

                match muted {
                    Some(muted) => self.media.audio_command(AudioCommand::Mute(!muted)),
                    None => Ok(()),
                }
            }
            _ => Ok(()),
        }
    }

    /// Marks every open notification read.
    pub(super) fn clear_notifications(&mut self) -> io::Result<()> {
        let open: Vec<u32> = self
            .media
            .notifications()
            .history()
            .iter()
            .filter(|entry| entry.open)
            .map(|entry| entry.id)
            .collect();

        for id in open {
            self.media.dismiss(id)?;
        }

        Ok(())
    }

    /// Scroll over volume or brightness: one notch of `STEP` percent, clamped to 0..=100.
    pub(super) fn step(&mut self, control: Control, direction: i8) -> io::Result<()> {
        let delta = STEP * i32::from(direction);

        match control {
            Control::Volume => {
                let level = self
                    .media
                    .audio()
                    .default_sink()
                    .and_then(|sink| sink.volume.iter().copied().max());

                let Some(level) = level else {
                    return Ok(());
                };

                let percent =
                    (volume_percent(level, VolumeRounding::Down) as i32 + delta).clamp(0, 100);

                self.media.audio_command(AudioCommand::Volume(volume_raw(
                    percent as u16,
                    VolumeRounding::Down,
                )))
            }
            Control::Brightness => {
                let Brightness::Percent(level) = self.system.brightness(false) else {
                    return Ok(());
                };

                let percent = (i32::from(level) + delta).clamp(0, 100);

                self.system.set_brightness(percent as u8)
            }
            _ => Ok(()),
        }
    }
}
