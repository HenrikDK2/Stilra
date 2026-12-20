//! The portal service: one epoll loop over the session bus and wm's private
//! connection. Picker and stream seams complete without fds of their own in
//! this slice, so their queues drain after every event batch.
use crate::{
    bus::Bus,
    capture::WmRequest,
    environment,
    frontend::{Frontend, OwnerChange},
    grants::Grants,
    picker::{self, Picker},
    screencast::{self, GrantNotice, ScreenCast, Services},
    screenshot::{self, Screenshots},
    shortcuts::{self, GlobalShortcuts},
    streams::{self, Streams},
    wm::{WmEvent, WmLink},
};

use std::{collections::HashMap, io, os::fd::AsFd};
use stilra_app::profiling::milestone;
use stilra_dbus::{DO_NOT_QUEUE, OwnedName, Ownership, own_name};
use stilra_dbus::{Kind, Message, ObjectServer, Value};
use stilra_sys::event::Poll;

#[path = "portal/access.rs"]
mod access;
#[path = "portal/dispatch.rs"]
mod dispatch;
#[path = "portal/events.rs"]
mod events;
#[path = "portal/inhibit.rs"]
mod inhibit;
#[path = "portal/screenshots.rs"]
mod screenshots;
#[path = "portal/settings.rs"]
mod settings;
#[path = "portal/shortcut_calls.rs"]
mod shortcut_calls;

pub const NAME: &str = "org.freedesktop.impl.portal.desktop.wm";
pub const OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";

const BUS_TOKEN: u64 = 1;
const WM_TOKEN: u64 = 2;
const PICKER_TOKEN: u64 = 3;
const SAVED_TOKEN: u64 = 4;
const PROFILE_TOKEN: u64 = 5;
const CONFIG_TOKEN: u64 = 6;

pub struct Portal {
    bus: Bus,
    /// Our well-known name; owning it makes the portal ready.
    name: OwnedName,
    frontend: Frontend,
    /// Properties and introspection of the portal object.
    objects: ObjectServer,
    screencast: ScreenCast,
    grants: Grants,
    picker: Box<dyn Picker>,
    streams: Box<dyn Streams>,
    screenshots: Screenshots,
    access: HashMap<String, Message>,
    shortcuts: GlobalShortcuts,
    inhibits: inhibit::Inhibits,
    wm: Option<WmLink>,
    /// Grant changes from the last ScreenCast step, mirrored to wm.
    notices: Vec<GrantNotice>,
    /// Config `remember = ask` (wm config event; default before it arrives).
    remember: bool,
    /// Scratch for wm events and stream requests to wm, empty between
    /// batches; kept so frames cost no allocation.
    wm_events: Vec<WmEvent>,
    wm_requests: Vec<WmRequest>,
}

/// Runs until the bus connection fails. Exit 1 when the name is taken.
pub fn serve() -> io::Result<()> {
    // Negotiate Unix descriptors for the bus broker's authenticated ProcessFD.
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").map_err(io::Error::other)?;
    let mut bus = Bus::new(stilra_dbus::Connection::connect_with_fds(&address)?);
    // The bus answers one connection's calls in order: the frontend owner is
    // known before the name appears, so the first frontend call passes.
    let frontend = Frontend::watch(&mut bus)?;
    let name = own_name(bus.connection_mut(), NAME, DO_NOT_QUEUE)?;

    let (remember, max_fps) = initial_config();
    let wm = WmLink::connect();
    let mut streams = streams::from_environment(wm.is_some());
    streams.set_max_fps(max_fps);

    let path = std::env::var_os("STILRA_CONFIG_FILE")
        .map(std::path::PathBuf::from)
        .or_else(stilra_config::default_path);
    let config = path
        .as_ref()
        .and_then(|path| match stilra_config::WatchedConfig::open(path) {
            Ok(watch) => Some(watch),
            Err(error) => {
                stilra_log::warn!("app", "wm-portal: cannot watch config: {error}");
                None
            }
        });
    let look = path
        .as_deref()
        .map_or_else(stilra_config::Look::default, stilra_config::Look::load_from);
    let mut picker = picker::from_environment();
    picker.set_look(&look);

    let mut portal = Portal {
        bus,
        name,
        frontend,
        objects: portal_objects(&look.theme),
        screencast: ScreenCast::default(),
        grants: Grants::load(),
        picker,
        streams,
        screenshots: Screenshots::new()?,
        access: HashMap::new(),
        shortcuts: GlobalShortcuts::new(),
        inhibits: Default::default(),
        wm,
        notices: Vec::new(),
        remember,
        wm_events: Vec::new(),
        wm_requests: Vec::new(),
    };

    match &portal.wm {
        Some(wm) => {
            if wm.share().is_none() {
                stilra_log::warn!(
                    "app",
                    "wm-portal: wm link has no wm_share_v1; picker disabled"
                );
            }

            portal.picker.attach(wm.connection(), wm.share());
        }
        None => stilra_log::warn!(
            "app",
            "wm-portal: no wm_share_v1 on the wayland connection; picker and streams disabled"
        ),
    }

    portal.run(config, look)
}

