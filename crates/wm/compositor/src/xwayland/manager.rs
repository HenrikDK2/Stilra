use crate::state::State;
use std::{
    collections::HashMap,
    io,
    os::{fd::AsFd, unix::net::UnixStream},
};
use wayland_server::Resource;
use wm_core::layout::Rect;
use wm_sys::event::Poll;
use wm_x11::{
    Connection, Event, Packet,
    wm::{Atoms, Metadata},
};

pub const WIRE: u64 = super::LISTENER + 2;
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
    requested_full: Option<bool>,
    accepts_focus: Option<bool>,
    states: Vec<u32>,
    class: Vec<u8>,
    class_changed: bool,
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
                                &[a.active, a.state, a.fullscreen],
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
                                        s.xwindows_changed |= !s.keys.pass.is_empty();
                                    }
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
                                    window.accepts_focus = (flags & 1 != 0).then_some(input)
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
                                    s.xwindows_changed |= !s.keys.pass.is_empty();
                                }
                                None if atom == a.hints => window.accepts_focus = None,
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
    fn event(&mut self, event: Event, s: &mut State, poll: &Poll) -> io::Result<()> {
        let Some(a) = &self.atoms else { return Ok(()) };
        match event {
            Event::SelectionOwner {
                selection,
                owner,
                selection_time,
                ..
            } if selection == a.clipboard => {
                self.selection.remote = owner;
                self.selection.timestamp = selection_time;
                if owner != self.owner {
                    if owner != 0 || s.clipboard.x_text.is_some() {
                        s.set_x_text(None);
                    }
                    if owner != 0 {
                        self.conn.convert_selection(
                            self.owner,
                            selection,
                            a.utf8,
                            a.transfer,
                            selection_time,
                        )?;
                    }
                }
            }
            Event::SelectionNotify {
                requestor,
                selection,
                target,
                property,
                time,
            } if requestor == self.owner
                && selection == a.clipboard
                && property == a.transfer
                && target == a.utf8
                && time == self.selection.timestamp =>
            {
                let seq = self.conn.get_property(
                    self.owner,
                    property,
                    a.utf8,
                    0,
                    (super::selection::LIMIT / 4) as u32,
                    true,
                )?;
                self.replies
                    .insert(seq, Reply::Text(self.selection.remote, time));
            }
            Event::SelectionRequest {
                owner, selection, ..
            } if owner == self.owner && selection == a.clipboard => {
                self.selection.request(&mut self.conn, a, event, s, poll)?;
            }
            Event::Create {
                window,
                parent,
                geometry: g,
                override_redirect,
            } if parent == self.root && window != self.owner => {
                let w = self.windows.entry(window).or_default();
                w.override_redirect = override_redirect;
                w.requested = Rect::new(g.x.into(), g.y.into(), g.width.into(), g.height.into());
            }
            Event::Configure {
                override_redirect: true,
                window,
                geometry: g,
                ..
            } => {
                if let Some(w) = self.windows.get_mut(&window) {
                    s.xwindows_changed = true;
                    w.requested =
                        Rect::new(g.x.into(), g.y.into(), g.width.into(), g.height.into());
                }
            }
            Event::Map {
                window,
                override_redirect: true,
                ..
            } => {
                let w = self.windows.entry(window).or_default();
                s.xwindows_changed = true;
                w.override_redirect = true;
                if w.parent.is_none() && self.focused != 0 {
                    w.parent = Some(self.focused);
                }
            }
            Event::MapRequest { window, .. } => {
                s.trace
                    .push(crate::trace::Event::Number("x_map_request", window.into()));
                self.windows.entry(window).or_default();
                self.conn.select_input(window, 1 << 22)?;
                for atom in [
                    a.class,
                    a.net_name,
                    a.protocols,
                    a.hints,
                    a.normal_hints,
                    a.transient,
                    a.window_type,
                    a.motif,
                    a.state,
                ] {
                    self.replies.insert(
                        a.read(&mut self.conn, window, atom)?,
                        Reply::Property(window, atom),
                    );
                }
                self.conn.map_window(window)?;
            }
            Event::Property { window, atom, .. }
                if self.windows.contains_key(&window)
                    && [
                        a.class,
                        a.net_name,
                        a.protocols,
                        a.hints,
                        a.normal_hints,
                        a.transient,
                        a.window_type,
                        a.motif,
                        a.state,
                    ]
                    .contains(&atom) =>
            {
                self.replies.insert(
                    a.read(&mut self.conn, window, atom)?,
                    Reply::Property(window, atom),
                );
            }
            Event::ConfigureRequest {
                window,
                mask,
                geometry: g,
                sibling,
                stack_mode,
                ..
            } => {
                if let Some(rect) = self.windows.get(&window).and_then(|w| {
                    w.rect
                        .filter(|_| !w.override_redirect && w.parent.is_none() && !w.dialog)
                }) {
                    // ICCCM requires a synthetic ConfigureNotify when a tiled request is denied.
                    let mut notify = [0; 32];
                    notify[0] = 22;
                    notify[4..8].copy_from_slice(&window.to_le_bytes());
                    notify[8..12].copy_from_slice(&window.to_le_bytes());
                    for (dst, value) in notify[16..24]
                        .as_chunks_mut::<2>()
                        .0
                        .iter_mut()
                        .zip([rect.x, rect.y, rect.w, rect.h])
                    {
                        dst.copy_from_slice(&(value as u16).to_le_bytes());
                    }
                    self.conn.send_event(window, 1 << 17, &notify)?;
                    return Ok(());
                }
                let v = [
                    g.x as u32,
                    g.y as u32,
                    g.width.into(),
                    g.height.into(),
                    g.border.into(),
                    sibling,
                    stack_mode.into(),
                ];
                let mut values = [0; 7];
                let mut count = 0;
                for (i, value) in v.into_iter().enumerate() {
                    if mask & (1 << i) != 0 {
                        values[count] = value;
                        count += 1;
                    }
                }
                self.conn.configure_window(window, mask, &values[..count])?;
                if let Some(w) = self.windows.get_mut(&window) {
                    if mask & 1 != 0 {
                        w.requested.x = g.x.into();
                    }
                    if mask & 2 != 0 {
                        w.requested.y = g.y.into();
                    }
                    if mask & 4 != 0 {
                        w.requested.w = g.width.into();
                    }
                    if mask & 8 != 0 {
                        w.requested.h = g.height.into();
                    }
                    w.rect = None;
                    s.xwindows_changed = true;
                }
            }
            Event::Unmap { window, .. } | Event::Destroy { window, .. } => {
                if matches!(event, Event::Destroy { .. }) {
                    self.windows.remove(&window);
                } else if let Some(w) = self.windows.get_mut(&window) {
                    w.serial = None;
                    w.legacy = None;
                    w.rect = None;
                }
                if let Some(surf) = s
                    .surfaces
                    .iter_mut()
                    .find(|surf| surf.xwindow == Some(window))
                {
                    for (word, bits) in std::mem::take(&mut surf.xpressed).into_iter().enumerate() {
                        let mut bits = bits;
                        while bits != 0 {
                            let key = word * 64 + bits.trailing_zeros() as usize;
                            bits &= bits - 1;
                            if matches!(event, Event::Unmap { .. }) {
                                s.xevents.push(super::RoutedKey {
                                    window,
                                    key: (key + 8) as u8,
                                    mods: s.mods[0] as u16,
                                    time: 0,
                                    down: false,
                                });
                            }
                        }
                    }
                    surf.xwindow = None;
                    s.model.remove(surf.id);
                    if let Some(r) = surf.rect.take() {
                        s.dirty.add(r);
                    }
                    surf.mapped = false;
                    s.arrange();
                }
            }
            Event::ClientMessage { window, .. } => {
                if let Some(w) = self.windows.get_mut(&window) {
                    s.xwindows_changed = true;
                    if let Some((_, serial)) = a.surface_serial_message(event) {
                        w.serial = Some(serial);
                    }
                    if let Some((_, id)) = a.surface_id(event) {
                        w.legacy = Some(id);
                    }
                    if let Some((_, on)) =
                        a.fullscreen_request(event, w.requested_full.unwrap_or(w.fullscreen))
                    {
                        w.requested_full = Some(on);
                    }
                }
            }
            _ => {}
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
