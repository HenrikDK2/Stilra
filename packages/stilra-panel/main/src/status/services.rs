use crate::dashboard::drawer::Command;
use panel_media::Media;
use panel_system::System;
use std::{io, os::fd::AsRawFd};

use stilra_wlclient::panel_protocol::panel::wm_panel_v1::WmPanelV1;

mod actions;
mod status;

impl crate::State {
    pub(crate) fn apply_commands(&mut self, services: &mut Services) {
        self.apply_tray_commands(services);
        let mut changed = false;

        for (_, screen) in self.screens.iter_mut() {
            let mut focused_player = false;

            for command in screen.commands.drain(..) {
                if matches!(command, Command::FocusPlayer) {
                    if let Some(player) = services.media.players().active() {
                        focused_player |= self.desktop.focus_player(player.app_id(), &player.title);
                    }

                    continue;
                }

                let operation = command.operation();

                match services.command(self.panel.as_ref(), command) {
                    Ok(update) => changed |= update,
                    Err(error) => stilra_log::warn!(
                        "action",
                        operation = operation,
                        errno = error.raw_os_error(),
                        "panel control failed: {error}"
                    ),
                }
            }

            if focused_player {
                screen.close_drawer();
            }
        }

        if changed {
            self.update_status(services);
        }
    }
}

const SYSTEM: u32 = 0;
const MEDIA: u32 = 1;
const TRAY: u32 = 3;

pub(crate) use panel_dashboard::Color;

/// Service sockets own their snapshots and disappear from epoll on close.
pub struct Services {
    pub system: System,
    pub(crate) media: Media,
    pub(crate) tray: Option<stilra_tray::Tray>,
    pub(crate) color: Color,
    pub(crate) pending_brightness: actions::BrightnessRequests,
    /// Play a cue when the default microphone is toggled from the panel.
    mic_cue: bool,
    system_changes: Vec<panel_system::Change>,
}

