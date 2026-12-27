//! The X11 window manager connection: setup, replies, events and tracked windows.

use crate::XwmHost;
use std::{
    collections::HashMap,
    io,
    os::{fd::AsFd, unix::net::UnixStream},
};

use stilra_sys::event::Poll;
use stilra_x11::{
    Connection, Event, Packet,
    wm::{Atoms, Metadata},
};

use wm_core_api::layout::Rect;

pub const WIRE: u64 = crate::LISTENER + 2;

/// `UrgencyHint` bit of the WM_HINTS flags.
const URGENCY_HINT: u32 = 1 << 8;
enum Reply {
    Atom(usize),
    Composite,
    Render,
    Formats(stilra_x11::Extension),
    Fixes,
    Text(u32, u32),
    /// One part of a long clipboard text.
    TextPart(u32, u32),
    Owner,
    ClipboardOwner,
    SettingsOwner(u32),
    Focus,
    FocusParent(u8),
    Property(u32, u32),
    Resources,
    Randr,
    Outputs,
    OutputInfo(u32),
}

/// The `WM_PROTOCOLS` a window takes part in.
#[derive(Default)]
struct Protocols {
    delete: bool,
    take_focus: bool,
}

/// What changed since the compositor last looked at the window.
#[derive(Default)]
pub struct Changes {
    pub class: bool,
    pub urgent: bool,
    pub extents: bool,
}

/// A tracked top-level X window: what its properties and requests said.
#[derive(Default)]
pub struct Window {
    pub pid: u32,
    pub serial: Option<u64>,
    pub legacy: Option<u32>,
    /// Last configured geometry, X units.
    pub rect: Option<Rect>,
    pub override_redirect: bool,
    pub requested: Rect,
    pub parent: Option<u32>,
    hints: sizing::Hints,
    protocols: Protocols,
    pub fullscreen: bool,
    pub iconic: Option<bool>,
    pub maximized: Option<bool>,
    pub requested_full: Option<bool>,
    pub accepts_focus: Option<bool>,
    pub states: Vec<u32>,
    pub titles: crate::XTitles,
    pub class: Vec<u8>,
    pub startup_id: Option<String>,
    /// WM_HINTS asks for attention.
    pub urgent: bool,
    /// X units (left, right, top, bottom).
    pub gtk_extents: Option<[i32; 4]>,
    pub net_extents: Option<[i32; 4]>,
    pub changed: Changes,
}

pub struct Manager {
    conn: Connection,
    peer: wayland_server::backend::ClientId,
    pub selection: super::selection::Selection,
    replies: HashMap<u16, Reply>,
    ids: Vec<u32>,
    atoms: Option<Atoms>,
    root: u32,
    owner: u32,
    focused: u32,
    focus_sync: focus::FocusSync,
    windows: HashMap<u32, Window>,
    writable: bool,
    early_events: Vec<Event>,
    scratch: Vec<u8>,
    settings: dpi::Settings,
    /// Our lines while the display's X resources are read.
    resources: String,
    root_cursor: root_cursor::RootCursor,
    primary: primary::Primary,
}

/// Upper bound on tracked X11 windows to bound memory against rogue clients.
pub(super) const MAX_WINDOWS: usize = 2048;
/// Upper bound on in-flight X11 reply expectations.
pub(super) const MAX_REPLIES: usize = 4096;

pub(super) fn insert_window(
    windows: &mut HashMap<u32, Window>,
    window: u32,
) -> Option<&mut Window> {
    if !windows.contains_key(&window) && windows.len() >= MAX_WINDOWS {
        stilra_log::warn!(
            "xwayland",
            "ignoring X11 window {window:#x}: tracked window limit ({MAX_WINDOWS}) reached"
        );
        return None;
    }

    Some(windows.entry(window).or_default())
}

pub(super) fn within_reply_cap(len: usize) -> bool {
    len < MAX_REPLIES
}

/// The atoms, where one is needed: events wait in `early_events` until all are interned, and
/// no reply that needs them is asked for before.
fn interned(atoms: &Option<Atoms>) -> &Atoms {
    atoms
        .as_ref()
        .expect("events and replies wait for the atoms")
}

impl Manager {
    pub(super) fn window_entry(&mut self, window: u32) -> Option<&mut Window> {
        insert_window(&mut self.windows, window)
    }

    pub(super) fn can_track_reply(&self) -> bool {
        within_reply_cap(self.replies.len())
    }

    pub fn new(
        stream: UnixStream,
        poll: &Poll,
        peer: wayland_server::backend::ClientId,
        cookie: &[u8],
        cursor: (String, u32),
    ) -> io::Result<Self> {
        let conn = Connection::new(stream, Some(cookie))?;
        poll.watch(conn.as_fd(), WIRE)?;
        let mut m = Self {
            conn,
            peer,
            selection: Default::default(),
            root: 0,
            owner: 0,
            focused: 0,
            focus_sync: Default::default(),
            atoms: None,
            windows: HashMap::new(),
            replies: HashMap::new(),
            ids: vec![0; Atoms::NAMES.len()],
            writable: false,
            early_events: Vec::new(),
            scratch: Vec::new(),
            settings: dpi::Settings::new(cursor),
            resources: String::new(),
            root_cursor: Default::default(),
            primary: Default::default(),
        };

        m.flush(poll)?;
        Ok(m)
    }

