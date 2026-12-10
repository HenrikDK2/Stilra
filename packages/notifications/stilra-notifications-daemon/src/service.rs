use crate::{backend::Backend, config::Config};
use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use stilra_app::{EventService, Interest};
use stilra_dbus::Connection;
use stilra_notifications::{Change, Claim, Server, Sound};

pub struct Service {
    pub bus: Connection,
    pub server: Server,
    pub config: Config,
    pub backend: Option<Backend>,
    path: Option<PathBuf>,
    sound_child: Option<Child>,
    last_sound: Option<Instant>,
    backend_key: u32,
}

impl Service {
    pub fn new(path: Option<PathBuf>, config: Config) -> io::Result<Self> {
        let mut bus = Connection::session()?;
        let mut server = Server::attach(&mut bus)?;
        server.set_policy(config.policy.clone());
        server.set_dnd(config.dnd);
        let backend = config.backend.as_deref().map(Backend::start).transpose()?;

        Ok(Self {
            bus,
            server,
            config,
            backend,
            path,
            sound_child: None,
            last_sound: None,
            backend_key: 1,
        })
    }

    pub fn configure(&mut self, mut config: Config) -> io::Result<()> {
        if self.config.backend != config.backend {
            match config.backend.as_deref().map(Backend::start).transpose() {
                Ok(backend) => {
                    self.backend = backend;
                    self.backend_key = self.backend_key.wrapping_add(1).max(1);
                }
                Err(error) => {
                    stilra_log::warn!("config", "notification renderer kept: {error}");
                    config.backend = self.config.backend.clone();
                    config.policy.inline_reply = self.config.policy.inline_reply;
                }
            }
        }

        if !config.sound || config.dnd {
            self.stop_sound();
        }

        self.server.set_policy(config.policy.clone());
        self.server.set_dnd(config.dnd);
        self.config = config;
        self.server.publish(&mut self.bus)?;

        self.sync_backend()
    }

    pub fn expire(&mut self, now: Instant) -> io::Result<bool> {
        let changed = self.server.expire(&mut self.bus, now)?;
        self.sync_backend()?;

        Ok(changed)
    }

    pub fn sync_backend(&mut self) -> io::Result<()> {
        if let Some(backend) = &mut self.backend {
            backend.sync(&self.server)?;
        }

        Ok(())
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
            if !matches!(child.try_wait(), Ok(Some(_))) {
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
            .arg("--")
            .arg(format!("/proc/self/fd/{fd}"))
            .stdout(Stdio::null());

        if let Ok(child) = stilra_sys::inherit::spawn_bound(command) {
            self.last_sound = Some(stilra_sys::time::instant());
            self.sound_child = Some(child);
        }
    }

    fn public_ready(&mut self) -> io::Result<()> {
        self.bus.flush()?;

        for message in self.bus.poll_read()? {
            let was_dnd = self.server.history().dnd();
            let changes = self.server.dispatch(&mut self.bus, &message)?;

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

                    if let Some(backend) = &mut self.backend {
                        backend.submit(id);
                    }
                }
            }
        }

        self.sync_backend()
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
        if let Some(mut child) = self.sound_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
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
        visit(
            0,
            self.bus.as_fd(),
            Interest {
                writable: self.bus.wants_write(),
                ..Interest::READ
            },
        );

        if let Some(backend) = &self.backend {
            visit(
                self.backend_key,
                backend.as_fd(),
                Interest {
                    writable: backend.bus.wants_write(),
                    ..Interest::READ
                },
            );
        }
    }

    fn ready(&mut self, source: u32) -> io::Result<Option<Self::Event>> {
        if source == 0 {
            self.public_ready()?;
        } else if source == self.backend_key
            && let Some(backend) = &mut self.backend
        {
            backend.ready(&mut self.server, &mut self.bus)?;
        }

        Ok(Some(()))
    }
}

fn save_dnd(path: &Path, dnd: bool) -> io::Result<()> {
    let value = if dnd { "yes" } else { "no" };
    stilra_config::edit_file(path, "notifications", &[("do-not-disturb", value)])
        .map_err(io::Error::other)?;

    Ok(())
}
