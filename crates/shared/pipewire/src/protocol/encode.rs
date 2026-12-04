//! Client-to-daemon messages and their encoder
//! (`*_marshal_*` methods in
//! `src/modules/module-protocol-native/protocol-native.c` and
//! `src/modules/module-client-node/protocol-native.c`).

use super::node_methods::{self, BufferData, NodeInfo, PortInfo};
use super::opcode::{client_method, client_node_method, core_method, registry_method};
use super::{CLIENT_ID, CORE_ID, Direction};
use crate::Result;
use crate::frame::{SEQ_MASK, begin_message, end_message};
use crate::pod::{Builder, Pod};

/// `SPA_ASYNC_BIT` (`spa/include/spa/utils/result.h`).
const ASYNC_BIT: u32 = 1 << 30;

/// Properties as `(key, value)` pairs, written as a dict.
pub type Props<'a> = &'a [(&'a str, &'a str)];

/// A message the client sends. Core and Client methods go to the fixed
/// core and client objects; the others name their target object.
#[derive(Clone, Copy, Debug)]
pub enum ClientMessage<'a> {
    /// Core Hello; first message on a connection.
    Hello { version: u32 },
    /// Core Sync; the daemon answers with Core Done carrying `id` and
    /// [`Sent::done_seq`].
    Sync { id: u32 },
    /// Core Pong answering Ping.
    Pong { id: u32, seq: i32 },
    /// Core Error: report `res` (negative errno) on object `id`.
    Error {
        id: u32,
        seq: i32,
        res: i32,
        message: &'a str,
    },
    /// Core GetRegistry creating registry proxy `new_id`.
    GetRegistry { version: u32, new_id: u32 },
    /// Core CreateObject creating proxy `new_id` from a factory.
    CreateObject {
        factory_name: &'a str,
        interface_type: &'a str,
        version: u32,
        props: Props<'a>,
        new_id: u32,
    },
    /// Core Destroy of proxy `id`.
    Destroy { id: u32 },
    /// Client UpdateProperties.
    UpdateProperties { props: Props<'a> },
    /// Registry Bind of global `global_id` to proxy `new_id`.
    Bind {
        registry: u32,
        global_id: u32,
        interface_type: &'a str,
        version: u32,
        new_id: u32,
    },
    /// ClientNode GetNode creating node proxy `new_id`.
    GetNode {
        node: u32,
        version: u32,
        new_id: u32,
    },
    /// ClientNode Update; `change_mask` holds
    /// [`super::flags::node_update`] bits.
    NodeUpdate {
        node: u32,
        change_mask: u32,
        params: &'a [Pod<'a>],
        info: Option<&'a NodeInfo<'a>>,
    },
    /// ClientNode PortUpdate; `change_mask` holds
    /// [`super::flags::port_update`] bits.
    PortUpdate {
        node: u32,
        direction: Direction,
        port_id: u32,
        change_mask: u32,
        params: &'a [Pod<'a>],
        info: Option<&'a PortInfo<'a>>,
    },
    /// ClientNode SetActive.
    SetActive { node: u32, active: bool },
    /// ClientNode Event with a node event object.
    NodeEvent { node: u32, event: Pod<'a> },
    /// ClientNode PortBuffers: producer-allocated buffers answering
    /// PortUseBuffers with the alloc flag; one slice of planes per buffer.
    PortBuffers {
        node: u32,
        direction: Direction,
        port_id: u32,
        mix_id: u32,
        buffers: &'a [&'a [BufferData]],
    },
}

/// Result of [`Encoder::encode`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    /// Header sequence number of the message.
    pub seq: u32,
    /// Fds to attach, in index order: the caller's fds `0..n_fds` for
    /// this message.
    pub n_fds: u32,
}

impl Sent {
    /// Value the daemon echoes in Core Done for a Sync
    /// (`SPA_RESULT_RETURN_ASYNC(seq)`).
    pub fn done_seq(&self) -> i32 {
        async_seq(self.seq)
    }
}

/// Numbers and encodes client messages, header included.
///
/// Sequence numbers start at 0 and wrap at [`SEQ_MASK`], as libpipewire's
/// connection does.
#[derive(Clone, Debug, Default)]
pub struct Encoder {
    seq: u32,
}

