//! A started node in a scripted graph, for driver and follower cycle
//! tests.

use super::*;
use shared_pipewire::abi::{activation, clock, position};
use shared_pipewire::node::{FdToken, Plane, VideoFormat};
use shared_pipewire::pod::Rectangle;
use shared_pipewire::pod::ids::node_command;
use shared_pipewire::protocol::{ID_INVALID, flags::use_buffers::ALLOC};
use shared_pipewire::shm::SharedWords;

/// Global id the daemon gives the node.
pub const OWN_ID: u32 = 42;

/// Node id of the consumer the node drives.
pub const PEER_ID: u32 = 50;

/// Clock inside an activation.
pub const CLOCK: usize = activation::POSITION + position::CLOCK;

/// `spa_io_buffers` of the second (extra) mix in [`GRAPH_MEM`].
pub const SECOND_IO: usize = IO_OFFSET + 64;

/// Started node driving one peer, with four MemFd buffers and the
/// consumer's IO area at [`IO_OFFSET`] of [`GRAPH_MEM`].
pub fn running() -> Harness {
    let mut harness = Harness::transported(&config());
    let own = harness.memory.block(OWN_MEM);
    own.store_u32(activation::STATUS, activation::STATUS_FINISHED)
        .unwrap();
    own.store_u32(CLOCK + clock::ID, OWN_ID).unwrap();
    harness
        .feed(&bound_props(NODE_ID, OWN_ID, &[("object.serial", "99")]))
        .unwrap();

    let mut graph = activation_block(GRAPH_SIZE, 1);
    graph
        .store_u32(activation::STATUS, activation::STATUS_FINISHED)
        .unwrap();
    graph.store_i32(activation::STATE0_REQUIRED, 1).unwrap();
    graph
        .store_u32(activation::ACTIVE_DRIVER_ID, OWN_ID)
        .unwrap();
    graph.store_u64(activation::SIGNAL_TIME, 7).unwrap();
    graph.store_u32(IO_OFFSET + 4, ID_INVALID).unwrap();
    harness.add_mem(GRAPH_MEM, graph);
    harness.add_mem(BUFFER_MEM, vec![0; 16 * 1024]);

    let size = Rectangle {
        width: 1280,
        height: 720,
    };

    let script = [
        set_activation(
            PEER_ID,
            GRAPH_MEM,
            PEER_OFFSET as u32,
            activation::SIZE as u32,
        ),
        format_message(VideoFormat::Bgrx, size, None),
        mix_info(5, 60),
        port_set_io(5, GRAPH_MEM, IO_OFFSET as u32),
        mix_info(6, 61),
        port_set_io(6, GRAPH_MEM, SECOND_IO as u32),
        use_buffers(4, ALLOC, &METAS),
    ];

    for bytes in &script {
        harness.feed(bytes).unwrap();
    }

    let planes: Vec<[Plane; 1]> = (0..4)
        .map(|token| {
            [Plane {
                fd: FdToken(token),
                offset: 0,
                size: 4096,
            }]
        })
        .collect();

    let slots: Vec<&[Plane]> = planes.iter().map(|planes| planes.as_slice()).collect();
    harness
        .node
        .provide_buffers(&slots, &mut harness.outbox)
        .unwrap();
    harness.feed(&command(node_command::START)).unwrap();
    harness.take_sent();
    harness.take_events();

    harness
}
