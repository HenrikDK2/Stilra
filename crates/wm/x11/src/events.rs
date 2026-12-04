use super::*;
#[derive(Debug, Clone, Copy)]
pub struct Geometry {
    pub x: i16,
    pub y: i16,
    pub width: u16,
    pub height: u16,
    pub border: u16,
}
fn geometry(b: &[u8], i: usize) -> Geometry {
    Geometry {
        x: short(b, i) as i16,
        y: short(b, i + 2) as i16,
        width: short(b, i + 4),
        height: short(b, i + 6),
        border: short(b, i + 8),
    }
}
#[derive(Debug, Clone, Copy)]
pub enum Event {
    Button {
        window: u32,
        button: u8,
        pressed: bool,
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
#[derive(Debug)]
pub struct Reply<'a> {
    pub sequence: u16,
    bytes: &'a [u8],
}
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
        let n = (word(self.bytes, 16) as usize)
            .checked_mul(format as usize / 8)
            .ok_or_else(bad)?;
        Ok(Property {
            kind: self.id(),
            format,
            remaining: word(self.bytes, 12),
            data: self.bytes[32..].get(..n).ok_or_else(bad)?,
        })
    }
}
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
pub(super) fn decode(b: &[u8], fixes: Option<u8>) -> Packet<'_> {
    let tag = b[0] & 127;
    let w = |i| word(b, i);
    let sequence = short(b, 2);
    let event = w(4);
    let window = w(8);
    Packet::Event(match tag {
        0 => {
            return Packet::Error {
                sequence,
                code: b[1],
                value: event,
                major: b[10],
                minor: short(b, 8),
            };
        }
        1 => return Packet::Reply(Reply { sequence, bytes: b }),
        2 | 3 => Event::Key {
            window: w(12),
            code: b[1],
            pressed: tag == 2,
        },
        4 | 5 => Event::Button {
            window: w(12),
            button: b[1],
            pressed: tag == 4,
        },
        9 | 10 => Event::Focus {
            window: event,
            entered: tag == 9,
        },
        16 => Event::Create {
            parent: event,
            window,
            geometry: geometry(b, 12),
            override_redirect: b[22] != 0,
        },
        17 => Event::Destroy { event, window },
        18 => Event::Unmap {
            event,
            window,
            from_configure: b[12] != 0,
        },
        19 => Event::Map {
            event,
            window,
            override_redirect: b[12] != 0,
        },
        20 => Event::MapRequest {
            parent: event,
            window,
        },
        21 => Event::Reparent {
            event,
            window,
            parent: w(12),
            x: short(b, 16) as i16,
            y: short(b, 18) as i16,
            override_redirect: b[20] != 0,
        },
        22 => Event::Configure {
            synthetic: b[0] & 128 != 0,
            event,
            window,
            sibling: w(12),
            geometry: geometry(b, 16),
            override_redirect: b[26] != 0,
        },
        23 => Event::ConfigureRequest {
            parent: event,
            window,
            sibling: w(12),
            geometry: geometry(b, 16),
            mask: short(b, 26),
            stack_mode: b[1],
        },
        28 => Event::Property {
            window: event,
            atom: window,
            time: w(12),
            deleted: b[16] != 0,
        },
        29 => Event::SelectionClear {
            time: event,
            owner: window,
            selection: w(12),
        },
        30 => Event::SelectionRequest {
            time: event,
            owner: window,
            requestor: w(12),
            selection: w(16),
            target: w(20),
            property: w(24),
        },
        31 => Event::SelectionNotify {
            time: event,
            requestor: window,
            selection: w(12),
            target: w(16),
            property: w(20),
        },
        33 => Event::ClientMessage {
            window: event,
            kind: window,
            format: b[1],
            data: std::array::from_fn(|i| w(12 + 4 * i)),
        },
        n if Some(n) == fixes => Event::SelectionOwner {
            subtype: b[1],
            window: event,
            owner: window,
            selection: w(12),
            time: w(16),
            selection_time: w(20),
        },
        n => Event::Unknown(n),
    })
}
