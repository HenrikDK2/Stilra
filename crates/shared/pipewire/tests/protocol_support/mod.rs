//! Test-only daemon encoder: writes daemon-to-client messages with the
//! field order of the daemon's `*_marshal_*` functions. Also a one-shot
//! client message encoder.

#![allow(dead_code, reason = "each test file uses a different subset")]

use shared_pipewire::Result;
use shared_pipewire::abi::{data_type, io_type, meta};
use shared_pipewire::frame::{self, begin_message, end_message};
use shared_pipewire::pod::{Builder, ids};
use shared_pipewire::protocol::opcode::{
    client_event, client_node_event, core_event, registry_event,
};

use shared_pipewire::protocol::{
    ClientMessage, DaemonMessage, Encoder, ID_INVALID, Interface, decode,
};

/// Id the tests give the registry and client-node proxies.
pub const REGISTRY: u32 = 2;

pub const NODE: u32 = 3;

/// One scripted daemon message.
pub struct Scripted {
    pub interface: Interface,
    pub bytes: Vec<u8>,
}

/// Frames a payload Struct written by `write`.
pub fn message(
    object_id: u32,
    opcode: u8,
    n_fds: u32,
    write: impl FnOnce(&mut Builder),
) -> Vec<u8> {
    message_with_footer(object_id, opcode, n_fds, write, |_| {})
}

/// Frames a payload Struct and, when `footer` writes anything, a footer
/// pod after it.
pub fn message_with_footer(
    object_id: u32,
    opcode: u8,
    n_fds: u32,
    write: impl FnOnce(&mut Builder),
    footer: impl FnOnce(&mut Builder),
) -> Vec<u8> {
    let mut out = Vec::new();
    let start = begin_message(&mut out, object_id, opcode, 7);
    let mut builder = Builder::new(&mut out);

    let fields = builder.push_struct();
    write(&mut builder);
    builder.pop(fields);
    footer(&mut builder);
    builder.finish().unwrap();

    end_message(&mut out, start, n_fds).unwrap();
    out
}

/// Encodes one client message with a fresh encoder.
pub fn encode_one(message: &ClientMessage<'_>) -> Vec<u8> {
    let mut out = Vec::new();

    Encoder::new().encode(&mut out, message).unwrap();

    out
}

pub fn decode_bytes(bytes: &[u8], interface: Interface) -> Result<DaemonMessage<'_>> {
    let frame = frame::decode(bytes, frame::MAX_PAYLOAD_SIZE)?.expect("complete message");

    decode(&frame, interface)
}

pub fn int(builder: &mut Builder, value: u32) {
    builder.int(value as i32);
}

/// Node command object, as `SPA_NODE_COMMAND_INIT(id)` builds it.
pub fn command(builder: &mut Builder, command_id: u32) {
    let frame = builder.push_object(ids::object_type::COMMAND_NODE, command_id);
    builder.pop(frame);
}

fn scripted(interface: Interface, bytes: Vec<u8>) -> Scripted {
    Scripted { interface, bytes }
}

/// One message per event this codec decodes.
pub fn every_event() -> Vec<Scripted> {
    let mut all = core_events();
    all.extend(client_and_registry_events());
    all.extend(client_node_events());

    all
}

fn core_events() -> Vec<Scripted> {
    let props = [("object.serial", "40")];

    vec![
        scripted(
            Interface::Core,
            message(0, core_event::INFO, 0, |builder| {
                int(builder, 0);
                int(builder, 0x1234);
                builder.string("user");
                builder.string("host");
                builder.string("1.6.11");
                builder.string("pipewire-0");
                builder.long(1);
                builder.dict(props);
            }),
        ),
        scripted(
            Interface::Core,
            message(0, core_event::DONE, 0, |builder| {
                int(builder, 0);
                int(builder, 0x4000_0001);
            }),
        ),
        scripted(
            Interface::Core,
            message(0, core_event::PING, 0, |builder| {
                int(builder, 0);
                int(builder, 0x4000_0009);
            }),
        ),
        scripted(
            Interface::Core,
            message(0, core_event::ERROR, 0, |builder| {
                int(builder, NODE);
                int(builder, 5);
                builder.int(-22);
                builder.string("bad format");
            }),
        ),
        scripted(
            Interface::Core,
            message(0, core_event::REMOVE_ID, 0, |builder| {
                int(builder, NODE);
            }),
        ),
        scripted(
            Interface::Core,
            message(0, core_event::BOUND_ID, 0, |builder| {
                int(builder, NODE);
                int(builder, 77);
            }),
        ),
        scripted(
            Interface::Core,
            message(0, core_event::ADD_MEM, 1, |builder| {
                int(builder, 4);
                builder.id(data_type::MEM_FD);
                builder.fd(0);
                int(builder, 0b1011);
            }),
        ),
        scripted(
            Interface::Core,
            message(0, core_event::REMOVE_MEM, 0, |builder| {
                int(builder, 4);
            }),
        ),
        scripted(
            Interface::Core,
            message(0, core_event::BOUND_PROPS, 0, |builder| {
                int(builder, NODE);
                int(builder, 77);
                builder.dict(props);
            }),
        ),
    ]
}

