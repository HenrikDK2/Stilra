use crate::state::State;
use std::{
    collections::HashMap,
    io,
    os::{fd::AsFd, unix::net::UnixStream},
};

use stilra_sys::event::Poll;
use wayland_server::Resource;
use wm_core::layout::Rect;
use wm_x11::{
    Connection, Event, Packet,
    wm::{Atoms, Metadata},
};

pub const WIRE: u64 = super::LISTENER + 2;

/// `UrgencyHint` bit of the WM_HINTS flags.
const URGENCY_HINT: u32 = 1 << 8;
enum Reply {
    Atom(usize),
    Composite,
    Fixes,
    Text(u32, u32),
    Owner,
    Focus(u32),
    Property(u32, u32),
}

#[derive(Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "quality backlog: group state flags"
)]
struct Window {
    serial: Option<u64>,
    legacy: Option<u32>,
    rect: Option<Rect>,
    override_redirect: bool,
    requested: Rect,
    parent: Option<u32>,
    dialog: bool,
    delete: bool,
    take_focus: bool,
    fullscreen: bool,
    maximized: Option<bool>,
    requested_full: Option<bool>,
    accepts_focus: Option<bool>,
    states: Vec<u32>,
    titles: crate::handlers::foreign_toplevel::XTitles,
    class: Vec<u8>,
    class_changed: bool,
    /// WM_HINTS asks for attention.
    urgent: bool,
    urgent_changed: bool,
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
    focus_reply: Option<(u16, u32)>,
    windows: HashMap<u32, Window>,
    writable: bool,
    early_events: Vec<Event>,
    scratch: Vec<u8>,
}

impl Manager {
    pub fn new(
        stream: UnixStream,
        poll: &Poll,
        peer: wayland_server::backend::ClientId,
        cookie: &[u8],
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
            focus_reply: None,
            atoms: None,
            windows: HashMap::new(),
            replies: HashMap::new(),
            ids: vec![0; Atoms::NAMES.len()],
            writable: false,
            early_events: Vec::new(),
            scratch: Vec::new(),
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
    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    pub fn dispatch(&mut self, s: &mut State, poll: &Poll) -> io::Result<()> {
        match self.conn.read() {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            result => result?,
        };

        while let Some(packet) = self.conn.next_packet()? {
            match packet {
                Packet::Ready => {
                    self.root = self.conn.setup().unwrap().screens[0].root;
                    self.conn.select_input(self.root, wm_x11::ROOT_EVENTS)?;
                    self.owner = self.conn.allocate_id().ok_or(io::ErrorKind::InvalidData)?;
                    self.conn.create_window(self.owner, self.root)?;
                    self.replies
                        .insert(self.conn.query_extension(b"Composite")?, Reply::Composite);
                    for (i, a) in Atoms::NAMES.iter().enumerate() {
                        self.replies
                            .insert(self.conn.intern_atom(a.as_bytes(), false)?, Reply::Atom(i));
                    }
                }
                Packet::Error { sequence, code, .. } => {
                    self.replies.remove(&sequence);

                    if code != 3 && code != 8 {
                        return Err(io::Error::other(format!("X11 error {code}")));
                    }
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
                                    a.moveresize,
                                    a.max_horz,
                                    a.max_vert,
                                ],
                            )?;
                            self.replies
                                .insert(self.conn.query_extension(b"XFIXES")?, Reply::Fixes);
                            self.atoms = Some(a);

                            for e in std::mem::take(&mut self.early_events) {
                                self.event(e, s, poll)?;
                            }
                        }
                    }
                    Some(Reply::Fixes) => {
                        let ext = r.extension().ok_or(io::ErrorKind::Unsupported)?;
                        self.conn.extension_version(ext, 5, 0)?;
                        let a = self.atoms.as_ref().unwrap();
                        self.conn
                            .xfixes_select_selection_input(ext, self.owner, a.clipboard, 7)?;
                        if s.clipboard.native_text().is_some() {
                            s.clipboard.native_changed = true;
                        }
                    }
                    Some(Reply::Text(owner, time))
                        if owner == self.selection.remote && time == self.selection.timestamp =>
                    {
                        let p = r.property()?;

                        if p.kind == self.atoms.as_ref().unwrap().utf8
                            && p.format == 8
                            && p.remaining == 0
                        {
                            s.set_x_text(Some(p.data.into()));
                        }
                    }

                    Some(Reply::Text(..)) => {}
                    Some(Reply::Composite) => {
                        let ext = r.extension().ok_or(io::ErrorKind::Unsupported)?;
                        self.conn.extension_version(ext, 0, 4)?;
                        self.conn
                            .composite_redirect_subwindows(ext, self.root, true)?;
                    }
                    Some(Reply::Focus(window)) => {
                        if self.focus_reply == Some((r.sequence, window)) {
                            self.focus_reply = None;
                            s.finish_xfocus(window);
                        }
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
                    Some(Reply::Property(w, atom)) => {
                        if let Some(window) = self.windows.get_mut(&w) {
                            let a = self.atoms.as_ref().unwrap();
                            let property = r.property()?;

                            match a.metadata(atom, &property) {
                                Some(Metadata::Protocols(list)) => {
                                    window.delete = list.iter().any(|id| id == a.delete);
                                    window.take_focus = list.iter().any(|id| id == a.take_focus);
                                }
                                Some(Metadata::Class { class, .. }) => {
                                    if window.class != class {
                                        window.class.clear();
                                        window.class.extend_from_slice(class);
                                        window.class_changed = true;
                                        s.xwindows_changed = true;
                                    }
                                }
                                value if atom == a.name || atom == a.net_name => {
                                    window.titles.update(atom == a.net_name, value, s, w);
                                }
                                None if atom == a.transient => {
                                    s.xwindows_changed |= window.parent.take().is_some();
                                }
                                Some(Metadata::TransientFor(parent)) => {
                                    s.xwindows_changed |= window.parent != Some(parent);
                                    window.parent = Some(parent)
                                }
                                Some(Metadata::WindowTypes(list)) => {
                                    window.dialog =
                                        list.iter().any(|id| id == a.dialog || id == a.utility)
                                }
                                Some(Metadata::Hints { flags, input, .. }) => {
                                    window.accepts_focus = (flags & 1 != 0).then_some(input);
                                    let urgent = flags & URGENCY_HINT != 0;
                                    window.urgent_changed |= urgent != window.urgent;
                                    window.urgent = urgent;
                                    s.xwindows_changed |= window.urgent_changed;
                                }
                                Some(Metadata::States(list)) => {
                                    window.states = list.iter().collect();

                                    if window.serial.is_none()
                                        && window.legacy.is_none()
                                        && window.states.contains(&a.fullscreen)
                                    {
                                        window.requested_full = Some(true);
                                        s.xwindows_changed = true;
                                    }
                                }
                                None if atom == a.protocols => {
                                    window.take_focus = false;
                                    window.delete = false;
                                }
                                None if atom == a.class => {
                                    window.class.clear();
                                    window.class_changed = true;
                                    s.xwindows_changed = true;
                                }
                                None if atom == a.hints => {
                                    window.accepts_focus = None;
                                    window.urgent_changed |= window.urgent;
                                    window.urgent = false;
                                    s.xwindows_changed |= window.urgent_changed;
                                }
                                None if atom == a.state => window.states.clear(),
                                _ => {}
                            }
                        }
                    }
                    None => {}
                },
                Packet::Event(event) if self.atoms.is_none() => self.early_events.push(event),
                Packet::Event(event) => self.event(event, s, poll)?,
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

mod arrange;
mod events;
