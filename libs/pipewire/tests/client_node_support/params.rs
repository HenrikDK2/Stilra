//! Readers for the PortUpdate a client node sends, and format
//! negotiation shortcuts.

use super::{Harness, NODE_ID, Sent, format_message};
use stilra_pipewire::node::VideoFormat;
use stilra_pipewire::pod::ids::{format, object_type, param, prop_flag};
use stilra_pipewire::pod::{ChoiceKind, Object, Pod, Rectangle};
use stilra_pipewire::protocol::flags::port_flag;
use stilra_pipewire::protocol::opcode::client_node_method;

/// Stream size the scripted consumer asks for.
pub const STREAM_SIZE: Rectangle = Rectangle {
    width: 1280,
    height: 720,
};

/// The params and param infos of the only PortUpdate in `sent`.
pub fn port_update(sent: &[Sent]) -> (Vec<Object<'_>>, Vec<(u32, u32)>) {
    let updates: Vec<&Sent> = sent
        .iter()
        .filter(|message| {
            message.header.object_id == NODE_ID
                && message.header.opcode == client_node_method::PORT_UPDATE
        })
        .collect();

    assert_eq!(updates.len(), 1);

    let mut fields = updates[0].fields();
    assert_eq!(fields.next_int(), Ok(1), "output direction");
    assert_eq!(fields.next_int(), Ok(0), "port 0");
    fields.next_int().unwrap();

    let count = fields.next_int().unwrap();
    let params = (0..count).map(|_| fields.next_object().unwrap()).collect();

    let mut info = fields.next_struct().unwrap();
    info.next_long().unwrap();
    let port_flags = port_flag::CAN_ALLOC_BUFFERS | port_flag::LIVE;
    assert_eq!(
        port_flags, 0b10_0100,
        "SPA_PORT_FLAG_CAN_ALLOC_BUFFERS | LIVE"
    );
    assert_eq!(info.next_long(), Ok(port_flags as i64));
    info.next_int().unwrap();
    info.next_int().unwrap();
    info.next_dict().unwrap();

    let info_count = info.next_int().unwrap();
    let infos = (0..info_count)
        .map(|_| (info.next_id().unwrap(), info.next_int().unwrap() as u32))
        .collect();

    (params, infos)
}

pub fn info_flags(infos: &[(u32, u32)], id: u32) -> u32 {
    infos.iter().find(|(info_id, _)| *info_id == id).unwrap().1
}

pub fn value<'a>(object: &Object<'a>, key: u32) -> Pod<'a> {
    object.find(key).expect("prop present").value
}

pub fn id_choice(pod: Pod<'_>) -> (ChoiceKind, Vec<u32>) {
    let choice = pod.as_choice().unwrap();

    (
        choice.kind(),
        choice.values().map(|id| id.as_id().unwrap()).collect(),
    )
}

pub fn long_choice(pod: Pod<'_>) -> Vec<u64> {
    let choice = pod.as_choice().unwrap();
    assert_eq!(choice.kind(), ChoiceKind::Enum);

    choice
        .values()
        .map(|long| long.as_long().unwrap() as u64)
        .collect()
}

/// Kinds of the announced params: EnumFormat pods by memory, then ids.
pub fn param_kinds(params: &[Object<'_>]) -> Vec<&'static str> {
    params
        .iter()
        .map(|object| match (object.object_type(), object.id()) {
            (object_type::FORMAT, param::ENUM_FORMAT) => {
                match object.find(format::VIDEO_MODIFIER) {
                    Some(prop) if prop.flags & prop_flag::DONT_FIXATE == 0 => "fixed-dmabuf",
                    Some(_) => "dmabuf",
                    None => "memfd",
                }
            }
            (object_type::FORMAT, param::FORMAT) => "format",
            (object_type::PARAM_BUFFERS, _) => "buffers",
            (object_type::PARAM_META, _) => "meta",
            (object_type::PARAM_IO, _) => "io",
            _ => "other",
        })
        .collect()
}

/// Sends a Bgrx Format at [`STREAM_SIZE`]; returns what the node sent.
pub fn negotiate(harness: &mut Harness, modifiers: Option<&[i64]>) -> Vec<Sent> {
    let bytes = format_message(VideoFormat::Bgrx, STREAM_SIZE, modifiers);
    harness.feed(&bytes).unwrap();

    harness.take_sent()
}