fn client_and_registry_events() -> Vec<Scripted> {
    let props = [("object.serial", "40")];

    vec![
        scripted(
            Interface::Client,
            message(1, client_event::INFO, 0, |builder| {
                int(builder, 33);
                builder.long(1);
                builder.dict(props);
            }),
        ),
        scripted(
            Interface::Client,
            message(1, client_event::PERMISSIONS, 0, |builder| {
                int(builder, 0);

                let list = builder.push_struct();
                int(builder, 2);
                int(builder, 0);
                int(builder, 0o700);
                int(builder, 40);
                int(builder, 0o400);
                builder.pop(list);
            }),
        ),
        scripted(
            Interface::Registry,
            message(REGISTRY, registry_event::GLOBAL, 0, |builder| {
                int(builder, 40);
                int(builder, 0o700);
                builder.string("PipeWire:Interface:Node");
                int(builder, 3);
                builder.dict(props);
            }),
        ),
        scripted(
            Interface::Registry,
            message(REGISTRY, registry_event::GLOBAL_REMOVE, 0, |builder| {
                int(builder, 40);
            }),
        ),
    ]
}

fn client_node_events() -> Vec<Scripted> {
    let node = |opcode, n_fds, write: &dyn Fn(&mut Builder)| {
        scripted(Interface::ClientNode, message(NODE, opcode, n_fds, write))
    };

    vec![
        node(client_node_event::TRANSPORT, 2, &|builder| {
            builder.fd(0);
            builder.fd(1);
            int(builder, 5);
            int(builder, 0);
            int(builder, 4096);
        }),
        node(client_node_event::SET_PARAM, 0, &|builder| {
            builder.id(ids::param::PROPS);
            int(builder, 0);
            builder.none();
        }),
        node(client_node_event::SET_IO, 0, &|builder| {
            builder.id(io_type::BUFFERS);
            int(builder, 6);
            int(builder, 64);
            int(builder, 8);
        }),
        node(client_node_event::EVENT, 0, &|builder| {
            let frame = builder.push_object(ids::object_type::EVENT_NODE, ids::node_event::ERROR);
            builder.pop(frame);
        }),
        node(client_node_event::COMMAND, 0, &|builder| {
            command(builder, ids::node_command::START);
        }),
        node(client_node_event::ADD_PORT, 0, &|builder| {
            int(builder, 1);
            int(builder, 0);
            builder.dict([("port.name", "out")]);
        }),
        node(client_node_event::REMOVE_PORT, 0, &|builder| {
            int(builder, 1);
            int(builder, 0);
        }),
        node(client_node_event::PORT_SET_PARAM, 0, &|builder| {
            int(builder, 1);
            int(builder, 0);
            builder.id(ids::param::FORMAT);
            int(builder, 0);

            let frame = builder.push_object(ids::object_type::FORMAT, ids::param::FORMAT);
            builder.prop(ids::format::MEDIA_TYPE, 0);
            builder.id(ids::media_type::VIDEO);
            builder.pop(frame);
        }),
        node(client_node_event::PORT_USE_BUFFERS, 0, &write_use_buffers),
        node(client_node_event::PORT_SET_IO, 0, &|builder| {
            int(builder, 1);
            int(builder, 0);
            int(builder, 5);
            builder.id(io_type::BUFFERS);
            int(builder, 6);
            int(builder, 128);
            int(builder, 8);
        }),
        node(client_node_event::SET_ACTIVATION, 1, &|builder| {
            int(builder, 50);
            builder.fd(0);
            int(builder, 9);
            int(builder, 0);
            int(builder, 2048);
        }),
        node(client_node_event::PORT_SET_MIX_INFO, 0, &|builder| {
            int(builder, 1);
            int(builder, 0);
            int(builder, 5);
            int(builder, 60);
            builder.dict([("link.id", "70")]);
        }),
        node(client_node_event::SET_ACTIVATION, 0, &|builder| {
            int(builder, 50);
            builder.fd(i64::from(ID_INVALID));
            int(builder, ID_INVALID);
            int(builder, 0);
            int(builder, 0);
        }),
    ]
}

/// Two buffers: header + crop metas, one MemFd data each.
pub fn write_use_buffers(builder: &mut Builder) {
    int(builder, 1);
    int(builder, 0);
    int(builder, 5);
    int(builder, 0);
    int(builder, 2);

    for index in 0..2u32 {
        int(builder, 10 + index);
        int(builder, 0);
        int(builder, 256);
        int(builder, 2);
        builder.id(meta::HEADER);
        int(builder, 32);
        builder.id(meta::VIDEO_CROP);
        int(builder, 16);
        int(builder, 1);
        builder.id(data_type::MEM_FD);
        int(builder, 20 + index);
        int(builder, 0);
        int(builder, 0);
        int(builder, 8_294_400);
    }
}
