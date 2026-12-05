//! Follower cycle: another node drives and wakes this node through the
//! own eventfd.

mod client_node_support;

use client_node_support::*;
use stilra_pipewire::Error;
use stilra_pipewire::abi::{activation, clock};
use stilra_pipewire::shm::SharedWords;

/// Mem id of the driving node's activation.
const DRIVER_MEM: u32 = 4;

const DRIVER_ID: u32 = 77;

/// [`running`] node moved under driver [`DRIVER_ID`]: position IO in the
/// driver's activation, the driver and the consumer as targets waiting
/// for this node (`pending = 1`), and the own activation as stale self
/// target.
fn following() -> Harness {
    let mut harness = running();

    let mut driver = activation_block(activation::SIZE, 1);
    driver.store_u32(CLOCK + clock::ID, DRIVER_ID).unwrap();
    waiting_target(&mut driver, 0);
    harness.add_mem(DRIVER_MEM, driver);

    waiting_target(harness.memory.block(GRAPH_MEM), PEER_OFFSET);

    let size = activation::SIZE as u32;
    let script = [
        set_position_io(DRIVER_MEM, activation::POSITION as u32),
        set_activation(OWN_ID, OWN_MEM, 0, size),
        set_activation(DRIVER_ID, DRIVER_MEM, 0, size),
    ];

    for bytes in &script {
        harness.feed(bytes).unwrap();
    }

    harness.take_events();

    harness
}

fn waiting_target(block: &mut [u8], base: usize) {
    block
        .store_u32(base + activation::STATUS, activation::STATUS_NOT_TRIGGERED)
        .unwrap();
    block
        .store_i32(base + activation::STATE0_PENDING, 1)
        .unwrap();
}

#[test]
fn wakeup_publishes_and_triggers_targets_but_not_self() {
    let mut harness = following();
    assert_eq!(harness.node.is_driving(&mut harness.memory), Ok(false));

    let own = harness.memory.block(OWN_MEM);
    own.store_u32(activation::STATUS, activation::STATUS_TRIGGERED)
        .unwrap();
    own.store_i32(activation::STATE0_PENDING, 1).unwrap();

    let outcome = harness
        .node
        .follower_cycle(&mut harness.memory, 5_000, Some(1))
        .unwrap()
        .expect("woken");

    assert!(outcome.published());
    assert_eq!(outcome.signals(), [PEER_ID, DRIVER_ID]);

    let own = harness.memory.block(OWN_MEM);
    assert_eq!(
        own.load_u32(activation::STATUS),
        Ok(activation::STATUS_FINISHED)
    );
    assert_eq!(own.load_u64(activation::AWAKE_TIME), Ok(5_000));
    assert_eq!(own.load_u64(activation::FINISH_TIME), Ok(5_000));
    assert_eq!(
        own.load_i32(activation::STATE0_PENDING),
        Ok(1),
        "never self-triggered"
    );

    let graph = harness.memory.block(GRAPH_MEM);
    assert_eq!(graph[IO_OFFSET..IO_OFFSET + 8], [2, 0, 0, 0, 1, 0, 0, 0]);

    let driver = harness.memory.block(DRIVER_MEM);
    assert_eq!(
        driver.load_u32(activation::STATUS),
        Ok(activation::STATUS_TRIGGERED)
    );
    assert_eq!(driver.load_u64(activation::SIGNAL_TIME), Ok(5_000));

    // The status is FINISHED now: another wakeup is spurious.
    let spurious = harness
        .node
        .follower_cycle(&mut harness.memory, 6_000, None);
    assert_eq!(spurious, Ok(None));
}

#[test]
fn each_role_refuses_the_other_cycle() {
    let mut harness = following();
    let driving = harness.node.driver_cycle(&mut harness.memory, 1, None);
    assert_eq!(driving, Err(Error::State("node is not driving")));

    let mut harness = running();
    let following = harness.node.follower_cycle(&mut harness.memory, 1, None);
    assert_eq!(following, Err(Error::State("node is driving")));
}

#[test]
fn follower_position_io_records_driver() {
    let mut harness = following();
    let own = harness.memory.block(OWN_MEM);

    assert_eq!(own.load_u32(activation::ACTIVE_DRIVER_ID), Ok(DRIVER_ID));
    assert_eq!(
        own.load_u32(CLOCK + clock::ID),
        Ok(OWN_ID),
        "own clock unchanged"
    );
}