fn initial_config() -> (bool, u32) {
    const DEFAULT: &str = include_str!("../config/default.conf");
    let path = std::env::var_os("STILRA_CONFIG_FILE").map(std::path::PathBuf::from);
    let source = stilra_config::load_block(path.as_deref(), "screenshare", DEFAULT).unwrap_or_else(
        |error| {
            stilra_log::warn!("app", "wm-portal: cannot load defaults: {error}");
            DEFAULT.to_owned()
        },
    );
    let mut remember = true;
    let mut max_fps = 0;
    let settings = stilra_config::block_settings(DEFAULT, "screenshare")
        .chain(stilra_config::block_settings(&source, "screenshare"));

    for (key, value) in settings {
        match (key, value) {
            ("remember", "ask" | "never") => remember = value == "ask",
            ("max-fps", "auto") => max_fps = 0,
            ("max-fps", value) => {
                if let Ok(value @ 15..=240) = value.parse() {
                    max_fps = value;
                }
            }
            _ => {}
        }
    }

    (remember, max_fps)
}

fn portal_objects(theme: &stilra_config::Theme) -> ObjectServer {
    let mut objects = ObjectServer::default();

    let mut screencast = stilra_dbus::Interface::default();

    screencast.property(
        "AvailableSourceTypes",
        Value::U32(screencast::SOURCE_TYPES),
        false,
    );
    screencast.property(
        "AvailableCursorModes",
        Value::U32(screencast::CURSOR_MODES),
        false,
    );
    screencast.property("version", Value::U32(6), false);
    objects.export(OBJECT_PATH, screencast::INTERFACE, screencast);
    objects.export(OBJECT_PATH, screenshot::INTERFACE, screenshot::interface());
    objects.export(OBJECT_PATH, access::INTERFACE, access::interface());
    objects.export(OBJECT_PATH, shortcuts::INTERFACE, shortcuts::interface());
    objects.export(OBJECT_PATH, inhibit::NAME, inhibit::interface());
    objects.export(OBJECT_PATH, settings::NAME, settings::interface(theme));

    objects
}

