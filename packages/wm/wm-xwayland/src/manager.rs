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

use wm_core::layout::Rect;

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
    Owner,
    ClipboardOwner,
    SettingsOwner(u32),
    Focus,
    FocusParent(u8),
    Property(u32, u32),
}

#[derive(Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "quality backlog: group state flags"
)]
/// A tracked top-level X window: what its properties and requests said.
pub struct Window {
    pub pid: u32,
    pub serial: Option<u64>,
    pub legacy: Option<u32>,
    /// Last configured geometry, X units.
    pub rect: Option<Rect>,
    pub override_redirect: bool,
    pub requested: Rect,
    pub parent: Option<u32>,
    pub dialog: bool,
    pub delete: bool,
    pub take_focus: bool,
    pub fullscreen: bool,
    pub iconic: Option<bool>,
    pub maximized: Option<bool>,
    pub requested_full: Option<bool>,
    pub accepts_focus: Option<bool>,
    pub states: Vec<u32>,
    pub titles: crate::XTitles,
    pub class: Vec<u8>,
    pub startup_id: Option<String>,
    pub class_changed: bool,
    /// WM_HINTS asks for attention.
    pub urgent: bool,
    pub urgent_changed: bool,
    /// X units (left, right, top, bottom).
    pub gtk_extents: Option<[i32; 4]>,
    pub net_extents: Option<[i32; 4]>,
    pub extents_changed: bool,
}

impl Window {
    /// Client-drawn frame (shadow) extents, X units (left, right, top, bottom).
    pub fn extents(&self) -> Option<[i32; 4]> {
        self.gtk_extents.or(self.net_extents)
    }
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
    root_cursor: root_cursor::RootCursor,
}

impl Manager {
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
            root_cursor: Default::default(),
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

    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    pub fn dispatch(&mut self, host: &mut impl XwmHost, poll: &Poll) -> io::Result<()> {
        match self.conn.read() {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            result => result?,
        };

        while let Some(packet) = self.conn.next_packet()? {
            match packet {
                Packet::Ready => {
                    self.root = self.conn.setup().unwrap().screens[0].root;
                    self.conn.select_input(self.root, stilra_x11::ROOT_EVENTS)?;
                    self.owner = self.conn.allocate_id().ok_or(io::ErrorKind::InvalidData)?;
                    self.conn.create_window(self.owner, self.root)?;
                    self.conn.select_input(self.owner, 1 << 22)?;
                    self.open_settings()?;
                    self.replies
                        .insert(self.conn.query_extension(b"Composite")?, Reply::Composite);
                    self.query_root_render()?;

                    for request in Atoms::intern(&mut self.conn) {
                        let (sequence, index) = request?;
                        self.replies.insert(sequence, Reply::Atom(index));
                    }
                }
                Packet::Error { sequence, code, .. } => {
                    if self.root_cursor_error(sequence, code)? {
                        continue;
                    }

                    self.focus_error(sequence)?;
                    let tracked = matches!(
                        self.replies.remove(&sequence),
                        Some(
                            Reply::Atom(_)
                                | Reply::Composite
                                | Reply::Fixes
                                | Reply::Owner
                                | Reply::SettingsOwner(_)
                        )
                    );

                    // Only a failed setup request we were waiting on, or a refused
                    // redirect, is fatal. Other async errors answer requests that X
                    // clients can provoke (stale windows, forged atoms); they must not
                    // drop every X window.
                    if fatal_error(tracked, code) {
                        return Err(io::Error::other(format!("X11 error {code}")));
                    }

                    stilra_log::debug!("xwayland", "ignored X11 error {code} (seq {sequence})");
                }
                Packet::Reply(r) => match self.replies.remove(&r.sequence) {
                    Some(Reply::Atom(i)) => {
                        self.ids[i] = r.id();

                        if i + 1 == self.ids.len() {
                            let a = Atoms::from_ids(&self.ids).ok_or(io::ErrorKind::InvalidData)?;
                            self.replies
                                .insert(a.acquire(&mut self.conn, self.owner, 0)?, Reply::Owner);
                            a.publish(
                                &mut self.conn,
                                self.root,
                                self.owner,
                                "wm",
                                &[
                                    a.active,
                                    a.state,
                                    a.fullscreen,
                                    a.hidden,
                                    a.moveresize,
                                    a.max_horz,
                                    a.max_vert,
                                ],
                            )?;
                            self.replies
                                .insert(self.conn.query_extension(b"XFIXES")?, Reply::Fixes);
                            self.atoms = Some(a);
                            self.publish_settings(host)?;

                            for e in std::mem::take(&mut self.early_events) {
                                self.event(e, host, poll)?;
                            }
                        }
                    }
                    Some(Reply::Render) => {
                        let extension = r.extension();
                        self.render_found(extension)?;
                    }
                    Some(Reply::Formats(extension)) => {
                        let format = stilra_x11::argb32_format(r.bytes());
                        self.formats_found(extension, format, host.cursor_units(), host)?;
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
                    Some(Reply::Text(owner, time))
                        if owner == self.selection.remote && time == self.selection.timestamp =>
                    {
                        let p = r.property()?;

                        if p.kind == self.atoms.as_ref().unwrap().utf8
                            && p.format == 8
                            && p.remaining == 0
                        {
                            host.set_x_text(Some(p.data.into()));
                        }
                    }

                    Some(Reply::Text(..)) => {}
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
                        let parent = u32::from_le_bytes(r.bytes()[12..16].try_into().unwrap());
                        self.checked_focus(sequence, parent, depth, host)?;
                    }
                    Some(Reply::Owner) => {
                        if r.id() != self.owner {
                            return Err(io::Error::other("WM selection unavailable"));
                        }

                        self.atoms.as_ref().unwrap().announce(
                            &mut self.conn,
                            self.root,
                            self.owner,
                            0,
                        )?;
                    }
                    Some(Reply::SettingsOwner(time)) => {
                        let owner = r.id();
                        self.announce_settings(owner, time)?;
                    }
                    Some(Reply::Property(w, atom)) => {
                        let a = self.atoms.as_ref().unwrap();
                        properties::apply_property(&mut self.windows, a, host, (w, atom), &r)?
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
            window.class_changed = true;
        }
    }

    pub fn transfer(&mut self, token: u64) -> io::Result<()> {
        self.selection.service(&mut self.conn, token)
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
mod error_tests {
    use super::fatal_error;

    #[test]
    fn client_provoked_errors_do_not_reset_xwayland() {
        // BadWindow, BadMatch, BadAtom, BadValue from forged events.
        for code in [3, 8, 5, 2, 9, 15] {
            assert!(!fatal_error(false, code));
        }

        assert!(fatal_error(true, 5));
        assert!(fatal_error(false, 10));
    }
}

mod arrange;
mod configure;
mod dpi;
mod events;
mod focus;
mod properties;
mod root_cursor;
mod window_state;
