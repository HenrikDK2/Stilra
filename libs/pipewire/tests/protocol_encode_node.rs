//! Client-node method encoding: field order of Update, PortUpdate and
//! PortBuffers, info masking, fd counting, limits.

mod protocol_support;

use protocol_support::encode_one;
use stilra_pipewire::Error;
use stilra_pipewire::abi::data_type;
use stilra_pipewire::pod::{Builder, Fraction, Pod, Type, ids};
use stilra_pipewire::protocol::flags::{node_change, node_update, port_change, port_update};
use stilra_pipewire::protocol::{
    BufferData, ClientMessage, Direction, Encoder, NodeInfo, ParamInfo, PortInfo,
};

#[test]
fn port_buffers_counts_fds_and_writes_planes() {
    let first = [BufferData {
        data_type: data_type::MEM_FD,
        fd_index: 0,
        flags: 0,
        map_offset: 0,
        max_size: 4096,
    }];
    let second = [BufferData {
        fd_index: 2,
        ..first[0]
    }];
    let buffers: [&[BufferData]; 2] = [&first, &second];

    let mut out = Vec::new();
    let sent = Encoder::new()
        .encode(
            &mut out,
            &ClientMessage::PortBuffers {
                node: 3,
                direction: Direction::Output,
                port_id: 0,
                mix_id: 5,
                buffers: &buffers,
            },
        )
        .unwrap();

    let n_fds = u32::from_le_bytes(out[12..16].try_into().unwrap());
    assert_eq!((sent.n_fds, n_fds), (3, 3));

    let mut fields = Pod::parse(&out[16..]).unwrap().as_struct().unwrap();
    let head: Vec<i32> = (0..5).map(|_| fields.next_int().unwrap()).collect();
    assert_eq!(head, [1, 0, 5, 2, 1]);
    assert_eq!(fields.next_id(), Ok(data_type::MEM_FD));
    assert_eq!(fields.next_fd(), Ok(0));
    assert_eq!(fields.next_int(), Ok(0));
    assert_eq!(fields.next_int(), Ok(0));
    assert_eq!(fields.next_int(), Ok(4096));
    assert_eq!(fields.next_int(), Ok(1));
    assert_eq!(fields.next_id(), Ok(data_type::MEM_FD));
    assert_eq!(fields.next_fd(), Ok(2));
}

#[test]
fn node_update_writes_info_fields_in_order() {
    let mut param_bytes = Vec::new();
    let mut builder = Builder::new(&mut param_bytes);
    let frame = builder.push_object(ids::object_type::PROPS, ids::param::PROPS);
    builder.pop(frame);
    builder.finish().unwrap();

    let params = [Pod::parse(&param_bytes).unwrap()];
    let props = [("node.name", "wm-share-1")];
    let param_infos = [ParamInfo {
        id: ids::param::ENUM_FORMAT,
        flags: ids::param_info::READ,
    }];
    let info = NodeInfo {
        max_input_ports: 0,
        max_output_ports: 1,
        change_mask: node_change::FLAGS | node_change::PROPS | node_change::PARAMS | (1 << 9),
        flags: 0,
        props: &props,
        params: &param_infos,
    };

    let out = encode_one(&ClientMessage::NodeUpdate {
        node: 3,
        change_mask: node_update::PARAMS | node_update::INFO,
        params: &params,
        info: Some(&info),
    });

    let mut fields = Pod::parse(&out[16..]).unwrap().as_struct().unwrap();
    assert_eq!(fields.next_int(), Ok(3));
    assert_eq!(fields.next_int(), Ok(1));
    assert_eq!(
        fields.next_object().unwrap().object_type(),
        ids::object_type::PROPS
    );

    let mut info_fields = fields.next_struct().unwrap();
    assert_eq!(info_fields.next_int(), Ok(0));
    assert_eq!(info_fields.next_int(), Ok(1));
    assert_eq!(info_fields.next_long(), Ok(7));
    assert_eq!(info_fields.next_long(), Ok(0));
    assert_eq!(
        info_fields.next_dict().unwrap().get("node.name"),
        Some("wm-share-1")
    );
    assert_eq!(info_fields.next_int(), Ok(1));
    assert_eq!(info_fields.next_id(), Ok(ids::param::ENUM_FORMAT));
    assert_eq!(info_fields.next_int(), Ok(ids::param_info::READ as i32));
    assert!(info_fields.is_empty());
}

