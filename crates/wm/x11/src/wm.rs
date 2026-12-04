//! Intern these atoms at startup and populate Atoms from the matching replies.
use super::*;
macro_rules! atoms {
    ($($field:ident = $name:literal),+ $(,)?) => {
        #[derive(Debug)]
        pub struct Atoms { $(pub $field: u32),+ }
        impl Atoms {
            pub const NAMES: &'static [&'static str] = &[$($name),+];
            pub fn from_ids(ids: &[u32]) -> Option<Self> {
                if ids.len() != Self::NAMES.len() || ids.contains(&0) { return None }
                let mut ids = ids.iter();
                Some(Self { $($field: *ids.next()?),+ })
            }
        }
    }
}
atoms! {
    clipboard = "CLIPBOARD",
    targets = "TARGETS",
    transfer = "_WM_CLIPBOARD_TEXT",
    dialog = "_NET_WM_WINDOW_TYPE_DIALOG",
    utility = "_NET_WM_WINDOW_TYPE_UTILITY",
    wm_selection = "WM_S0",
    manager = "MANAGER",
    check = "_NET_SUPPORTING_WM_CHECK",
    supported = "_NET_SUPPORTED",
    class = "WM_CLASS",
    name = "WM_NAME",
    net_name = "_NET_WM_NAME",
    utf8 = "UTF8_STRING",
    protocols = "WM_PROTOCOLS",
    hints = "WM_HINTS",
    normal_hints = "WM_NORMAL_HINTS",
    size_hints = "WM_SIZE_HINTS",
    transient = "WM_TRANSIENT_FOR",
    window_type = "_NET_WM_WINDOW_TYPE",
    state = "_NET_WM_STATE",
    pid = "_NET_WM_PID",
    motif = "_MOTIF_WM_HINTS",
    delete = "WM_DELETE_WINDOW",
    take_focus = "WM_TAKE_FOCUS",
    active = "_NET_ACTIVE_WINDOW",
    moveresize = "_NET_WM_MOVERESIZE",
    max_horz = "_NET_WM_STATE_MAXIMIZED_HORZ",
    max_vert = "_NET_WM_STATE_MAXIMIZED_VERT",
    fullscreen = "_NET_WM_STATE_FULLSCREEN",
    surface_id = "WL_SURFACE_ID",
    surface_serial = "WL_SURFACE_SERIAL",
}

impl Atoms {
    /// Select root redirection first and check for Access. Verify ownership with
    /// the returned GetSelectionOwner sequence before announcing MANAGER.
    pub fn acquire(&self, c: &mut Connection, owner: u32, time: u32) -> Sequence {
        c.set_selection_owner(owner, self.wm_selection, time)?;
        c.get_selection_owner(self.wm_selection)
    }

    pub fn announce(&self, c: &mut Connection, root: u32, owner: u32, time: u32) -> Sequence {
        c.client_message(
            root,
            1 << 17,
            root,
            self.manager,
            [time, self.wm_selection, owner, 0, 0],
        )
    }

    pub fn publish(
        &self,
        c: &mut Connection,
        root: u32,
        owner: u32,
        name: &str,
        supported: &[u32],
    ) -> Sequence {
        for w in [root, owner] {
            c.change_property(w, self.check, 33, 32, &owner.to_le_bytes())?;
        }
        c.change_property(owner, self.net_name, self.utf8, 8, name.as_bytes())?;
        let data: Vec<_> = supported.iter().flat_map(|x| x.to_le_bytes()).collect();
        c.change_property(root, self.supported, 4, 32, &data)
    }

    pub fn set_active(&self, c: &mut Connection, root: u32, w: u32) -> Sequence {
        c.change_property(root, self.active, 33, 32, &w.to_le_bytes())
    }

    /// Supply the current state list and reusable scratch space to preserve other states.
    pub fn set_fullscreen(
        &self,
        c: &mut Connection,
        w: u32,
        current: &[u32],
        on: bool,
        scratch: &mut Vec<u8>,
    ) -> Sequence {
        scratch.clear();
        for &a in current {
            if a != self.fullscreen {
                scratch.extend(a.to_le_bytes())
            }
        }
        if on {
            scratch.extend(self.fullscreen.to_le_bytes())
        }
        c.change_property(w, self.state, 4, 32, scratch)
    }

    pub fn fullscreen_request(&self, e: Event, current: bool) -> Option<(u32, bool)> {
        if let Event::ClientMessage {
            window,
            kind,
            format: 32,
            data,
        } = e
            && kind == self.state
            && data[1..3].contains(&self.fullscreen)
        {
            Some((
                window,
                match data[0] {
                    0 => false,
                    1 => true,
                    2 => !current,
                    _ => return None,
                },
            ))
        } else {
            None
        }
    }

    pub fn delete_window(&self, c: &mut Connection, w: u32, time: u32) -> Sequence {
        c.client_message(w, 0, w, self.protocols, [self.delete, time, 0, 0, 0])
    }

    pub fn take_focus(&self, c: &mut Connection, w: u32, time: u32) -> Sequence {
        c.client_message(w, 0, w, self.protocols, [self.take_focus, time, 0, 0, 0])
    }

    pub fn surface_id(&self, e: Event) -> Option<(u32, u32)> {
        match e {
            Event::ClientMessage {
                window,
                kind,
                format: 32,
                data,
            } if kind == self.surface_id => Some((window, data[0])),
            _ => None,
        }
    }

