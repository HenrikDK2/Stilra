//! Driver cycle writes in the own activation, peer activations and the
//! consumer's `spa_io_buffers`, checked in plain byte regions.

mod client_node_support;

use client_node_support::*;
use shared_pipewire::Error;
use shared_pipewire::abi::{activation, clock, position, status};
use shared_pipewire::node::{FdToken, Plane, VideoFormat};
use shared_pipewire::pod::Rectangle;
use shared_pipewire::pod::ids::node_command;
use shared_pipewire::protocol::{ID_INVALID, flags::use_buffers::ALLOC};
use shared_pipewire::shm::SharedWords;

const OWN_ID: u32 = 42;

const PEER_ID: u32 = 50;

const CLOCK: usize = activation::POSITION + position::CLOCK;

const FRAME_NSEC: u64 = 16_666_666;

const SECOND_IO: usize = IO_OFFSET + 64;

/// Started node driving one peer, with four MemFd buffers and the
/// consumer's IO area at [`IO_OFFSET`] of [`GRAPH_MEM`].
fn running() -> Harness {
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

#[test]
fn cycle_requires_start_and_negotiated_buffer() {
    let mut harness = Harness::transported(&config());
    let result = harness.node.driver_cycle(&mut harness.memory, 1, None);
    assert_eq!(result, Err(Error::State("node not started")));

    let mut harness = running();
    let result = harness.node.driver_cycle(&mut harness.memory, 1, Some(4));
    assert_eq!(result, Err(Error::State("buffer id not negotiated")));
}

#[test]
fn drives_only_when_position_clock_id_is_own_node_id() {
    let mut harness = running();
    assert_eq!(harness.node.is_driving(&mut harness.memory), Ok(true));

    // Another driver's position IO: follower, no driver cycle.
    let graph = harness.memory.block(GRAPH_MEM);
    let other_position = SECOND_IO + 64;
    graph
        .store_u32(other_position + position::CLOCK + clock::ID, 77)
        .unwrap();
    harness
        .feed(&set_position_io(GRAPH_MEM, other_position as u32))
        .unwrap();

    assert_eq!(harness.node.is_driving(&mut harness.memory), Ok(false));
    assert_eq!(
        harness.node.driver_cycle(&mut harness.memory, 1, None),
        Err(Error::State("node is not driving"))
    );

    let graph = harness.memory.block(GRAPH_MEM);
    assert_eq!(
        graph.load_u32(activation::STATUS),
        Ok(activation::STATUS_FINISHED),
        "peer untouched"
    );

    // Back on our own clock.
    let graph = harness.memory.block(GRAPH_MEM);
    graph
        .store_u32(other_position + position::CLOCK + clock::ID, OWN_ID)
        .unwrap();
    assert_eq!(harness.node.is_driving(&mut harness.memory), Ok(true));
}

#[test]
fn not_driving_before_bound_props() {
    let mut harness = Harness::transported(&config());
    let own = harness.memory.block(OWN_MEM);
    own.store_u32(CLOCK + clock::ID, OWN_ID).unwrap();

    assert_eq!(harness.node.is_driving(&mut harness.memory), Ok(false));

    let props = [("object.serial", "99")];
    harness.feed(&bound_props(NODE_ID, OWN_ID, &props)).unwrap();
    assert_eq!(harness.node.is_driving(&mut harness.memory), Ok(true));
}

#[test]
fn cycle_writes_clock_peer_state_and_io_buffers() {
    let mut harness = running();
    let now = 1_000_000;
    let outcome = harness
        .node
        .driver_cycle(&mut harness.memory, now, Some(2))
        .unwrap();

    assert_eq!(outcome.signals(), [PEER_ID]);
    assert!(outcome.published());
    assert_eq!(outcome.released(), None);

    let own = harness.memory.block(OWN_MEM);
    assert_eq!(own.load_u64(CLOCK + clock::NSEC), Ok(now));
    assert_eq!(
        own[CLOCK + clock::RATE..CLOCK + clock::RATE + 8],
        [1, 0, 0, 0, 60, 0, 0, 0]
    );
    assert_eq!(own.load_u64(CLOCK + clock::DURATION), Ok(1));
    assert_eq!(own.load_u64(CLOCK + clock::POSITION), Ok(0));
    assert_eq!(own.load_u64(CLOCK + clock::NEXT_NSEC), Ok(now + FRAME_NSEC));
    assert_eq!(own.load_f64(CLOCK + clock::RATE_DIFF), Ok(1.0));
    assert_eq!(own.load_u32(CLOCK + clock::CYCLE), Ok(1));
    assert_eq!(own.load_i32(activation::STATE0_PENDING), Ok(1));

    let graph = harness.memory.block(GRAPH_MEM);
    assert_eq!(graph.load_u32(activation::DRIVER_ID), Ok(OWN_ID));
    assert_eq!(graph.load_i32(activation::STATE0_PENDING), Ok(0));
    assert_eq!(
        graph.load_u32(activation::STATUS),
        Ok(activation::STATUS_TRIGGERED)
    );
    assert_eq!(graph.load_u64(activation::SIGNAL_TIME), Ok(now));
    assert_eq!(graph.load_u64(activation::PREV_SIGNAL_TIME), Ok(7));
    assert_eq!(graph[IO_OFFSET..IO_OFFSET + 8], [2, 0, 0, 0, 2, 0, 0, 0]);
    assert_eq!(
        graph[SECOND_IO..SECOND_IO + 8],
        [0; 8],
        "extra mix gets no frames"
    );

    let recycle = harness
        .node
        .recycle_state(&mut harness.memory)
        .unwrap()
        .unwrap();
    assert!(recycle.has_data());
    assert_eq!(recycle.buffer_id, 2);
}

#[test]
fn held_buffer_is_not_overwritten_and_release_is_reported() {
    let mut harness = running();
    harness
        .node
        .driver_cycle(&mut harness.memory, 1_000, Some(0))
        .unwrap();

    let graph = harness.memory.block(GRAPH_MEM);
    graph
        .store_u32(activation::STATUS, activation::STATUS_FINISHED)
        .unwrap();

    let held = harness
        .node
        .driver_cycle(&mut harness.memory, 2_000, Some(1))
        .unwrap();
    assert!(!held.published());
    assert_eq!(held.signals(), [PEER_ID]);

    // The consumer took buffer 0 and hands it back with NEED_DATA.
    let graph = harness.memory.block(GRAPH_MEM);
    graph
        .store_u32(activation::STATUS, activation::STATUS_FINISHED)
        .unwrap();
    graph.store_u32(IO_OFFSET, status::NEED_DATA).unwrap();

    let next = harness
        .node
        .driver_cycle(&mut harness.memory, 3_000, Some(1))
        .unwrap();
    assert!(next.published());
    assert_eq!(next.released(), Some(0));

    let graph = harness.memory.block(GRAPH_MEM);
    assert_eq!(graph[IO_OFFSET..IO_OFFSET + 8], [2, 0, 0, 0, 1, 0, 0, 0]);
}

#[test]
fn cycle_without_buffer_still_drives_peers() {
    let mut harness = running();
    let outcome = harness
        .node
        .driver_cycle(&mut harness.memory, 5, None)
        .unwrap();

    assert_eq!(outcome.signals(), [PEER_ID]);
    assert!(!outcome.published());

    let graph = harness.memory.block(GRAPH_MEM);
    assert_eq!(graph.load_u32(IO_OFFSET), Ok(0));
}

#[test]
fn removed_peer_is_not_signalled() {
    let mut harness = running();
    harness
        .feed(&set_activation(PEER_ID, ID_INVALID, 0, 0))
        .unwrap();

    let outcome = harness
        .node
        .driver_cycle(&mut harness.memory, 5, None)
        .unwrap();
    assert!(outcome.signals().is_empty());
}

#[test]
fn own_wakeup_completes_cycle() {
    let mut harness = running();
    harness
        .node
        .driver_cycle(&mut harness.memory, 1_000, Some(0))
        .unwrap();

    let spurious = harness.node.cycle_complete(&mut harness.memory, 2_000);
    assert_eq!(spurious, Ok(false));

    let own = harness.memory.block(OWN_MEM);
    own.store_u32(activation::STATUS, activation::STATUS_TRIGGERED)
        .unwrap();
    assert_eq!(
        harness.node.cycle_complete(&mut harness.memory, 2_000),
        Ok(true)
    );

    let own = harness.memory.block(OWN_MEM);
    assert_eq!(
        own.load_u32(activation::STATUS),
        Ok(activation::STATUS_FINISHED)
    );
    assert_eq!(own.load_u64(activation::FINISH_TIME), Ok(2_000));
    assert_eq!(
        own.load_i32(activation::STATE0_STATUS),
        Ok(status::HAVE_DATA as i32)
    );
}
