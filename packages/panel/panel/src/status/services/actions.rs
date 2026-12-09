//! Secondary rail actions: right click toggles and scroll steps.

use super::Services;
use crate::popup::Control;
use panel_media::{AudioCommand, VolumeRounding, volume_percent, volume_raw};
use panel_system::brightness::Brightness;
use std::io;
use stilra_panel_protocol::panel::wm_panel_v1::WmPanelV1;
use stilra_pulse::cue;
use wayland_client::Proxy;

/// The cue for a card mute, only for the default microphone and only when enabled.
/// Called for user toggles; hotplug and server changes never reach it.
pub(super) fn mic_cue(
    enabled: bool,
    default: Option<u32>,
    target: crate::details::LevelTarget,
    mute: bool,
) -> Option<cue::Cue> {
    use crate::details::LevelTarget;

    match target {
        LevelTarget::Input(index) if enabled && default == Some(index) => {
            Some(cue::Cue::microphone(mute))
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;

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
            Control::Microphone => {
                let source = self.media.audio().default_source()?;
                let volume = source.volume.iter().copied().max()?;

                Some(volume_percent(volume, VolumeRounding::Down).min(100) as u8)
            }
            Control::Brightness => match self.system.brightness(false) {
                Brightness::Percent(level) => Some(level),
                _ => self.output_brightness(),
            },
            _ => None,
        }
    }

    /// Sets the default input's volume.
    pub(super) fn set_microphone(&mut self, level: u8) -> io::Result<()> {
        match microphone_command(self.media.audio(), Some(level)) {
            Some(command) => self.media.audio_command(command),
            None => Ok(()),
        }
    }

    /// Mutes or unmutes the default input.
    pub(super) fn toggle_microphone(&mut self) -> io::Result<()> {
        match microphone_command(self.media.audio(), None) {
            Some(command) => self.media.audio_command(command),
            None => Ok(()),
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

    /// Plays the mute or unmute cue after a user toggle of the default microphone.
    pub(super) fn play_mic_cue(&self, target: crate::details::LevelTarget, mute: bool) {
        let default = self
            .media
            .audio()
            .default_source()
            .map(|source| source.index);

        if let Some(cue) = mic_cue(self.mic_cue, default, target, mute)
            && let Err(error) = cue::play(cue, &cue::Environment::current())
        {
            stilra_log::warn!("action", "microphone cue: {error}");
        }
    }

    /// Marks every history entry read.
    pub(super) fn clear_notifications(&mut self) -> io::Result<()> {
        let open: Vec<u32> = self
            .media
            .notifications()
            .history()
            .iter()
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
            Control::Microphone => {
                let Some(level) = self.slider_level(control) else {
                    return Ok(());
                };

                self.set_microphone((i32::from(level) + delta).clamp(0, 100) as u8)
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

/// What the microphone slider asks of the default input: set its volume to `level`
/// percent, or with `None` flip its mute. `None` result when there is no default input.
fn microphone_command(
    audio: &panel_media::Audio,
    level: Option<u8>,
) -> Option<AudioCommand<'static>> {
    let source = audio.default_source()?;

    Some(match level {
        Some(level) => AudioCommand::SourceVolume {
            index: source.index,
            volume: volume_raw(u16::from(level), VolumeRounding::Up),
        },
        None => AudioCommand::SourceMute {
            index: source.index,
            mute: !source.muted,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(muted: bool) -> panel_media::Audio {
        let source = |index, name: &str| panel_media::Endpoint {
            index,
            name: name.into(),
            label: name.into(),
            muted,
            volume: vec![65536],
            icon: None,
        };

        panel_media::Audio {
            inputs: vec![source(7, "rode"), source(9, "usb")],
            default_input_name: Some("usb".into()),
            ..Default::default()
        }
    }

    #[test]
    fn microphone_slider_sets_the_default_source_volume() {
        let command = microphone_command(&audio(false), Some(50));

        let wanted = volume_raw(50, VolumeRounding::Up);

        assert!(matches!(
            command,
            Some(AudioCommand::SourceVolume { index: 9, volume }) if volume == wanted
        ));
    }

    #[test]
    fn microphone_icon_flips_the_default_source_mute() {
        assert!(matches!(
            microphone_command(&audio(false), None),
            Some(AudioCommand::SourceMute {
                index: 9,
                mute: true
            })
        ));
        assert!(matches!(
            microphone_command(&audio(true), None),
            Some(AudioCommand::SourceMute {
                index: 9,
                mute: false
            })
        ));
    }

    #[test]
    fn without_a_default_input_the_slider_does_nothing() {
        assert!(microphone_command(&panel_media::Audio::default(), Some(10)).is_none());
    }
}
