use super::*;

mod decode;
pub(super) use decode::decode;

#[derive(Debug, Clone, Copy)]
pub struct Geometry {
    pub x: i16,
    pub y: i16,
    pub width: u16,
    pub height: u16,
    pub border: u16,
}

fn geometry(bytes: &[u8], offset: usize) -> Geometry {
    Geometry {
        x: short(bytes, offset) as i16,
        y: short(bytes, offset + 2) as i16,
        width: short(bytes, offset + 4),
        height: short(bytes, offset + 6),
        border: short(bytes, offset + 8),
    }
}

/// Decoded X11 event. `event` is the window the event was selected on,
/// `window` the window it concerns; they differ for substructure events.
#[derive(Debug, Clone, Copy)]
pub enum Event {
    Button {
        window: u32,
        button: u8,
        pressed: bool,
        /// Pointer position relative to `window`.
        x: i16,
        y: i16,
    },
    Focus {
        window: u32,
        entered: bool,
    },
    Key {
        window: u32,
        code: u8,
        pressed: bool,
    },
    Motion {
        window: u32,
        /// Position relative to the X root.
        root_x: i16,
        root_y: i16,
    },
    Create {
        parent: u32,
        window: u32,
        geometry: Geometry,
        override_redirect: bool,
    },
    Destroy {
        event: u32,
        window: u32,
    },
    Unmap {
        event: u32,
        window: u32,
        from_configure: bool,
    },
    Map {
        event: u32,
        window: u32,
        override_redirect: bool,
    },
    MapRequest {
        parent: u32,
        window: u32,
    },
    Reparent {
        event: u32,
        window: u32,
        parent: u32,
        x: i16,
        y: i16,
        override_redirect: bool,
    },
    Configure {
        synthetic: bool,
        event: u32,
        window: u32,
        sibling: u32,
        geometry: Geometry,
        override_redirect: bool,
    },
    ConfigureRequest {
        parent: u32,
        window: u32,
        sibling: u32,
        geometry: Geometry,
        mask: u16,
        stack_mode: u8,
    },
    Property {
        window: u32,
        atom: u32,
        time: u32,
        deleted: bool,
    },
    SelectionClear {
        time: u32,
        owner: u32,
        selection: u32,
    },
    SelectionRequest {
        time: u32,
        owner: u32,
        requestor: u32,
        selection: u32,
        target: u32,
        property: u32,
    },
    SelectionNotify {
        time: u32,
        requestor: u32,
        selection: u32,
        target: u32,
        property: u32,
    },
    ClientMessage {
        window: u32,
        kind: u32,
        format: u8,
        data: [u32; 5],
    },
    SelectionOwner {
        subtype: u8,
        window: u32,
        owner: u32,
        selection: u32,
        time: u32,
        selection_time: u32,
    },
    Unknown(u8),
}

/// Reply packet matched to a request by `sequence`. Borrows the receive buffer.
#[derive(Debug)]
pub struct Reply<'a> {
    pub sequence: u16,
    bytes: &'a [u8],
}

/// Decoded GetProperty reply. `remaining` counts bytes beyond the returned `data`.
#[derive(Debug)]
pub struct Property<'a> {
    pub kind: u32,
    pub format: u8,
    pub remaining: u32,
    pub data: &'a [u8],
}

impl<'a> Reply<'a> {
    pub fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    pub fn id(&self) -> u32 {
        word(self.bytes, 8)
    }

    pub fn geometry(&self) -> Geometry {
        geometry(self.bytes, 12)
    }

    pub fn override_redirect(&self) -> bool {
        self.bytes[27] != 0
    }

    pub fn atom_name(&self) -> io::Result<&'a [u8]> {
        self.bytes
            .get(32..32 + short(self.bytes, 8) as usize)
            .ok_or_else(bad)
    }

    pub fn extension(&self) -> Option<Extension> {
        (self.bytes[8] != 0).then(|| Extension {
            opcode: self.bytes[9],
            first_event: self.bytes[10],
            first_error: self.bytes[11],
        })
    }

    pub fn property(&self) -> io::Result<Property<'a>> {
        let format = self.bytes[1];

        if !matches!(format, 0 | 8 | 16 | 32) {
            return Err(bad());
        }

        let data_len = (word(self.bytes, 16) as usize)
            .checked_mul(format as usize / 8)
            .ok_or_else(bad)?;

        Ok(Property {
            kind: self.id(),
            format,
            remaining: word(self.bytes, 12),
            data: self.bytes[32..].get(..data_len).ok_or_else(bad)?,
        })
    }
}

/// One unit read from the connection.
#[derive(Debug)]
pub enum Packet<'a> {
    Ready,
    Event(Event),
    Reply(Reply<'a>),
    Error {
        sequence: u16,
        code: u8,
        value: u32,
        major: u8,
        minor: u16,
    },
}
