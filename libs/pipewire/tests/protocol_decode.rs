//! Daemon message decoding: every event scripted by the test daemon
//! encoder decodes to the values it wrote.

mod protocol_support;

use protocol_support::{NODE, Scripted, decode_bytes, every_event};
use stilra_pipewire::abi::{data_type, io_type, meta};
use stilra_pipewire::pod::ids;
use stilra_pipewire::protocol::{
    BufferMeta, ClientEvent, ClientNodeEvent, CoreEvent, DaemonEvent, DataDesc, Direction,
    ID_INVALID, Permission, RegistryEvent,
};

fn decoded(scripted: &Scripted) -> DaemonEvent<'_> {
    let message = decode_bytes(&scripted.bytes, scripted.interface).unwrap();

    assert_eq!(message.generation, None);

    message.event
}

fn core(scripted: &Scripted) -> CoreEvent<'_> {
    match decoded(scripted) {
        DaemonEvent::Core(event) => event,
        other => panic!("expected core event, got {other:?}"),
    }
}

fn node(scripted: &Scripted) -> ClientNodeEvent<'_> {
    match decoded(scripted) {
        DaemonEvent::ClientNode(event) => event,
        other => panic!("expected client-node event, got {other:?}"),
    }
}

#[test]
fn core_events_round_trip() {
    let all = every_event();

    let CoreEvent::Info(info) = core(&all[0]) else {
        panic!("info");
    };

    assert_eq!((info.id, info.cookie, info.change_mask), (0, 0x1234, 1));
    assert_eq!((info.user_name, info.host_name), ("user", "host"));
    assert_eq!((info.version, info.name), ("1.6.11", "pipewire-0"));
    assert_eq!(info.props.get("object.serial"), Some("40"));

    assert!(matches!(
        core(&all[1]),
        CoreEvent::Done {
            id: 0,
            seq: 0x4000_0001
        }
    ));
    assert!(matches!(
        core(&all[2]),
        CoreEvent::Ping {
            id: 0,
            seq: 0x4000_0009
        }
    ));
    assert!(matches!(
        core(&all[3]),
        CoreEvent::Error {
            id: NODE,
            seq: 5,
            res: -22,
            message: "bad format"
        }
    ));
    assert!(matches!(core(&all[4]), CoreEvent::RemoveId { id: NODE }));
    assert!(matches!(
        core(&all[5]),
        CoreEvent::BoundId {
            id: NODE,
            global_id: 77
        }
    ));
    assert!(matches!(
        core(&all[6]),
        CoreEvent::AddMem {
            id: 4,
            mem_type: data_type::MEM_FD,
            fd_index: 0,
            flags: 0b1011
        }
    ));
    assert!(matches!(core(&all[7]), CoreEvent::RemoveMem { id: 4 }));

    let CoreEvent::BoundProps {
        id,
        global_id,
        props,
    } = core(&all[8])
    else {
        panic!("bound props");
    };
    assert_eq!(
        (id, global_id, props.get("object.serial")),
        (NODE, 77, Some("40"))
    );
}

#[test]
fn client_and_registry_events_round_trip() {
    let all = every_event();

    let DaemonEvent::Client(ClientEvent::Info {
        id,
        change_mask,
        props,
    }) = decoded(&all[9])
    else {
        panic!("client info");
    };
    assert_eq!((id, change_mask, props.len()), (33, 1, 1));

    let DaemonEvent::Client(ClientEvent::Permissions { index, permissions }) = decoded(&all[10])
    else {
        panic!("permissions");
    };
    let expected = [
        Permission {
            id: 0,
            permissions: 0o700,
        },
        Permission {
            id: 40,
            permissions: 0o400,
        },
    ];
    assert_eq!(index, 0);
    assert_eq!(permissions.collect::<Vec<_>>(), expected);

    let DaemonEvent::Registry(RegistryEvent::Global {
        id,
        permissions,
        interface_type,
        version,
        props,
    }) = decoded(&all[11])
    else {
        panic!("global");
    };
    assert_eq!((id, permissions, version), (40, 0o700, 3));
    assert_eq!(interface_type, "PipeWire:Interface:Node");
    assert_eq!(props.get("object.serial"), Some("40"));

    assert!(matches!(
        decoded(&all[12]),
        DaemonEvent::Registry(RegistryEvent::GlobalRemove { id: 40 })
    ));
}

