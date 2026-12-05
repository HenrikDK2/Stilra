//! What the portal sent the fake daemon, decoded from the client-side
//! wire format (`*_marshal_*` of core, client and client-node methods).
use stilra_pipewire::{
    frame::MessageHeader,
    node::NODE_ID,
    pod::{Builder, Fields, Fraction, Object, Pod, Rectangle, ids},
    protocol::opcode::{client_method, client_node_method, core_method},
};

use std::os::fd::OwnedFd;

const CORE_ID: u32 = 0;
const CLIENT_ID: u32 = 1;

/// Index of the maximum in a Range choice (default, min, max).
const RANGE_MAX: usize = 2;

pub type Props = Vec<(String, String)>;

/// One plane of a PortBuffers buffer; `fd` arrived via `SCM_RIGHTS`.
#[derive(Debug)]
pub struct BufferPlane {
    pub fd: OwnedFd,
    /// `abi::data_type` value.
    pub data_type: u32,
    /// `abi::data_flag` bits.
    pub flags: u32,
    pub map_offset: u32,
    pub max_size: u32,
}

/// Param pods of an Update or PortUpdate, re-encoded standalone.
#[derive(Clone, Debug, Default)]
pub struct Params(pub Vec<Vec<u8>>);

impl Params {
    pub fn objects(&self) -> Vec<Object<'_>> {
        self.0
            .iter()
            .map(|bytes| Pod::parse(bytes).unwrap().as_object().unwrap())
            .collect()
    }

    fn with_id(&self, param_id: u32) -> Option<Object<'_>> {
        self.objects()
            .into_iter()
            .find(|object| object.id() == param_id)
    }

    /// A fixed Format param is present (the answer to PortSetParam).
    pub fn has_format(&self) -> bool {
        self.with_id(ids::param::FORMAT).is_some()
    }

    /// Any EnumFormat param is present.
    pub fn has_enum_format(&self) -> bool {
        self.with_id(ids::param::ENUM_FORMAT).is_some()
    }

    /// Largest size of the first EnumFormat.
    pub fn max_size(&self) -> Option<Rectangle> {
        let value = self.enum_format_value(ids::format::VIDEO_SIZE)?;

        range_max(value).as_rectangle().ok()
    }

    /// SPA video format ids of the first EnumFormat, default first.
    pub fn format_ids(&self) -> Vec<u32> {
        let Some(value) = self.enum_format_value(ids::format::VIDEO_FORMAT) else {
            return Vec::new();
        };

        match value.as_choice() {
            Ok(choice) => choice
                .values()
                .skip(1)
                .map(|element| element.as_id().unwrap())
                .collect(),
            Err(_) => vec![value.as_id().unwrap()],
        }
    }

    /// Largest maxFramerate of the first EnumFormat.
    pub fn max_framerate(&self) -> Option<Fraction> {
        let value = self.enum_format_value(ids::format::VIDEO_MAX_FRAMERATE)?;

        range_max(value).as_fraction().ok()
    }

    fn enum_format_value(&self, key: u32) -> Option<Pod<'_>> {
        let object = self.with_id(ids::param::ENUM_FORMAT)?;

        Some(object.find(key)?.value)
    }
}