impl Portal {
    fn run(
        &mut self,
        mut config: Option<stilra_config::WatchedConfig>,
        mut look: stilra_config::Look,
    ) -> io::Result<()> {
        let poll = Poll::new()?;
        if let Some(watch) = &config {
            watch.register(&poll, CONFIG_TOKEN)?;
        }
        let profile = stilra_app::profiling::watch(&poll, PROFILE_TOKEN)?;
        let mut writing = false;
        let mut wm_writing = false;

        poll.watch(self.bus.as_fd(), BUS_TOKEN)?;

        if let Some(wm) = &self.wm {
            poll.watch(wm.as_fd(), WM_TOKEN)?;
        }

        if let Some(timer) = self.picker.timer() {
            poll.watch(timer, PICKER_TOKEN)?;
        }

        poll.watch(self.screenshots.saved_fd(), SAVED_TOKEN)?;

        self.wm_queued()?;

        loop {
            // Change write interest only when it flips; most batches need none.
            if self.bus.wants_write() != writing {
                writing = !writing;
                poll.interest(self.bus.as_fd(), BUS_TOKEN, true, writing)?;
            }

            if let Some(wm) = &self.wm
                && wm.wants_write() != wm_writing
            {
                wm_writing = !wm_writing;
                poll.interest(wm.as_fd(), WM_TOKEN, true, wm_writing)?;
            }

            match poll.wait()? {
                BUS_TOKEN => self.bus_ready()?,
                WM_TOKEN if !self.wm_ready()? => return Ok(()),
                WM_TOKEN => {}
                PICKER_TOKEN => self.picker.dispatch(),
                SAVED_TOKEN => self.screenshots_saved()?,
                CONFIG_TOKEN => {
                    let watch = config.as_mut().expect("registered config watch");
                    match watch.on_ready(settings::read_look)? {
                        Some(Ok(next)) if next != look => {
                            self.objects.export(
                                OBJECT_PATH,
                                settings::NAME,
                                settings::interface(&next.theme),
                            );
                            self.picker.set_look(&next);
                            for signal in settings::changes(&look.theme, &next.theme) {
                                self.bus.send(signal)?;
                            }
                            look = next;
                        }
                        Some(Err(error)) => stilra_log::warn!(
                            "app",
                            "wm-portal: keeping current appearance: {error}"
                        ),
                        _ => {}
                    }
                }
                PROFILE_TOKEN => {
                    if let Some(profile) = &profile {
                        let _ = profile.dispatch_component();
                    }
                }
                token => self.streams.ready(token),
            }

            self.drain_seams()?;
            self.forward_wm_requests();
            self.streams.watch(&poll)?;
        }
    }

    /// Splits the borrows a ScreenCast step needs from its session table.
    fn services(&mut self) -> (Services<'_>, &mut ScreenCast) {
        let services = Services {
            bus: &mut self.bus,
            grants: &mut self.grants,
            picker: self.picker.as_mut(),
            streams: self.streams.as_mut(),
            notices: &mut self.notices,
            remember: self.remember,
        };

        (services, &mut self.screencast)
    }

    fn bus_ready(&mut self) -> io::Result<()> {
        for message in self.bus.read()? {
            if let Some(ownership) = self.name.handle(&message) {
                milestone(
                    "service:portal-name-state",
                    [u64::from(message.reply_serial.unwrap_or(0)), 0, 0],
                );
                self.ownership(ownership)?;
            }

            if message.kind != Kind::Call {
                self.frontend_message(&message)?;
            }

            match message.kind {
                Kind::Call => self.method_call(&message)?,
                Kind::Signal => {}
                Kind::Return | Kind::Error => self.method_reply(&message)?,
            }
        }

        Ok(())
    }

    /// A new frontend owner ends the sessions of the old one.
    fn frontend_message(&mut self, message: &Message) -> io::Result<()> {
        if let OwnerChange::Replaced = self.frontend.handle(&mut self.bus, message)? {
            let (mut services, screencast) = self.services();

            screencast.close_all(&mut services);
            self.screenshots_close_all()?;
            self.access_close_all();
            self.shortcuts_close_all()?;
            self.clear_inhibits();
        }

        Ok(())
    }

    /// Owning the name makes the portal ready: environment push, wm ready.
    fn ownership(&mut self, ownership: Ownership) -> io::Result<()> {
        match ownership {
            Ownership::Acquired => {}
            Ownership::Lost => return Ok(()),
            Ownership::Denied => {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    format!("{NAME} already has an owner"),
                ));
            }
        }

        environment::push(&mut self.bus)?;

        if let Some(wm) = &mut self.wm {
            wm.ready();
        }

        self.mirror_all_grants();

        Ok(())
    }
}
