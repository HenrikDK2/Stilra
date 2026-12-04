//! Daemon-to-client messages with the field order of libpipewire 1.6.11's
//! `*_marshal_*` functions (adapted from the `shared-pipewire` client-node
//! tests). Fd fields are indices into the fds sent with the message.
use shared_pipewire::{
    abi::{activation, data_type, io_type, position},
    frame::{begin_message, end_message},
    node::{NODE_ID, VideoFormat},
    pod::{Builder, Fraction, Rectangle, ids},
    protocol::{
        ID_INVALID,
        flags::mem,
        opcode::{client_node_event, core_event},
    },
};

/// Core proxy id.
const CORE_ID: u32 = 0;

/// Header sequence of every daemon message; clients only echo it in
/// errors.
const DAEMON_SEQ: u32 = 7;

/// `SPA_DIRECTION_OUTPUT` and the node's only port.
const OUTPUT: u32 = 1;
const PORT_ID: u32 = 0;

/// Flags the daemon sends with a mappable memfd block.
const MEM_FLAGS: u32 = mem::READABLE | mem::WRITABLE | mem::MAP;

/// Frames a payload Struct written by `write`.
fn message(object_id: u32, opcode: u8, n_fds: u32, write: impl FnOnce(&mut Builder)) -> Vec<u8> {
    let mut out = Vec::new();
    let start = begin_message(&mut out, object_id, opcode, DAEMON_SEQ);
    let mut builder = Builder::new(&mut out);

    let fields = builder.push_struct();
    write(&mut builder);
    builder.pop(fields);
    builder.finish().unwrap();

    end_message(&mut out, start, n_fds).unwrap();

    out
}

fn int(builder: &mut Builder, value: u32) {
    builder.int(value as i32);
}

pub fn core_info(version: &str) -> Vec<u8> {
    message(CORE_ID, core_event::INFO, 0, |builder| {
        int(builder, 0);
        int(builder, 0x1234);
        builder.string("user");
        builder.string("host");
        builder.string(version);
        builder.string("pipewire-0");
        builder.long(0x1f);
        builder.dict([("core.name", "pipewire-0")]);
    })
}

/// Core BoundProps for proxy `id`, as `pw_resource_set_bound_id` sends it
/// to a core v4 client.
pub fn bound_props(id: u32, global_id: u32, props: &[(&str, &str)]) -> Vec<u8> {
    message(CORE_ID, core_event::BOUND_PROPS, 0, |builder| {
        int(builder, id);
        int(builder, global_id);
        builder.dict(props.iter().copied());
    })
}

/// Core Done answering a Sync.
pub fn done(id: u32, seq: i32) -> Vec<u8> {
    message(CORE_ID, core_event::DONE, 0, |builder| {
        int(builder, id);
        builder.int(seq);
    })
}

/// Core AddMem of a memfd block; carries one fd.
pub fn add_mem(mem_id: u32) -> Vec<u8> {
    message(CORE_ID, core_event::ADD_MEM, 1, |builder| {
        int(builder, mem_id);
        builder.id(data_type::MEM_FD);
        builder.fd(0);
        int(builder, MEM_FLAGS);
    })
}

/// Transport: fd 0 the node waits on, fd 1 wakes the daemon.
pub fn transport(mem_id: u32, offset: u32) -> Vec<u8> {
    message(NODE_ID, client_node_event::TRANSPORT, 2, |builder| {
        builder.fd(0);
        builder.fd(1);
        int(builder, mem_id);
        int(builder, offset);
        int(builder, activation::SIZE as u32);
    })
}

/// SetActivation of peer `node_id` with its eventfd as fd 0.
pub fn set_activation(node_id: u32, mem_id: u32, offset: u32) -> Vec<u8> {
    message(NODE_ID, client_node_event::SET_ACTIVATION, 1, |builder| {
        int(builder, node_id);
        builder.fd(0);
        int(builder, mem_id);
        int(builder, offset);
        int(builder, activation::SIZE as u32);
    })
}

/// SetActivation removing peer `node_id` (`node_peer_removed`).
pub fn remove_activation(node_id: u32) -> Vec<u8> {
    message(NODE_ID, client_node_event::SET_ACTIVATION, 0, |builder| {
        int(builder, node_id);
        builder.fd(-1);
        int(builder, ID_INVALID);
        int(builder, 0);
        int(builder, 0);
    })
}

