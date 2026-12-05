//! Buffer negotiation shortcuts and a PortBuffers reader.

use super::{BUFFER_MEM, Harness, STREAM_SIZE, Sent, config, format_message, mix_info};
use stilra_pipewire::node::{FdToken, Plane, VideoFormat};
use stilra_pipewire::protocol::opcode::client_node_method;

/// Bytes of a max-size (1920x1080) BGRx buffer.
pub const BUFFER_SIZE: u32 = 1920 * 4 * 1080;

/// Transported node with `modifiers` negotiated (None: MemFd), the buffer
/// block mapped and one consumer mix.
pub fn negotiated(modifiers: Option<&[i64]>) -> Harness {
    let mut harness = Harness::transported(&config());
    harness
        .feed(&format_message(VideoFormat::Bgrx, STREAM_SIZE, modifiers))
        .unwrap();
    harness.add_mem(BUFFER_MEM, vec![0; 128 * 1024]);
    harness.feed(&mix_info(5, 60)).unwrap();
    harness.take_sent();
    harness.take_events();

    harness
}

pub fn slot(token: u64) -> [Plane; 1] {
    [Plane {
        fd: FdToken(token),
        offset: 0,
        size: BUFFER_SIZE,
    }]
}

pub fn provide(harness: &mut Harness, tokens: &[u64]) {
    let slots: Vec<[Plane; 1]> = tokens.iter().map(|token| slot(*token)).collect();
    let refs: Vec<&[Plane]> = slots.iter().map(|planes| planes.as_slice()).collect();

    harness
        .node
        .provide_buffers(&refs, &mut harness.outbox)
        .unwrap();
}

/// One plane of a PortBuffers buffer: type, fd index, flags, mapoffset,
/// maxsize.
pub type PlaneFields = (u32, i64, i32, i32, i32);

/// Mix id and planes of the only PortBuffers in `sent`.
pub fn port_buffers(sent: &[Sent]) -> (i32, u32, Vec<PlaneFields>) {
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].header.opcode, client_node_method::PORT_BUFFERS);

    let mut fields = sent[0].fields();
    assert_eq!(fields.next_int(), Ok(1));
    assert_eq!(fields.next_int(), Ok(0));

    let mix_id = fields.next_int().unwrap();
    let count = fields.next_int().unwrap();
    let mut planes = Vec::new();

    for _ in 0..count {
        assert_eq!(fields.next_int(), Ok(1), "one plane");
        planes.push((
            fields.next_id().unwrap(),
            fields.next_fd().unwrap(),
            fields.next_int().unwrap(),
            fields.next_int().unwrap(),
            fields.next_int().unwrap(),
        ));
    }

    (mix_id, sent[0].header.n_fds, planes)
}