#[test]
fn client_node_control_events_round_trip() {
    let all = every_event();

    assert!(matches!(
        node(&all[13]),
        ClientNodeEvent::Transport {
            read_fd_index: 0,
            write_fd_index: 1,
            mem_id: 5,
            offset: 0,
            size: 4096
        }
    ));
    assert!(matches!(
        node(&all[14]),
        ClientNodeEvent::SetParam {
            id: ids::param::PROPS,
            flags: 0,
            param: None
        }
    ));
    assert!(matches!(
        node(&all[15]),
        ClientNodeEvent::SetIo {
            id: io_type::BUFFERS,
            mem_id: 6,
            offset: 64,
            size: 8
        }
    ));

    let ClientNodeEvent::Event(event) = node(&all[16]) else {
        panic!("event");
    };

    assert_eq!(event.object_type(), ids::object_type::EVENT_NODE);

    let ClientNodeEvent::Command(command) = node(&all[17]) else {
        panic!("command");
    };

    assert_eq!(command.object_type(), ids::object_type::COMMAND_NODE);
    assert_eq!(command.id(), ids::node_command::START);

    let ClientNodeEvent::AddPort {
        direction,
        port_id,
        props,
    } = node(&all[18])
    else {
        panic!("add port");
    };
    assert_eq!((direction, port_id), (Direction::Output, 0));
    assert_eq!(props.get("port.name"), Some("out"));

    assert!(matches!(
        node(&all[19]),
        ClientNodeEvent::RemovePort {
            direction: Direction::Output,
            port_id: 0
        }
    ));

    let ClientNodeEvent::PortSetParam {
        direction,
        id,
        param,
        ..
    } = node(&all[20])
    else {
        panic!("port set param");
    };
    let format = param.expect("format object");
    let media_type = format.find(ids::format::MEDIA_TYPE).expect("media type");
    assert_eq!((direction, id), (Direction::Output, ids::param::FORMAT));
    assert_eq!(media_type.value.as_id(), Ok(ids::media_type::VIDEO));
}

#[test]
fn client_node_buffer_and_link_events_round_trip() {
    let all = every_event();

    let ClientNodeEvent::PortUseBuffers {
        mix_id,
        flags,
        buffers,
        ..
    } = node(&all[21])
    else {
        panic!("use buffers");
    };
    assert_eq!((mix_id, flags, buffers.len()), (5, 0, 2));

    for (index, buffer) in buffers.enumerate() {
        let index = index as u32;
        let metas: Vec<BufferMeta> = buffer.metas.collect();
        let datas: Vec<DataDesc> = buffer.datas.collect();

        assert_eq!(
            (buffer.mem_id, buffer.offset, buffer.size),
            (10 + index, 0, 256)
        );
        assert_eq!(
            metas[0],
            BufferMeta {
                meta_type: meta::HEADER,
                size: 32
            }
        );
        assert_eq!(
            metas[1],
            BufferMeta {
                meta_type: meta::VIDEO_CROP,
                size: 16
            }
        );
        assert_eq!(
            datas,
            [DataDesc {
                data_type: data_type::MEM_FD,
                data: 20 + index,
                flags: 0,
                map_offset: 0,
                max_size: 8_294_400,
            }]
        );
    }

    assert!(matches!(
        node(&all[22]),
        ClientNodeEvent::PortSetIo {
            direction: Direction::Output,
            port_id: 0,
            mix_id: 5,
            id: io_type::BUFFERS,
            mem_id: 6,
            offset: 128,
            size: 8
        }
    ));
    assert!(matches!(
        node(&all[23]),
        ClientNodeEvent::SetActivation {
            node_id: 50,
            signal_fd_index: Some(0),
            mem_id: 9,
            offset: 0,
            size: 2048
        }
    ));

    let ClientNodeEvent::PortSetMixInfo {
        mix_id,
        peer_id,
        props,
        ..
    } = node(&all[24])
    else {
        panic!("mix info");
    };
    assert_eq!((mix_id, peer_id, props.get("link.id")), (5, 60, Some("70")));

    assert!(matches!(
        node(&all[25]),
        ClientNodeEvent::SetActivation {
            signal_fd_index: None,
            mem_id: ID_INVALID,
            ..
        }
    ));
}