    /// xwayland-shell-v1 sends serial_lo and serial_hi in a ClientMessage.
    pub fn surface_serial_message(&self, event: Event) -> Option<(u32, u64)> {
        if let Event::ClientMessage {
            window,
            kind,
            format: 32,
            data,
        } = event
            && kind == self.surface_serial
        {
            let serial = u64::from(data[0]) | (u64::from(data[1]) << 32);
            return (serial != 0).then_some((window, serial));
        }
        None
    }

    pub fn surface_serial(&self, p: &Property<'_>) -> Option<u64> {
        if p.kind != 6 || p.format != 32 || p.remaining != 0 {
            return None;
        }
        Some(u64::from_le_bytes(p.data.try_into().ok()?))
    }

    /// Read a named metadata property. Use Property::words for hints, atom lists,
    /// TRANSIENT_FOR and PID, Property::class for WM_CLASS, or data for titles.
    pub fn read(&self, c: &mut Connection, w: u32, atom: u32) -> Sequence {
        c.get_property(w, atom, 0, 0, 16384, false)
    }
}

impl<'a> Property<'a> {
    pub fn words(&self) -> Option<impl Iterator<Item = u32> + 'a> {
        (self.format == 32).then(|| self.data.as_chunks::<4>().0.iter().map(|b| word(b, 0)))
    }

    pub fn class(&self) -> Option<(&'a [u8], &'a [u8])> {
        if self.kind != 31 || self.format != 8 {
            return None;
        }
        let mut parts = self.data.split(|b| *b == 0);
        Some((parts.next()?, parts.next()?))
    }
}

/// Format-32 list in wire byte order. Iterate without copying or alignment requirements.
#[derive(Clone, Copy, Debug)]
pub struct Words<'a>(&'a [u8]);
impl Words<'_> {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = u32> + '_ {
        self.0.as_chunks::<4>().0.iter().map(|bytes| word(bytes, 0))
    }
}

#[derive(Debug)]
pub enum Metadata<'a> {
    Class {
        instance: &'a [u8],
        class: &'a [u8],
    },
    Title {
        encoding: u32,
        bytes: &'a [u8],
    },
    Protocols(Words<'a>),
    WindowTypes(Words<'a>),
    States(Words<'a>),
    Pid(u32),
    TransientFor(u32),
    Hints {
        flags: u32,
        input: bool,
        initial_state: u32,
        icon_pixmap: u32,
        icon_window: u32,
        icon_position: (i32, i32),
        icon_mask: u32,
        window_group: Option<u32>,
    },
    NormalHints {
        flags: u32,
        minimum: (i32, i32),
        maximum: (i32, i32),
        increment: (i32, i32),
        min_aspect: (i32, i32),
        max_aspect: (i32, i32),
        base: Option<(i32, i32)>,
        gravity: Option<u32>,
    },
    MotifHints {
        flags: u32,
        functions: u32,
        decorations: u32,
        input_mode: i32,
        status: u32,
    },
}

impl Atoms {
    /// Decode a complete metadata property. ICCCM flags determine which hint fields apply.
    pub fn metadata<'a>(&self, atom: u32, p: &Property<'a>) -> Option<Metadata<'a>> {
        if p.remaining != 0 || p.kind == 0 {
            return None;
        }
        if atom == self.class {
            let (instance, class) = p.class()?;
            return Some(Metadata::Class { instance, class });
        }
        if (atom == self.name || (atom == self.net_name && p.kind == self.utf8)) && p.format == 8 {
            return Some(Metadata::Title {
                encoding: p.kind,
                bytes: p.data,
            });
        }
        if p.format != 32 {
            return None;
        }
        let len = p.data.len() / 4;
        let v = |index: usize| word(p.data, index * 4);
        let pair = |index| (v(index) as i32, v(index + 1) as i32);
        let list = Words(p.data);
        Some(match atom {
            a if a == self.protocols && p.kind == 4 => Metadata::Protocols(list),
            a if a == self.window_type && p.kind == 4 => Metadata::WindowTypes(list),
            a if a == self.state && p.kind == 4 => Metadata::States(list),
            a if a == self.pid && p.kind == 6 && len == 1 => Metadata::Pid(v(0)),
            a if a == self.transient && p.kind == 33 && len == 1 => Metadata::TransientFor(v(0)),
            a if a == self.hints && p.kind == self.hints && len >= 8 => Metadata::Hints {
                flags: v(0),
                input: v(1) != 0,
                initial_state: v(2),
                icon_pixmap: v(3),
                icon_window: v(4),
                icon_position: pair(5),
                icon_mask: v(7),
                window_group: (len >= 9).then(|| v(8)),
            },
            a if a == self.normal_hints && p.kind == self.size_hints && len >= 15 => {
                Metadata::NormalHints {
                    flags: v(0),
                    minimum: pair(5),
                    maximum: pair(7),
                    increment: pair(9),
                    min_aspect: pair(11),
                    max_aspect: pair(13),
                    base: (len >= 17).then(|| pair(15)),
                    gravity: (len >= 18).then(|| v(17)),
                }
            }
            a if a == self.motif && p.kind == self.motif && len >= 5 => Metadata::MotifHints {
                flags: v(0),
                functions: v(1),
                decorations: v(2),
                input_mode: v(3) as i32,
                status: v(4),
            },
            _ => return None,
        })
    }
}