    fn flush(&mut self, poll: &Poll) -> io::Result<()> {
        if !self.writable && !self.conn.wants_write() {
            return Ok(());
        }

        self.conn.flush()?;
        let write = self.conn.wants_write();

        if self.writable != write {
            poll.interest(self.conn.as_fd(), WIRE, true, write)?;
            self.writable = write;
        }

        Ok(())
    }

    pub fn dispatch(&mut self, host: &mut impl XwmHost, poll: &Poll) -> io::Result<()> {
        match self.conn.read() {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            result => result?,
        };

        while let Some(packet) = self.conn.next_packet()? {
            match packet {
                Packet::Ready => self.on_ready()?,
                Packet::Error { sequence, code, .. } => self.on_error(sequence, code)?,
                Packet::Reply(r) => match self.replies.remove(&r.sequence) {
                    Some(Reply::Atom(i)) => {
                        let id = r.id();
                        self.atom_interned(i, id, host, poll)?;
                    }
                    Some(Reply::Render) => {
                        let extension = r.extension();
                        self.render_found(extension)?;
                    }
                    Some(Reply::Formats(extension)) => {
                        let format = stilra_x11::argb32_format(r.bytes());
                        self.formats_found(extension, format, host.cursor_units(), host)?;
                    }
                    Some(Reply::Randr) => {
                        let extension = r.extension();
                        self.randr_found(extension)?;
                    }
                    Some(Reply::Outputs) => {
                        let outputs = stilra_x11::randr_outputs(r.bytes());
                        self.outputs_listed(&outputs)?;
                    }
                    Some(Reply::OutputInfo(output)) => {
                        let name = stilra_x11::randr_output_name(r.bytes()).map(<[u8]>::to_vec);
                        self.output_named(output, name.as_deref())?;
                    }
                    Some(Reply::Fixes) => {
                        let ext = r.extension().ok_or(io::ErrorKind::Unsupported)?;
                        self.watch_clipboard(ext)?;
                        host.announce_native_text();
                    }
                    Some(Reply::ClipboardOwner) => {
                        let owner = r.id();
                        self.found_clipboard_owner(owner, host)?;
                    }
                    Some(reply @ (Reply::Text(owner, time) | Reply::TextPart(owner, time))) => {
                        if owner == self.selection.remote && time == self.selection.timestamp {
                            let atoms = interned(&self.atoms);
                            let part = matches!(reply, Reply::TextPart(..));
                            let property = r.property()?;
                            let parts = &mut self.selection.parts;

                            if events::clipboard_text(parts, atoms, host, &property, part) {
                                let transfer = atoms.transfer;
                                self.conn.delete_property(self.owner, transfer)?;
                            }
                        }
                    }
                    Some(Reply::Composite) => {
                        let ext = r.extension().ok_or(io::ErrorKind::Unsupported)?;
                        self.conn.extension_version(ext, 0, 4)?;
                        self.conn
                            .composite_redirect_subwindows(ext, self.root, true)?;
                    }
                    Some(Reply::Focus) => {
                        let (sequence, actual) = (r.sequence, r.id());
                        self.checked_focus(sequence, actual, 0, host)?;
                    }
                    Some(Reply::FocusParent(depth)) => {
                        let sequence = r.sequence;
                        let parent = focus::tree_parent(&r)?;
                        self.checked_focus(sequence, parent, depth, host)?;
                    }
                    Some(Reply::Owner) => {
                        if r.id() != self.owner {
                            return Err(io::Error::other("WM selection unavailable"));
                        }

                        interned(&self.atoms).announce(&mut self.conn, self.root, self.owner, 0)?;
                    }
                    Some(Reply::SettingsOwner(time)) => {
                        let owner = r.id();
                        self.announce_settings(owner, time)?;
                    }
                    Some(Reply::Property(w, atom)) => {
                        let a = interned(&self.atoms);
                        properties::apply_property(&mut self.windows, a, host, (w, atom), &r)?
                    }
                    Some(Reply::Resources) => {
                        if let Some(text) = resources::updated(&r, &self.resources)? {
                            self.write_resources(&text)?;
                        }
                    }
                    None => {}
                },
                Packet::Event(event) if self.atoms.is_none() => self.early_events.push(event),
                Packet::Event(event) => self.event(event, host, poll)?,
            }
        }

        Ok(())
    }

    pub fn rematch_classes(&mut self) {
        for window in self.windows.values_mut() {
            window.changed.class = true;
        }
    }

    pub fn transfer(&mut self, token: u64, host: &mut impl XwmHost, poll: &Poll) -> io::Result<()> {
        self.selection.service(
            &mut self.conn,
            poll,
            token,
            host.x_clipboard_allowed(),
            host.locked(),
        )
    }
}

/// X error code BadAccess: another client already holds the redirect selection.
const BAD_ACCESS: u8 = 10;

/// Whether an asynchronous X error ends the session: a setup request failed or the
/// redirect was refused. Everything else only wrongs the one window or request.
fn fatal_error(setup_request: bool, code: u8) -> bool {
    setup_request || code == BAD_ACCESS
}

#[cfg(test)]
mod error_tests;

mod arrange;
mod configure;
mod dpi;
mod events;
mod focus;
mod handshake;
mod primary;
mod properties;
mod requests;
mod resources;
mod root_cursor;
mod sizing;
mod window_state;
