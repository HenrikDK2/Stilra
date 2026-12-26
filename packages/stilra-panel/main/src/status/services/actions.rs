//! Secondary rail actions: right click toggles and scroll steps.

use super::Services;
use crate::dashboard::popup::Control;
use panel_media::{AudioCommand, volume_raw};
use panel_system::brightness::Brightness;
use std::io;
use stilra_pulse::cue;
use stilra_wlclient::panel_protocol::panel::wm_panel_v1::WmPanelV1;
use wayland_client::Proxy;

/// Level change of one scroll notch, in percent.
const STEP: i32 = crate::dashboard::drawer::STEP_PERCENT as i32;

impl Services {
    pub(super) fn slider_level(&self, control: Control) -> Option<u8> {
        match control {
            Control::Volume => {
                let sink = self.media.audio().default_sink()?;

                Some(sink.percent().min(100) as u8)
            }
            Control::Microphone => {
                let source = self.media.audio().default_source()?;

                Some(source.percent().min(100) as u8)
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
        let Some(source) = self.media.audio().default_source() else {
            return Ok(());
        };
        self.media.audio_command(AudioCommand::SourceVolume {
            index: source.index,
            volume: volume_raw(u16::from(level)),
        })
    }

    /// Mutes or unmutes the default input.
    pub(super) fn toggle_microphone(&mut self) -> io::Result<()> {
        let Some(source) = self.media.audio().default_source() else {
            return Ok(());
        };
        self.media
            .mute_source(source.index, !source.muted, self.mic_cue)
    }

    /// Software brightness is only for outputs without a hardware backlight.
    pub(crate) fn output_brightness(&self) -> Option<u8> {
        self.color
            .brightness
            .filter(|_| !self.system.has_backlight())
    }

    pub(super) fn output_command(
        &mut self,
        panel: Option<&WmPanelV1>,
        command: &crate::dashboard::drawer::Command,
    ) -> bool {
        use crate::dashboard::drawer::Command;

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
                self.pending_brightness.request(level.clamp(10, 100));
                panel.set_brightness(u32::from(level.clamp(10, 100)));
            }
            Command::Step(Control::Brightness, direction) if !self.system.has_backlight() => {
                if let Some(level) = self.output_brightness() {
                    let previous = self.pending_brightness.current(level);
                    let percent = self.pending_brightness.step(level, direction);
                    if percent != previous {
                        panel.set_brightness(u32::from(percent));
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

    /// Play only after the server readback confirms a user toggle.
    pub(super) fn play_mic_cue(&self, muted: bool) {
        if self.mic_cue
            && let Err(error) = cue::play(cue::Cue::microphone(muted), &cue::Environment::current())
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
                let Some(sink) = self.media.audio().default_sink() else {
                    return Ok(());
                };

                let percent = (i32::from(sink.percent()) + delta).clamp(0, 100);

                self.media
                    .audio_command(AudioCommand::Volume(volume_raw(percent as u16)))
            }
            Control::Microphone => {
                let Some(level) = self.slider_level(control) else {
                    return Ok(());
                };

                self.set_microphone((i32::from(level) + delta).clamp(0, 100) as u8)
            }
            Control::Brightness => {
                if !matches!(self.system.brightness(false), Brightness::Percent(_)) {
                    return Ok(());
                }

                self.system.step_brightness(delta as i16)
            }
            _ => Ok(()),
        }
    }
}

/// Distinct levels in request order. The compositor may coalesce intermediate values.
#[derive(Default)]
pub(crate) struct BrightnessRequests(Vec<u8>);

impl BrightnessRequests {
    fn current(&self, reported: u8) -> u8 {
        self.0.last().copied().unwrap_or(reported)
    }

    fn request(&mut self, level: u8) {
        self.0.retain(|pending| *pending != level);
        self.0.push(level);
    }

    fn step(&mut self, reported: u8, direction: i8) -> u8 {
        let previous = self.current(reported);
        let target = (i32::from(previous) + STEP * i32::from(direction)).clamp(10, 100) as u8;
        if target != previous {
            self.request(target);
        }
        target
    }

    pub(crate) fn report(&mut self, reported: Option<u8>) {
        if let Some(at) = self.0.iter().position(|level| Some(*level) == reported) {
            self.0.drain(..=at);
        } else {
            // External change or an output without brightness control.
            self.0.clear();
        }
    }
}

#[test]
fn software_steps_accumulate_before_feedback() {
    let mut pending = BrightnessRequests::default();
    assert_eq!(pending.step(50, 1), 55);
    assert_eq!(pending.step(50, 1), 60);
    pending.report(Some(55));
    assert_eq!(pending.step(55, 1), 65);
    pending.report(Some(65));
    assert!(pending.0.is_empty());
    assert_eq!(pending.step(65, -1), 60);
    pending.report(Some(40));
    assert_eq!(pending.step(40, 1), 45);
}
