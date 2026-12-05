use crate::providers::{Indicator, Status};
use panel_media::{Media, Playback};
use panel_system::{System, brightness::Brightness};
use std::{
    io,
    os::fd::{AsFd, AsRawFd},
    time::Instant,
};

use stilra_raster::IconKind::*;

use stilra_panel_protocol::panel::wm_panel_v1::WmPanelV1;
use stilra_sys::event::{Poll, Timer};

mod actions;

const SYSTEM: u64 = 1 << 32;
const MEDIA: u64 = 2 << 32;
const EXPIRY: u64 = 3 << 32;

/// Color settings last reported by wm. Absent values mean the protocol lacks the control.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Color {
    pub brightness: Option<u8>,
    pub night_light: Option<bool>,
    pub scheduled: bool,
}

/// Service sockets own their snapshots and disappear from epoll on close.
pub struct Services {
    pub system: System,
    pub(crate) media: Media,
    pub(crate) color: Color,
    expiry: Timer,
    deadline: Option<Instant>,
    system_changes: Vec<panel_system::Change>,
}

impl Services {
    pub fn command(
        &mut self,
        poll: &Poll,
        panel: Option<&WmPanelV1>,
        command: crate::drawer::Command,
    ) -> io::Result<bool> {
        use crate::{details::LevelTarget, drawer::Command, popup::Control};
        use panel_media::AudioCommand;

        let command = match command {
            Command::Session(action) => {
                use wayland_client::Proxy;

                if let Some(panel) = panel.filter(|panel| panel.version() >= 6) {
                    panel.run_session_action(action);
                }

                return Ok(false);
            }
            Command::AdjustSlider(control, key) => {
                let Some(level) = self.slider_level(control) else {
                    return Ok(false);
                };

                Command::Level(control, key.percent(level))
            }
            command => command,
        };

        if self.output_command(panel, &command) {
            // The Wayland event will refresh the displayed value.
            return Ok(false);
        }

        match command {
            Command::Choose(action) => {
                use crate::details::Action;

                match action {
                    Action::Output(name) => {
                        self.media.audio_command(AudioCommand::Default(&name))?
                    }
                    Action::Input(name) => self
                        .media
                        .audio_command(AudioCommand::DefaultSource(&name))?,
                    Action::Discovery(start) => self.system.bluetooth_discovery(start)?,
                    Action::Bluetooth(path, action) => {
                        self.system.bluetooth_device(&path, action)?
                    }
                    Action::Network(path) => self.system.connect(&path)?,
                    Action::Vpn(path) => self.system.toggle_vpn(&path)?,
                    Action::Dismiss(id) => self.media.dismiss(id)?,
                    Action::Notify(id, key) => self.media.invoke(id, &key)?,
                    Action::ClearAll => self.clear_notifications()?,
                    Action::Reply(_) | Action::Secure(_) => {}
                }
            }
            Command::Reply(id, text) => self.media.reply(id, &text)?,
            Command::Connect(path, password) => self.system.connect_secured(&path, &password)?,
            Command::Pairing(serial, answer) => {
                self.system.answer_pairing(serial, answer.as_deref())?
            }
            Command::Activate(Control::Wifi) => self.system.toggle_wifi()?,
            Command::Activate(Control::Ethernet) => self.system.toggle_ethernet()?,
            Command::Activate(Control::Dnd) => {
                self.media.set_dnd(!self.media.notifications().dnd())
            }
            Command::Activate(Control::Bluetooth) => self.system.toggle_bluetooth()?,
            Command::Activate(Control::Vpn) => self.secondary(Control::Vpn)?,
            Command::Activate(Control::Volume) => {
                if let Some(sink) = self.media.audio().default_sink() {
                    self.media.audio_command(AudioCommand::Mute(!sink.muted))?;
                }
            }
            Command::Level(Control::Volume, level)
                if self.media.audio().default_sink().is_some() =>
            {
                self.media.audio_command(AudioCommand::Volume(
                    (u32::from(level) * 65536).div_ceil(100),
                ))?
            }

            Command::Level(Control::Brightness, level) => self.system.set_brightness(level)?,
            Command::Secondary(control) => self.secondary(control)?,
            Command::Transport(button) => self.media.transport(button)?,
            Command::Step(control, direction) => self.step(control, direction)?,
            Command::CardLevel(target, level) => {
                let volume = (u32::from(level) * 65536).div_ceil(100);

                self.media.audio_command(match target {
                    LevelTarget::Stream(index) => AudioCommand::StreamVolume { index, volume },
                    LevelTarget::Input(index) => AudioCommand::SourceVolume { index, volume },
                })?
            }
            Command::CardMute(target, mute) => self.media.audio_command(match target {
                LevelTarget::Stream(index) => AudioCommand::StreamMute { index, mute },
                LevelTarget::Input(index) => AudioCommand::SourceMute { index, mute },
            })?,
            _ => {}
        }

        self.watch_system(poll)?;

        self.watch_media(poll)?;

        Ok(true)
    }

