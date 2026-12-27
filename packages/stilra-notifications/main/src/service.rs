mod player;
use crate::config::Config;
use player::Player;
use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use stilra_app::{EventService, Interest};
use stilra_dbus::Connection;
use stilra_notifications::{Change, Claim, Server, Sound};

pub struct Service {
    pub bus: Connection,
    pub server: Server,
    pub config: Config,
    path: Option<PathBuf>,
    sound_child: Option<Player>,
    sound_key: u32,
    last_sound: Option<Instant>,
}

impl Service {
    pub fn new(path: Option<PathBuf>, config: Config) -> io::Result<Self> {
        let mut bus = Connection::session()?;
        let mut server = Server::attach(&mut bus)?;
        server.set_policy(config.policy.clone());
        server.set_dnd(config.dnd);

        Ok(Self {
            bus,
            server,
            config,
            path,
            sound_child: None,
            sound_key: 0,
            last_sound: None,
        })
    }

    pub fn configure(&mut self, config: Config) -> io::Result<()> {
        if !config.sound || config.dnd {
            self.stop_sound();
        }

        self.server.set_policy(config.policy.clone());
        self.server.set_dnd(config.dnd);
        self.config = config;

        self.server.publish(&mut self.bus)
    }

    pub fn expire(&mut self, now: Instant) -> io::Result<bool> {
        self.server.expire(&mut self.bus, now)
    }

    fn play(&mut self, id: u32) {
        if !self.config.sound
            || self
                .last_sound
                .is_some_and(|last| last.elapsed() < Duration::from_millis(250))
        {
            return;
        }

        if let Some(child) = &mut self.sound_child {
            if !matches!(child.finished(), Ok(true)) {
                return;
            }

            self.sound_child = None;
        }

        let Some(file) = self
            .server
            .history()
            .toasts()
            .find(|item| item.id == id)
            .and_then(|item| item.sound.as_ref())
            .and_then(Sound::open)
        else {
            return;
        };
        let mut command = Command::new("paplay");
        let Ok(fd) = stilra_sys::inherit::descriptor(&mut command, file) else {
            return;
        };

        command
            // Volume lists leave out the desktop's own sounds (`stilra_pulse::cue`).
            .env("PULSE_PROP", "stilra.own-sound=1")
            .arg("--")
            .arg(format!("/proc/self/fd/{fd}"))
            .stdout(Stdio::null());

        if let Ok(child) = stilra_sys::inherit::spawn_bound(command).and_then(Player::new) {
            // A bus dispatch can replace a player before interests refresh.
            self.sound_key = self.sound_key.wrapping_add(1).max(1);
            self.last_sound = Some(stilra_sys::time::instant());
            self.sound_child = Some(child);
        }
    }

    fn public_ready(&mut self) -> io::Result<bool> {
        let mut redraw = false;
        self.bus.flush()?;

        for message in self.bus.poll_read_packed()? {
            let was_dnd = self.server.history().dnd();
            let changes = self.server.dispatch(&mut self.bus, &message)?;
            redraw |= affects_view(&changes);

            while let Some(claim) = self.server.claim_event() {
                self.claimed(claim);
            }

            let dnd = self.server.history().dnd();

            if was_dnd != dnd {
                self.config.dnd = dnd;

                if dnd {
                    self.stop_sound();
                }

                if let Some(path) = self.path.as_deref()
                    && let Err(error) = save_dnd(path, dnd)
                {
                    stilra_log::warn!("config", "cannot save Do Not Disturb: {error}");
                }
            }

            for change in changes {
                if let Change::Deliver(id) = change {
                    self.play(id);
                }
            }
        }

        Ok(redraw)
    }

    /// A lost or duplicate claim ends the process cleanly: another daemon has the name and a
    /// non-zero exit would only make the session launcher restart this one.
    fn claimed(&mut self, claim: Claim) {
        match claim {
            Claim::Serving => stilra_log::info!("startup", "serving org.freedesktop.Notifications"),
            Claim::Waiting { owner } => stilra_log::info!(
                "startup",
                owner = owner.as_str(),
                "org.freedesktop.Notifications is owned by another daemon; waiting for it to exit"
            ),
            Claim::Duplicate { owner } => {
                stilra_log::info!(
                    "startup",
                    owner = owner.as_str(),
                    "stilra-notify already running; exiting"
                );
                self.exit_clean();
            }
            Claim::Lost => {
                stilra_log::info!(
                    "startup",
                    "org.freedesktop.Notifications taken over; exiting"
                );
                self.exit_clean();
            }
        }
    }

    fn exit_clean(&mut self) -> ! {
        self.stop_sound();
        stilra_log::flush();

        std::process::exit(0)
    }

    pub fn stop_sound(&mut self) {
        self.sound_child = None;
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop_sound();
    }
}

impl EventService for Service {
    type Event = ();

    fn interests(&self, visit: &mut dyn FnMut(u32, BorrowedFd<'_>, Interest)) {
        if let Some(player) = &self.sound_child {
            visit(self.sound_key, player.exit.as_fd(), Interest::READ);
        }
        visit(
            0,
            self.bus.as_fd(),
            Interest {
                writable: self.bus.wants_write(),
                ..Interest::READ
            },
        );
    }

    fn ready(&mut self, source: u32) -> io::Result<Option<Self::Event>> {
        if source == 0 {
            return Ok(self.public_ready()?.then_some(()));
        }
        if source == self.sound_key
            && let Some(player) = &mut self.sound_child
            && player.finished()?
        {
            self.sound_child = None;
        }
        Ok(None)
    }
}

fn save_dnd(path: &Path, dnd: bool) -> io::Result<()> {
    let value = if dnd { "yes" } else { "no" };
    stilra_config::edit_file(path, "notifications", &[("do-not-disturb", value)])
        .map_err(io::Error::other)?;

    Ok(())
}

fn affects_view(changes: &[Change]) -> bool {
    !changes.is_empty()
}
#[test]
fn writable_wake_has_no_redraw_without_notification_changes() {
    assert!(!affects_view(&[]));
    for change in [Change::Popup, Change::Notifications, Change::Deliver(3)] {
        assert!(affects_view(&[change]));
    }
}
