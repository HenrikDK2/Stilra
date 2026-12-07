use crate::Content;
use crate::drawer::Command;
use panel_media::Media;
use panel_system::System;
use std::{
    cell::RefCell,
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd},
    time::Instant,
};

use stilra_app::{EventService, Interest};
use stilra_panel_protocol::panel::wm_panel_v1::WmPanelV1;
use stilra_sys::event::Timer;

#[path = "services/actions.rs"]
mod actions;
#[path = "services/status.rs"]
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
            services.toast_dirty = true;
            self.update_status(services);
        }
    }
}

const SYSTEM: u32 = 0;
const MEDIA: u32 = 1;
const EXPIRY: u32 = 2;
const TRAY: u32 = 3;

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
    pub(crate) tray: Option<stilra_tray::Tray>,
    pub(crate) color: Color,
    expiry: Timer,
    deadline: Option<Instant>,
    pub(crate) toast_dirty: bool,
    system_changes: Vec<panel_system::Change>,
}

impl Services {
    pub(crate) fn set_tray(&mut self, enabled: bool) {
        self.tray = enabled
            .then(stilra_tray::Tray::connect)
            .and_then(Result::ok);
    }

    pub fn command(
        &mut self,
        panel: Option<&WmPanelV1>,
        command: crate::drawer::Command,
    ) -> io::Result<bool> {
        use crate::{details::LevelTarget, drawer::Command, popup::Control};
        use panel_media::{AudioCommand, VolumeRounding, volume_raw};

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
                self.media.audio_command(AudioCommand::Volume(volume_raw(
                    u16::from(level),
                    VolumeRounding::Up,
                )))?
            }

            Command::Level(Control::Brightness, level) => self.system.set_brightness(level)?,
            Command::Secondary(control) => self.secondary(control)?,
            Command::Transport(button) => self.media.transport(button)?,
            Command::Step(control, direction) => self.step(control, direction)?,
            Command::CardLevel(target, level) => {
                let volume = volume_raw(u16::from(level), VolumeRounding::Up);

                self.media.audio_command(match target {
                    LevelTarget::Stream(index) => AudioCommand::StreamVolume { index, volume },
                    LevelTarget::Input(index) => AudioCommand::SourceVolume { index, volume },
                    LevelTarget::Output => AudioCommand::Volume(volume),
                })?
            }
            Command::CardMute(target, mute) => self.media.audio_command(match target {
                LevelTarget::Stream(index) => AudioCommand::StreamMute { index, mute },
                LevelTarget::Input(index) => AudioCommand::SourceMute { index, mute },
                LevelTarget::Output => AudioCommand::Mute(mute),
            })?,
            _ => {}
        }

        Ok(true)
    }

    pub fn new() -> io::Result<Self> {
        Ok(Self {
            system: System::new().or_else(|_| {
                System::with_bus(None, std::path::Path::new("/sys/class/backlight"))
            })?,
            media: Media::new(),
            tray: None,
            color: Color::default(),
            expiry: Timer::new()?,
            deadline: None,
            toast_dirty: false,
            system_changes: Vec::with_capacity(4),
        })
    }

    fn dispatch(&mut self, token: u32) -> io::Result<bool> {
        if token == TRAY {
            let Some(tray) = &mut self.tray else {
                return Ok(false);
            };

            return match tray.dispatch() {
                Ok(changed) => Ok(changed),
                Err(_) => {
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
                return Ok(!self.system_changes.is_empty());
            }

            return Ok(false);
        }

        let changes = if token == EXPIRY {
            self.expiry.consume()?;
            self.media.expire(Instant::now()).unwrap_or_default()
        } else {
            let fd = self
                .media
                .fds()
                .find(|source| (source.key << 2) | MEDIA == token)
                .map(|source| source.fd.as_raw_fd());
            fd.map_or_else(Vec::new, |fd| self.media.dispatch(fd))
        };
        self.toast_dirty |= changes.contains(&panel_media::Change::Notifications);
        self.arm_expiry()?;

        Ok(!changes.is_empty())
    }

    pub(crate) fn hold_toasts(&mut self, held: bool) -> io::Result<()> {
        self.media.hold_toasts(held, Instant::now());
        self.toast_dirty = true;

        self.arm_expiry()
    }

    fn arm_expiry(&mut self) -> io::Result<()> {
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

        Ok(())
    }
}

/// Registers service interests without moving panel snapshots out of frame content.
pub struct ServiceEvents<'a>(pub &'a RefCell<Content>);

impl EventService for ServiceEvents<'_> {
    type Event = ();

    fn interests(&self, visit: &mut dyn FnMut(u32, BorrowedFd<'_>, Interest)) {
        let content = self.0.borrow();
        let services = &content.services;

        for source in services.system.fds() {
            visit(
                source.key << 2,
                source.fd,
                Interest {
                    readable: source.readable,
                    writable: source.writable,
                    priority: source.priority,
                },
            );
        }

        for source in services.media.fds() {
            visit(
                (source.key << 2) | MEDIA,
                source.fd,
                Interest {
                    writable: source.writable_interest,
                    ..Interest::READ
                },
            );
        }

        visit(EXPIRY, services.expiry.as_fd(), Interest::READ);

        if let Some(tray) = &services.tray {
            visit(
                TRAY,
                tray.as_fd(),
                Interest {
                    writable: tray.wants_write(),
                    ..Interest::READ
                },
            );
        }
    }

    fn ready(&mut self, key: u32) -> io::Result<Option<()>> {
        let changed = self
            .0
            .borrow_mut()
            .timed("dispatch", |content| content.services.dispatch(key))?;

        Ok(changed.then_some(()))
    }
}