#[test]
fn node_update_without_props_bit_sends_no_props() {
    let props = [("node.name", "x")];
    let info = NodeInfo {
        max_input_ports: 0,
        max_output_ports: 1,
        change_mask: node_change::FLAGS,
        flags: 0,
        props: &props,
        params: &[],
    };

    let out = encode_one(&ClientMessage::NodeUpdate {
        node: 3,
        change_mask: node_update::INFO,
        params: &[],
        info: Some(&info),
    });

    let mut fields = Pod::parse(&out[16..]).unwrap().as_struct().unwrap();
    fields.next_int().unwrap();
    fields.next_int().unwrap();

    let mut info_fields = fields.next_struct().unwrap();
    info_fields.next_int().unwrap();
    info_fields.next_int().unwrap();
    info_fields.next_long().unwrap();
    info_fields.next_long().unwrap();
    assert!(info_fields.next_dict().unwrap().is_empty());
}

#[test]
fn port_update_writes_rate_and_none_info() {
    let info = PortInfo {
        change_mask: port_change::FLAGS | port_change::RATE | (1 << 7),
        flags: 0,
        rate: Fraction { num: 0, denom: 1 },
        props: &[],
        params: &[],
    };

    let with_info = encode_one(&ClientMessage::PortUpdate {
        node: 3,
        direction: Direction::Output,
        port_id: 0,
        change_mask: port_update::INFO,
        params: &[],
        info: Some(&info),
    });

    let mut fields = Pod::parse(&with_info[16..]).unwrap().as_struct().unwrap();
    let head: Vec<i32> = (0..4).map(|_| fields.next_int().unwrap()).collect();
    assert_eq!(head, [1, 0, port_update::INFO as i32, 0]);

    let mut info_fields = fields.next_struct().unwrap();
    assert_eq!(info_fields.next_long(), Ok(3));
    assert_eq!(info_fields.next_long(), Ok(0));
    assert_eq!(info_fields.next_int(), Ok(0));
    assert_eq!(info_fields.next_int(), Ok(1));

    let without_info = encode_one(&ClientMessage::PortUpdate {
        node: 3,
        direction: Direction::Output,
        port_id: 0,
        change_mask: 0,
        params: &[],
        info: None,
    });
    let mut fields = Pod::parse(&without_info[16..])
        .unwrap()
        .as_struct()
        .unwrap();
    (0..4).for_each(|_| {
        fields.next_int().unwrap();
    });
    assert_eq!(fields.next_pod().unwrap().pod_type(), Type::None);
}

#[test]
fn too_many_param_infos_fail_and_leave_buffer_untouched() {
    let infos = [ParamInfo { id: 0, flags: 0 }; 129];
    let info = PortInfo {
        change_mask: port_change::PARAMS,
        flags: 0,
        rate: Fraction { num: 0, denom: 1 },
        props: &[],
        params: &infos,
    };

    let mut encoder = Encoder::new();
    let mut out = vec![0xab];

    let result = encoder.encode(
        &mut out,
        &ClientMessage::PortUpdate {
            node: 3,
            direction: Direction::Output,
            port_id: 0,
            change_mask: port_update::INFO,
            params: &[],
            info: Some(&info),
        },
    );

    assert_eq!(result, Err(Error::TooLarge));
    assert_eq!(out, [0xab]);

    let next = encoder
        .encode(
            &mut out,
            &ClientMessage::SetActive {
                node: 3,
                active: true,
            },
        )
        .unwrap();
    assert_eq!(next.seq, 0);
}