/// PortSetMixInfo; `peer_id` [`ID_INVALID`] removes the mix.
pub fn mix_info(mix_id: u32, peer_id: u32) -> Vec<u8> {
    message(
        NODE_ID,
        client_node_event::PORT_SET_MIX_INFO,
        0,
        |builder| {
            int(builder, OUTPUT);
            int(builder, PORT_ID);
            int(builder, mix_id);
            int(builder, peer_id);
            builder.dict([("link.id", "70")]);
        },
    )
}

/// PortSetIo of the mix's `spa_io_buffers`.
pub fn port_set_io(mix_id: u32, mem_id: u32, offset: u32) -> Vec<u8> {
    message(NODE_ID, client_node_event::PORT_SET_IO, 0, |builder| {
        int(builder, OUTPUT);
        int(builder, PORT_ID);
        int(builder, mix_id);
        builder.id(io_type::BUFFERS);
        int(builder, mem_id);
        int(builder, offset);
        int(builder, shared_pipewire::abi::io_buffers::SIZE as u32);
    })
}

/// Node SetIo of the `spa_io_position` at `offset` in `mem_id`.
pub fn set_position_io(mem_id: u32, offset: u32) -> Vec<u8> {
    message(NODE_ID, client_node_event::SET_IO, 0, |builder| {
        builder.id(io_type::POSITION);
        int(builder, mem_id);
        int(builder, offset);
        int(builder, position::SIZE as u32);
    })
}

/// Node command object, as `SPA_NODE_COMMAND_INIT(id)` builds it.
pub fn command(command_id: u32) -> Vec<u8> {
    message(NODE_ID, client_node_event::COMMAND, 0, |builder| {
        let frame = builder.push_object(ids::object_type::COMMAND_NODE, command_id);

        builder.pop(frame);
    })
}

/// PortSetParam(Format): a fixed video/raw format, or `None` to clear.
pub fn port_format(format: Option<(VideoFormat, Rectangle)>) -> Vec<u8> {
    message(NODE_ID, client_node_event::PORT_SET_PARAM, 0, |builder| {
        int(builder, OUTPUT);
        int(builder, PORT_ID);
        builder.id(ids::param::FORMAT);
        int(builder, 0);

        match format {
            Some((format, size)) => video_format(builder, format, size),
            None => builder.none(),
        }
    })
}

/// Format object: video/raw, `format`, `size`, variable framerate.
fn video_format(builder: &mut Builder, format: VideoFormat, size: Rectangle) {
    let frame = builder.push_object(ids::object_type::FORMAT, ids::param::FORMAT);

    builder.prop(ids::format::MEDIA_TYPE, 0);
    builder.id(ids::media_type::VIDEO);
    builder.prop(ids::format::MEDIA_SUBTYPE, 0);
    builder.id(ids::media_subtype::RAW);
    builder.prop(ids::format::VIDEO_FORMAT, 0);
    builder.id(format.spa_id());
    builder.prop(ids::format::VIDEO_SIZE, 0);
    builder.rectangle(size);
    builder.prop(ids::format::VIDEO_FRAMERATE, 0);
    builder.fraction(Fraction { num: 0, denom: 1 });
    builder.pop(frame);
}

/// One buffer skeleton in the buffer block: metas back to back, then
/// one `spa_chunk`.
pub struct Skeleton<'a> {
    pub mem_id: u32,
    pub size: u32,
    /// `(meta type, size)` pairs.
    pub metas: &'a [(u32, u32)],
}

/// PortUseBuffers for mix [`ID_INVALID`] (output ports share buffers):
/// `count` skeletons, one data each carrying the dataType mask as the
/// daemon does with the alloc flag.
pub fn use_buffers(count: u32, flags: u32, skeleton: &Skeleton<'_>) -> Vec<u8> {
    let data_types = (1 << data_type::MEM_FD) | (1 << data_type::DMA_BUF);

    message(NODE_ID, client_node_event::PORT_USE_BUFFERS, 0, |builder| {
        int(builder, OUTPUT);
        int(builder, PORT_ID);
        int(builder, ID_INVALID);
        int(builder, flags);
        int(builder, count);

        for index in 0..count {
            int(builder, skeleton.mem_id);
            int(builder, index * skeleton.size);
            int(builder, skeleton.size);
            int(builder, skeleton.metas.len() as u32);

            for (meta_type, size) in skeleton.metas {
                builder.id(*meta_type);
                int(builder, *size);
            }

            int(builder, 1);
            builder.id(data_types);
            int(builder, ID_INVALID);
            int(builder, 0);
            int(builder, 0);
            int(builder, 0);
        }
    })
}