/// The value itself, or the maximum of a Range choice.
fn range_max(value: Pod<'_>) -> Pod<'_> {
    match value.as_choice() {
        Ok(choice) => choice.values().nth(RANGE_MAX).expect("range choice"),
        Err(_) => value,
    }
}

/// One client message.
#[derive(Debug)]
pub enum ClientRecord {
    Hello {
        version: u32,
    },
    Sync {
        id: u32,
        seq: i32,
    },
    Pong {
        id: u32,
        seq: i32,
    },
    CreateObject {
        factory: String,
        interface: String,
        version: u32,
        props: Props,
        new_id: u32,
    },
    Destroy {
        id: u32,
    },
    UpdateProperties {
        props: Props,
    },
    NodeUpdate {
        change_mask: u32,
        params: Params,
    },
    PortUpdate {
        change_mask: u32,
        params: Params,
    },
    SetActive {
        active: bool,
    },
    /// Planes per buffer, in buffer id order.
    PortBuffers {
        mix_id: u32,
        buffers: Vec<Vec<BufferPlane>>,
    },
    Other {
        object_id: u32,
        opcode: u8,
    },
}

/// Decodes one message; `fds` are the fds its header claims, in order.
pub fn decode(header: &MessageHeader, payload: &[u8], fds: Vec<OwnedFd>) -> ClientRecord {
    let (body, _footer) = Pod::parse_prefix(payload).unwrap();
    let mut fields = body.as_struct().unwrap();

    match (header.object_id, header.opcode) {
        (CORE_ID, core_method::HELLO) => ClientRecord::Hello {
            version: next_u32(&mut fields),
        },
        (CORE_ID, core_method::SYNC) => ClientRecord::Sync {
            id: next_u32(&mut fields),
            seq: fields.next_int().unwrap(),
        },
        (CORE_ID, core_method::PONG) => ClientRecord::Pong {
            id: next_u32(&mut fields),
            seq: fields.next_int().unwrap(),
        },
        (CORE_ID, core_method::CREATE_OBJECT) => create_object(&mut fields),
        (CORE_ID, core_method::DESTROY) => ClientRecord::Destroy {
            id: next_u32(&mut fields),
        },
        (CLIENT_ID, client_method::UPDATE_PROPERTIES) => ClientRecord::UpdateProperties {
            props: next_props(&mut fields),
        },
        (NODE_ID, client_node_method::UPDATE) => ClientRecord::NodeUpdate {
            change_mask: next_u32(&mut fields),
            params: next_params(&mut fields),
        },
        (NODE_ID, client_node_method::PORT_UPDATE) => port_update(&mut fields),
        (NODE_ID, client_node_method::SET_ACTIVE) => ClientRecord::SetActive {
            active: fields.next_bool().unwrap(),
        },
        (NODE_ID, client_node_method::PORT_BUFFERS) => port_buffers(&mut fields, fds),
        (object_id, opcode) => ClientRecord::Other { object_id, opcode },
    }
}

fn next_u32(fields: &mut Fields<'_>) -> u32 {
    fields.next_int().unwrap() as u32
}

/// A dict wrapped in its own Struct (`push_dict`).
fn next_props(fields: &mut Fields<'_>) -> Props {
    let dict = fields.next_struct().unwrap().next_dict().unwrap();

    dict.iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

/// Int count, then each param pod.
fn next_params(fields: &mut Fields<'_>) -> Params {
    let count = fields.next_int().unwrap();
    let pods = (0..count)
        .map(|_| {
            let pod = fields.next_pod().unwrap();
            let mut bytes = Vec::new();
            let mut builder = Builder::new(&mut bytes);

            builder.pod(pod);
            builder.finish().unwrap();

            bytes
        })
        .collect();

    Params(pods)
}

fn create_object(fields: &mut Fields<'_>) -> ClientRecord {
    ClientRecord::CreateObject {
        factory: fields.next_string().unwrap().to_owned(),
        interface: fields.next_string().unwrap().to_owned(),
        version: next_u32(fields),
        props: next_props(fields),
        new_id: next_u32(fields),
    }
}

/// Direction and port id (always output port 0) precede the change mask.
fn port_update(fields: &mut Fields<'_>) -> ClientRecord {
    let _direction = fields.next_int().unwrap();
    let _port_id = fields.next_int().unwrap();

    ClientRecord::PortUpdate {
        change_mask: next_u32(fields),
        params: next_params(fields),
    }
}

/// Per buffer: Int n_datas; per data: Id type, Fd index, Int flags,
/// Int mapoffset, Int maxsize. Planes sharing an fd get duplicates.
fn port_buffers(fields: &mut Fields<'_>, fds: Vec<OwnedFd>) -> ClientRecord {
    let _direction = fields.next_int().unwrap();
    let _port_id = fields.next_int().unwrap();
    let mix_id = next_u32(fields);
    let count = fields.next_int().unwrap();
    let mut buffers = Vec::new();

    for _ in 0..count {
        let planes = fields.next_int().unwrap();
        let mut buffer = Vec::new();

        for _ in 0..planes {
            let data_type = fields.next_id().unwrap();
            let fd_index = fields.next_fd().unwrap() as usize;

            buffer.push(BufferPlane {
                fd: fds[fd_index].try_clone().unwrap(),
                data_type,
                flags: next_u32(fields),
                map_offset: next_u32(fields),
                max_size: next_u32(fields),
            });
        }

        buffers.push(buffer);
    }

    ClientRecord::PortBuffers { mix_id, buffers }
}