    pub fn new(poll: &Poll) -> io::Result<Self> {
        let services = Self {
            system: System::new().or_else(|_| {
                System::with_bus(None, std::path::Path::new("/sys/class/backlight"))
            })?,
            media: Media::new(),
            color: Color::default(),
            expiry: Timer::new()?,
            deadline: None,
            system_changes: Vec::with_capacity(4),
        };

        poll.watch(services.expiry.as_fd(), EXPIRY)?;
        services.watch_system(poll)?;
        services.watch_media(poll)?;

        Ok(services)
    }

    fn watch_system(&self, poll: &Poll) -> io::Result<()> {
        for interest in self.system.fds() {
            poll.watch_service(
                interest.fd,
                SYSTEM | interest.fd.as_raw_fd() as u64,
                interest.readable,
                interest.writable,
                interest.priority,
            )?;
        }

        Ok(())
    }

    fn watch_media(&self, poll: &Poll) -> io::Result<()> {
        for interest in self.media.fds() {
            poll.watch_service(
                interest.fd,
                MEDIA | interest.fd.as_raw_fd() as u64,
                true,
                interest.writable_interest,
                false,
            )?;
        }

        Ok(())
    }

    pub fn dispatch(&mut self, poll: &Poll, token: u64) -> io::Result<bool> {
        let fd = token as i32;

        if token >> 32 == SYSTEM >> 32 {
            self.system_changes.clear();
            self.system.dispatch_into(fd, &mut self.system_changes);
            self.watch_system(poll)?;

            return Ok(!self.system_changes.is_empty());
        }

        let changed = if token == EXPIRY {
            self.expiry.consume()?;
            !self
                .media
                .expire(Instant::now())
                .unwrap_or_default()
                .is_empty()
        } else {
            !self.media.dispatch(fd).is_empty()
        };
        self.watch_media(poll)?;
        let deadline = self.media.notifications().deadline();

        if deadline != self.deadline {
            let delay = deadline.map_or(0, |time| {
                time.saturating_duration_since(Instant::now())
                    .as_nanos()
                    .max(1) as u64
            });
            self.expiry.set(delay)?;
            self.deadline = deadline;
        }

        Ok(changed)
    }
}

impl Status for Services {
    fn indicators(&self) -> [Option<Indicator>; 10] {
        let indicator = |icon, available| Indicator {
            icon,
            available,
            badge: None,
            percent: None,
        };

        let network = self.system.network();
        let notifications = self.media.notifications();
        let wifi = network
            .as_ref()
            .filter(|network| network.has_wifi_device)
            .map(|network| {
                let icon = network
                    .active_wifi()
                    .filter(|_| network.wifi_enabled)
                    .map_or(WifiOff, |point| Wifi(point.strength.min(100).div_ceil(34)));
                indicator(icon, network.wifi_enabled)
            });
        let ethernet = network
            .as_ref()
            .and_then(|network| network.ethernet_connected)
            .map(|connected| indicator(if connected { Ethernet } else { EthernetOff }, connected));
        let vpn = network.as_ref().and_then(|network| {
            let mut profiles = network.vpns().peekable();
            profiles.peek()?;
            Some(indicator(Vpn, profiles.any(|vpn| vpn.active.is_some())))
        });
        let audio = self.media.audio();
        let volume = audio
            .default_sink()
            .filter(|_| audio.available)
            .map(|sink| {
                let level = sink.volume.iter().copied().max().unwrap_or_default();

                let icon = if sink.muted || level == 0 {
                    VolumeMute
                } else if level < 32768 {
                    VolumeLow
                } else {
                    VolumeHigh
                };
                Indicator {
                    percent: Some((u64::from(level) * 100 / 65536).min(u64::from(u16::MAX)) as u16),
                    ..indicator(icon, !sink.muted)
                }
            });
        let bell = notifications.available().then(|| {
            let count = notifications
                .history()
                .iter()
                .filter(|item| item.open)
                .count() as u16;
            Indicator {
                icon: if notifications.dnd() {
                    DoNotDisturb
                } else {
                    Bell
                },
                available: true,
                badge: (count > 0).then_some(count),
                percent: None,
            }
        });

        [
            wifi,
            ethernet,
            vpn,
            self.system
                .bluetooth()
                .map(|adapter| indicator(Bluetooth, adapter.powered)),
            volume,
            match self.system.brightness(false) {
                Brightness::Percent(level) => Some(Indicator {
                    percent: Some(level.into()),
                    ..indicator(stilra_raster::IconKind::Brightness, true)
                }),
                _ => None,
            },
            bell,
            self.system.battery().map(|battery| {
                indicator(
                    Battery {
                        level: battery.percent.round().clamp(0., 100.) as u8,
                        charging: battery.charging,
                    },
                    true,
                )
            }),
            self.media.players().active().map(|player| {
                indicator(
                    if player.playback == Playback::Playing {
                        Pause
                    } else {
                        Play
                    },
                    true,
                )
            }),
            Some(indicator(ChevronRight, true)),
        ]
    }
}