impl Services {
    #[inline]
    pub(crate) fn view(&self) -> panel_dashboard::ServiceView<'_> {
        panel_dashboard::ServiceView {
            system: &self.system,
            media: &self.media,
            color: self.color,
            output_brightness: self.output_brightness(),
            vpn_glyph: self.vpn_glyph(),
        }
    }

    pub(crate) fn isolated_bench() -> io::Result<Self> {
        Ok(Self {
            system: System::with_bus(None, std::path::Path::new("/dev/null"))?,
            media: Media::connect(None, None),
            tray: None,
            color: Default::default(),
            mic_cue: false,
            system_changes: Vec::new(),
            pending_brightness: Default::default(),
        })
    }

    pub(crate) fn set_mic_cue(&mut self, enabled: bool) {
        self.mic_cue = enabled;
    }

    pub(crate) fn set_tray(&mut self, enabled: bool) {
        self.tray = enabled
            .then(stilra_tray::Tray::connect)
            .and_then(|result| match result {
                Ok(tray) => Some(tray),
                Err(error) => {
                    stilra_log::warn!("action", "cannot connect tray: {error}");
                    None
                }
            });
    }

    pub fn command(
        &mut self,
        panel: Option<&WmPanelV1>,
        command: crate::dashboard::drawer::Command,
    ) -> io::Result<bool> {
        use crate::{
            dashboard::details::LevelTarget, dashboard::drawer::Command, dashboard::popup::Control,
        };
        use panel_media::{AudioCommand, volume_raw};
        let _stall = stilra_log::StallGuard::start("panel-dbus", "command", 100);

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
                use crate::dashboard::details::Action;

                match action {
                    Action::Output(name) => {
                        self.media.audio_command(AudioCommand::Default(&name))?
                    }
                    Action::Input(name) => self
                        .media
                        .audio_command(AudioCommand::DefaultSource(&name))?,
                    // Leaving the section always stops; without Bluetooth nothing runs.
                    Action::Discovery(false) if self.system.bluetooth().is_none() => {}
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
                self.media
                    .audio_command(AudioCommand::Volume(volume_raw(u16::from(level))))?
            }

            Command::Activate(Control::Microphone) => self.toggle_microphone()?,
            Command::Level(Control::Microphone, level) => self.set_microphone(level)?,
            Command::Level(Control::Brightness, level) => self.system.set_brightness(level)?,
            Command::Secondary(control) => self.secondary(control)?,
            Command::Transport(button) => self.media.transport(button)?,
            Command::Step(control, direction) => self.step(control, direction)?,
            Command::CardLevel(target, level) => {
                let volume = volume_raw(u16::from(level));

                match target {
                    LevelTarget::App(id) => self.media.set_app(id, Some(volume), None)?,
                    LevelTarget::Input(index) => self
                        .media
                        .audio_command(AudioCommand::SourceVolume { index, volume })?,
                    LevelTarget::Output => {
                        self.media.audio_command(AudioCommand::Volume(volume))?
                    }
                }
            }
            Command::CardMute(target, mute) => match target {
                LevelTarget::App(id) => self.media.set_app(id, None, Some(mute))?,
                LevelTarget::Input(index) => self.media.mute_source(index, mute, self.mic_cue)?,
                LevelTarget::Output => self.media.audio_command(AudioCommand::Mute(mute))?,
            },
            _ => {}
        }

        Ok(true)
    }

    pub fn new() -> io::Result<Self> {
        Ok(Self {
            system: System::new().or_else(|error| {
                stilra_log::warn!("action", "system bus unavailable: {error}");
                System::with_bus(None, std::path::Path::new("/sys/class/backlight"))
            })?,
            media: Media::new(),
            tray: None,
            color: Color::default(),
            pending_brightness: Default::default(),
            mic_cue: true,
            system_changes: Vec::with_capacity(4),
        })
    }

    /// Through the normal daemon, so Do Not Disturb and history apply.
    pub(crate) fn notify_zerotier(&mut self, summary: &str) {
        self.notify(summary, "dialog-error");
    }

    pub(crate) fn notify_network(&mut self, now: u64) {
        use panel_system::NetworkAlert;
        while let Some(alert) = self.system.take_network_alert(now) {
            let (summary, icon) = match alert {
                NetworkAlert::VpnConnected => ("VPN connected", "network-vpn"),
                NetworkAlert::VpnDisconnected => {
                    ("VPN disconnected unexpectedly", "network-vpn-disconnected")
                }
                NetworkAlert::VpnFailed => ("VPN connection failed", "network-vpn-disconnected"),
                NetworkAlert::InternetDisconnected => {
                    ("Internet connection lost", "network-offline")
                }
                NetworkAlert::InternetFailed => ("Internet connection failed", "network-offline"),
            };

            self.notify(summary, icon);
        }
    }

    fn notify(&mut self, summary: &str, icon: &str) {
        if let Err(error) = self.media.notify(summary, icon) {
            stilra_log::warn!("action", "cannot deliver panel notification: {error}");
        }
    }

    fn dispatch(&mut self, token: u32) -> io::Result<bool> {
        if token == TRAY {
            let Some(tray) = &mut self.tray else {
                return Ok(false);
            };

            return match tray.dispatch() {
                Ok(changed) => Ok(changed),
                Err(error) => {
                    stilra_log::warn!("action", "tray disconnected: {error}");
                    self.tray = None;
                    Ok(true)
                }
            };
        }

        if token & 3 == SYSTEM {
            let fd = self
                .system
                .fds()
                .find(|source| source.key << 2 == token)
                .map(|source| source.fd.as_raw_fd());

            if let Some(fd) = fd {
                self.system_changes.clear();
                self.system.dispatch_into(fd, &mut self.system_changes);
                if let Some(error) = self.system.take_error() {
                    stilra_log::warn!("action", "panel service: {error}");
                    self.notify("System control failed", "dialog-error");
                }

                if self.system_changes.contains(&panel_system::Change::Network) {
                    self.notify_network(stilra_wlclient::monotonic_ns());
                }
                return Ok(!self.system_changes.is_empty());
            }

            return Ok(false);
        }

        let fd = self
            .media
            .fds()
            .find(|source| (source.key << 2) | MEDIA == token)
            .map(|source| source.fd.as_raw_fd());

        Ok(fd.is_some_and(|fd| {
            let changes = self.media.dispatch(fd);
            for change in &changes {
                if let panel_media::Change::MicrophoneMute(muted) = change {
                    self.play_mic_cue(*muted);
                }
            }

            !changes.is_empty()
        }))
    }
}

mod events;
pub use events::ServiceEvents;
#[cfg(test)]
mod connection_tests;
