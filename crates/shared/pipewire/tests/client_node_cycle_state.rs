//! Cycle entry points across node state changes: failure, start and
//! the own activation as its own target.

mod client_node_support;

use client_node_support::*;
use shared_pipewire::Error;
use shared_pipewire::protocol::opcode::core_event;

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
    let cycle = harness.node.driver_cycle(&mut harness.memory, 1_000, Some(0));
    assert_eq!(cycle.err(), failed);

    let complete = harness.node.cycle_complete(&mut harness.memory, 1_000);
    assert_eq!(complete.err(), failed);

    let recycle = harness.node.recycle_state(&mut harness.memory);
    assert_eq!(recycle.err(), failed);
    assert_eq!(harness.node.buffer_layout(0), None);

    let graph = harness.memory.block(GRAPH_MEM);
    assert_eq!(graph[IO_OFFSET..IO_OFFSET + 4], [0; 4], "nothing published");
}
