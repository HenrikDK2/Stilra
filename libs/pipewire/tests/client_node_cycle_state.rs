//! Cycle entry points across node state changes: failure, start and
//! the own activation as its own target.

mod client_node_support;

use client_node_support::*;
use shared_pipewire::Error;
use shared_pipewire::abi::{activation, clock, position};
use shared_pipewire::activation::Activation;
use shared_pipewire::node::Event;
use shared_pipewire::pod::ids::node_command;
use shared_pipewire::protocol::ID_INVALID;
use shared_pipewire::protocol::opcode::core_event;
use shared_pipewire::shm::SharedWords;

#[test]
fn failed_node_refuses_cycles_and_layouts() {
    let mut harness = running();
    assert!(harness.node.buffer_layout(0).is_some());

    let remove_id = message(0, core_event::REMOVE_ID, 0, |builder| {
        int(builder, NODE_ID);
    });
    assert!(harness.feed(&remove_id).is_err());
    assert!(harness.node.is_failed());

    let failed = Some(Error::State("client node failed"));
    let cycle = harness
        .node
        .driver_cycle(&mut harness.memory, 1_000, Some(0));
    assert_eq!(cycle.err(), failed);

    let complete = harness.node.cycle_complete(&mut harness.memory, 1_000);
    assert_eq!(complete.err(), failed);

    let recycle = harness.node.recycle_state(&mut harness.memory);
    assert_eq!(recycle.err(), failed);
    assert_eq!(harness.node.buffer_layout(0), None);

    let graph = harness.memory.block(GRAPH_MEM);
    assert_eq!(graph[IO_OFFSET..IO_OFFSET + 4], [0; 4], "nothing published");
}

#[test]
fn transport_and_position_io_set_active_driver_id() {
    let mut harness = Harness::transported(&config());
    let own = harness.memory.block(OWN_MEM);
    assert_eq!(own.load_u32(activation::ACTIVE_DRIVER_ID), Ok(OWN_ID));

    let mut graph = activation_block(GRAPH_SIZE, 1);
    graph
        .store_u32(IO_OFFSET + position::CLOCK + clock::ID, 77)
        .unwrap();
    harness.add_mem(GRAPH_MEM, graph);
    harness
        .feed(&set_position_io(GRAPH_MEM, IO_OFFSET as u32))
        .unwrap();

    let own = harness.memory.block(OWN_MEM);
    assert_eq!(own.load_u32(activation::ACTIVE_DRIVER_ID), Ok(77));
}

/// The daemon makes the node its own target (`pw_node_peer_ref(this,
/// this)`); the consumer's trigger then completes the cycle.
#[test]
fn own_activation_as_target_completes_cycle() {
    let mut harness = running();
    let own = harness.memory.block(OWN_MEM);
    own.store_i32(activation::STATE0_REQUIRED, 1).unwrap();
    harness
        .feed(&set_activation(OWN_ID, OWN_MEM, 0, activation::SIZE as u32))
        .unwrap();

    let outcome = harness
        .node
        .driver_cycle(&mut harness.memory, 1_000, Some(0))
        .unwrap();
    assert_eq!(outcome.signals(), [PEER_ID]);

    let own = harness.memory.block(OWN_MEM);
    assert_eq!(
        own.load_u32(activation::STATUS),
        Ok(activation::STATUS_NOT_TRIGGERED)
    );

    // The consumer finishes and triggers its target, this node.
    let mut own = Activation::new(own.as_mut_slice(), 0).unwrap();
    assert_eq!(own.trigger(2_000), Ok(true));

    let complete = harness.node.cycle_complete(&mut harness.memory, 3_000);
    assert_eq!(complete, Ok(true));
}

/// The daemon leaves a client node's activation `INACTIVE` (and resets
/// it on every Pause); Start marks it `FINISHED` so the first cycle does
/// not recover a phantom previous cycle.
#[test]
fn start_marks_own_activation_finished() {
    let mut harness = running();
    let own = harness.memory.block(OWN_MEM);
    assert_eq!(
        own.load_u32(activation::STATUS),
        Ok(activation::STATUS_FINISHED)
    );

    harness.feed(&command(node_command::PAUSE)).unwrap();
    let own = harness.memory.block(OWN_MEM);
    own.store_u32(activation::STATUS, activation::STATUS_INACTIVE)
        .unwrap();
    harness.feed(&command(node_command::START)).unwrap();

    harness
        .node
        .driver_cycle(&mut harness.memory, 1_000, None)
        .unwrap();

    let own = harness.memory.block(OWN_MEM);
    assert_eq!(own.load_u64(activation::AWAKE_TIME), Ok(0), "no recovery");
    assert_eq!(own.load_u64(activation::FINISH_TIME), Ok(0), "no recovery");
}

/// Removing the active mix lets the next consumer take over: its IO area
/// receives the frames.
#[test]
fn next_mix_takes_over_after_active_mix_removed() {
    let mut harness = running();
    let next_io = IO_OFFSET + 128;

    harness.feed(&mix_info(5, ID_INVALID)).unwrap();
    harness.feed(&mix_info(7, 62)).unwrap();
    harness
        .feed(&port_set_io(7, GRAPH_MEM, next_io as u32))
        .unwrap();
    assert!(harness.take_events().is_empty(), "no extra viewer");

    let outcome = harness
        .node
        .driver_cycle(&mut harness.memory, 1_000, Some(1))
        .unwrap();
    assert!(outcome.published());

    let graph = harness.memory.block(GRAPH_MEM);
    assert_eq!(graph[next_io..next_io + 8], [2, 0, 0, 0, 1, 0, 0, 0]);
    assert_eq!(graph[IO_OFFSET..IO_OFFSET + 4], [0; 4], "old mix untouched");
}

/// A removed block takes its peers, IO areas and buffers along, so a
/// reused mem id never receives activation or frame writes.
#[test]
fn removed_block_drops_everything_in_it() {
    let mut harness = running();
    harness.feed(&remove_mem(GRAPH_MEM)).unwrap();

    let events = harness.take_events();
    assert!(events.contains(&Event::PeerRemoved { node_id: PEER_ID }));
    assert_eq!(
        events.last(),
        Some(&Event::UnmapMemory { mem_id: GRAPH_MEM })
    );

    // The daemon reuses the id for an unrelated block.
    harness.memory.block(GRAPH_MEM).fill(0xaa);
    harness.feed(&add_mem(GRAPH_MEM)).unwrap();

    let outcome = harness
        .node
        .driver_cycle(&mut harness.memory, 1_000, Some(0))
        .unwrap();
    assert!(outcome.signals().is_empty());
    assert!(!outcome.published());
    assert!(
        harness
            .memory
            .block(GRAPH_MEM)
            .iter()
            .all(|byte| *byte == 0xaa)
    );

    harness.feed(&remove_mem(BUFFER_MEM)).unwrap();
    assert!(harness.take_events().contains(&Event::BuffersCleared));
    assert_eq!(harness.node.buffer_layout(0), None);
}

#[test]
fn removing_own_activation_block_fails_closed() {
    let mut harness = running();

    let result = harness.feed(&remove_mem(OWN_MEM));
    assert_eq!(result, Err(Error::State("own activation memory removed")));
    assert!(harness.node.is_failed());
}
