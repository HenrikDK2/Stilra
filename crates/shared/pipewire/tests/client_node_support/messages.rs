//! Daemon-to-client messages as the daemon's `*_marshal_*` functions
//! write them, for scripting a client node.

use super::protocol_support::{self, int, message};
use super::{BUFFER_MEM, NODE_ID, REGISTRY_ID};
use shared_pipewire::abi::{activation, data_type, meta};
use shared_pipewire::node::VideoFormat;
use shared_pipewire::pod::{Builder, Fraction, Rectangle, ids};
use shared_pipewire::protocol::ID_INVALID;
use shared_pipewire::protocol::opcode::{client_node_event, core_event, registry_event};

pub fn core_info(version: &str) -> Vec<u8> {
    message(0, core_event::INFO, 0, |builder| {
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

pub fn global(id: u32, interface_type: &str, props: &[(&str, &str)]) -> Vec<u8> {
    message(REGISTRY_ID, registry_event::GLOBAL, 0, |builder| {
        int(builder, id);
        int(builder, 0o700);
        builder.string(interface_type);
        int(builder, 3);
        builder.dict(props.iter().copied());
    })
}

pub fn factory_global(version: &str) -> Vec<u8> {
    let props = [
        ("factory.name", "client-node"),
        ("factory.type.name", "PipeWire:Interface:ClientNode"),
        ("factory.type.version", version),
    ];

    global(9, "PipeWire:Interface:Factory", &props)
}

pub fn done(seq: i32) -> Vec<u8> {
    message(0, core_event::DONE, 0, |builder| {
        int(builder, 0);
        builder.int(seq);
    })
}

pub fn add_mem(mem_id: u32) -> Vec<u8> {
    message(0, core_event::ADD_MEM, 1, |builder| {
        int(builder, mem_id);
        builder.id(data_type::MEM_FD);
        builder.fd(0);
        int(builder, 0b1011);
    })
}

pub fn transport(mem_id: u32, offset: u32) -> Vec<u8> {
    message(NODE_ID, client_node_event::TRANSPORT, 2, |builder| {
        builder.fd(0);
        builder.fd(1);
        int(builder, mem_id);
        int(builder, offset);
        int(builder, activation::SIZE as u32);
    })
}

pub fn set_activation(node_id: u32, mem_id: u32, offset: u32, size: u32) -> Vec<u8> {
    let n_fds = u32::from(mem_id != ID_INVALID);

    message(
        NODE_ID,
        client_node_event::SET_ACTIVATION,
        n_fds,
        |builder| {
            int(builder, node_id);
            builder.fd(if n_fds == 1 { 0 } else { -1 });
            int(builder, mem_id);
            int(builder, offset);
            int(builder, size);
        },
    )
}

pub fn mix_info(mix_id: u32, peer_id: u32) -> Vec<u8> {
    message(
        NODE_ID,
        client_node_event::PORT_SET_MIX_INFO,
        0,
        |builder| {
            int(builder, 1);
            int(builder, 0);
            int(builder, mix_id);
            int(builder, peer_id);
            builder.dict([("link.id", "70")]);
        },
    )
}

pub fn port_set_io(mix_id: u32, mem_id: u32, offset: u32) -> Vec<u8> {
    message(NODE_ID, client_node_event::PORT_SET_IO, 0, |builder| {
        int(builder, 1);
        int(builder, 0);
        int(builder, mix_id);
        builder.id(shared_pipewire::abi::io_type::BUFFERS);
        int(builder, mem_id);
        int(builder, offset);
        int(builder, 8);
    })
}

pub fn command(command_id: u32) -> Vec<u8> {
    message(NODE_ID, client_node_event::COMMAND, 0, |builder| {
        protocol_support::command(builder, command_id);
    })
}

/// PortSetParam(Format) with the object `write` builds, or None.
pub fn port_format(write: Option<&dyn Fn(&mut Builder)>) -> Vec<u8> {
    message(NODE_ID, client_node_event::PORT_SET_PARAM, 0, |builder| {
        int(builder, 1);
        int(builder, 0);
        builder.id(ids::param::FORMAT);
        int(builder, 0);

        match write {
            Some(write) => write(builder),
            None => builder.none(),
        }
    })
}

/// Format object: video/raw, `format`, `size`, framerate 0/1, and a
/// modifier prop when `modifiers` is given: a plain Long for one fixed
/// modifier, else a `DONT_FIXATE` Enum choice.
pub fn video_format(
    builder: &mut Builder,
    format: VideoFormat,
    size: Rectangle,
    modifiers: Option<&[i64]>,
) {
    let frame = builder.push_object(ids::object_type::FORMAT, ids::param::FORMAT);
    builder.prop(ids::format::MEDIA_TYPE, 0);
    builder.id(ids::media_type::VIDEO);
    builder.prop(ids::format::MEDIA_SUBTYPE, 0);
    builder.id(ids::media_subtype::RAW);
    builder.prop(ids::format::VIDEO_FORMAT, 0);
    builder.id(format.spa_id());

    match modifiers {
        Some([single]) => {
            builder.prop(ids::format::VIDEO_MODIFIER, ids::prop_flag::MANDATORY);
            builder.long(*single);
        }
        Some(modifiers) => {
            let flags = ids::prop_flag::MANDATORY | ids::prop_flag::DONT_FIXATE;
            builder.prop(ids::format::VIDEO_MODIFIER, flags);
            builder.choice_enum(modifiers[0], modifiers);
        }
        None => {}
    }

    builder.prop(ids::format::VIDEO_SIZE, 0);
    builder.rectangle(size);
    builder.prop(ids::format::VIDEO_FRAMERATE, 0);
    builder.fraction(Fraction { num: 0, denom: 1 });
    builder.prop(ids::format::VIDEO_MAX_FRAMERATE, 0);
    builder.fraction(Fraction { num: 60, denom: 1 });
    builder.pop(frame);
}

/// Header, VideoCrop, VideoDamage (16 regions) and a 64x64 cursor.
pub const METAS: [(u32, u32); 4] = [
    (meta::HEADER, 32),
    (meta::VIDEO_CROP, 16),
    (meta::VIDEO_DAMAGE, 256),
    (meta::CURSOR, 28 + 20 + 64 * 64 * 4),
];

/// PortUseBuffers for mix `ID_INVALID` (output ports share buffers):
/// `count` buffers with `metas`, one data each carrying the dataType mask
/// as the daemon does with the alloc flag.
pub fn use_buffers(count: u32, flags: u32, metas: &[(u32, u32)]) -> Vec<u8> {
    let skeleton = metas_size(metas).saturating_add(16);

    message(NODE_ID, client_node_event::PORT_USE_BUFFERS, 0, |builder| {
        int(builder, 1);
        int(builder, 0);
        int(builder, ID_INVALID);
        int(builder, flags);
        int(builder, count);

        for index in 0..count {
            int(builder, BUFFER_MEM);
            int(builder, index.wrapping_mul(skeleton));
            int(builder, skeleton);
            int(builder, metas.len() as u32);

            for (meta_type, size) in metas {
                builder.id(*meta_type);
                int(builder, *size);
            }

            int(builder, 1);
            builder.id(1 << data_type::DMA_BUF);
            int(builder, ID_INVALID);
            int(builder, 0);
            int(builder, 0);
            int(builder, 0);
        }
    })
}

/// Bytes of metas laid out back to back, each padded to 8.
pub fn metas_size(metas: &[(u32, u32)]) -> u32 {
    metas.iter().fold(0u32, |sum, (_, size)| {
        sum.saturating_add(size.saturating_add(7) & !7)
    })
}

/// PortSetParam(Format) carrying [`video_format`].
pub fn format_message(format: VideoFormat, size: Rectangle, modifiers: Option<&[i64]>) -> Vec<u8> {
    let write = |builder: &mut Builder<'_>| video_format(builder, format, size, modifiers);

    port_format(Some(&write))
}