impl Encoder {
    /// Encoder whose first message gets sequence number 0.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends `message` with its 16-byte header to `out`. On error `out`
    /// is left as it was and the sequence number is not consumed.
    pub fn encode(&mut self, out: &mut Vec<u8>, message: &ClientMessage<'_>) -> Result<Sent> {
        let rollback = out.len();
        let seq = self.seq;
        let (object_id, opcode) = target(message);
        let start = begin_message(out, object_id, opcode, seq);

        let mut builder = Builder::new(out);
        let n_fds = write_payload(&mut builder, message, seq);
        // A payload error comes first: it explains any frame left open.
        let written = n_fds.and_then(|n_fds| builder.finish().map(|()| n_fds));

        let n_fds = match written {
            Ok(n_fds) => n_fds,
            Err(error) => {
                out.truncate(rollback);
                return Err(error);
            }
        };

        end_message(out, start, n_fds)?;
        self.seq = (seq + 1) & SEQ_MASK;

        Ok(Sent { seq, n_fds })
    }
}

/// `SPA_RESULT_RETURN_ASYNC(seq)`.
fn async_seq(seq: u32) -> i32 {
    (ASYNC_BIT | (seq & SEQ_MASK)) as i32
}

/// Object id and opcode a message is sent to.
fn target(message: &ClientMessage<'_>) -> (u32, u8) {
    match *message {
        ClientMessage::Hello { .. } => (CORE_ID, core_method::HELLO),
        ClientMessage::Sync { .. } => (CORE_ID, core_method::SYNC),
        ClientMessage::Pong { .. } => (CORE_ID, core_method::PONG),
        ClientMessage::Error { .. } => (CORE_ID, core_method::ERROR),
        ClientMessage::GetRegistry { .. } => (CORE_ID, core_method::GET_REGISTRY),
        ClientMessage::CreateObject { .. } => (CORE_ID, core_method::CREATE_OBJECT),
        ClientMessage::Destroy { .. } => (CORE_ID, core_method::DESTROY),
        ClientMessage::UpdateProperties { .. } => (CLIENT_ID, client_method::UPDATE_PROPERTIES),
        ClientMessage::Bind { registry, .. } => (registry, registry_method::BIND),
        ClientMessage::GetNode { node, .. } => (node, client_node_method::GET_NODE),
        ClientMessage::NodeUpdate { node, .. } => (node, client_node_method::UPDATE),
        ClientMessage::PortUpdate { node, .. } => (node, client_node_method::PORT_UPDATE),
        ClientMessage::SetActive { node, .. } => (node, client_node_method::SET_ACTIVE),
        ClientMessage::NodeEvent { node, .. } => (node, client_node_method::EVENT),
        ClientMessage::PortBuffers { node, .. } => (node, client_node_method::PORT_BUFFERS),
    }
}

/// Writes the payload Struct; returns the fds the message carries.
fn write_payload(
    builder: &mut Builder<'_>,
    message: &ClientMessage<'_>,
    header_seq: u32,
) -> Result<u32> {
    let frame = builder.push_struct();
    let mut n_fds = Ok(0);

    match *message {
        ClientMessage::Hello { version } => builder.int(version as i32),
        ClientMessage::Sync { id } => {
            builder.int(id as i32);
            builder.int(async_seq(header_seq));
        }
        ClientMessage::Pong { id, seq } => {
            builder.int(id as i32);
            builder.int(seq);
        }
        ClientMessage::Error {
            id,
            seq,
            res,
            message,
        } => {
            builder.int(id as i32);
            builder.int(seq);
            builder.int(res);
            builder.string(message);
        }
        ClientMessage::GetRegistry { version, new_id } => {
            builder.int(version as i32);
            builder.int(new_id as i32);
        }
        ClientMessage::CreateObject {
            factory_name,
            interface_type,
            version,
            props,
            new_id,
        } => {
            builder.string(factory_name);
            builder.string(interface_type);
            builder.int(version as i32);
            builder.dict(props.iter().copied());
            builder.int(new_id as i32);
        }
        ClientMessage::Destroy { id } => builder.int(id as i32),
        ClientMessage::UpdateProperties { props } => builder.dict(props.iter().copied()),
        ClientMessage::Bind {
            global_id,
            interface_type,
            version,
            new_id,
            ..
        } => {
            builder.int(global_id as i32);
            builder.string(interface_type);
            builder.int(version as i32);
            builder.int(new_id as i32);
        }
        _ => n_fds = node_methods::write(builder, message),
    }

    builder.pop(frame);
    n_fds
}
