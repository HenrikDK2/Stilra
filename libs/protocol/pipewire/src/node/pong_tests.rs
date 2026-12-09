//! Pongs held while PortBuffers is pending stay bounded.

use super::buffers::{BufferSet, MAX_HELD_PONGS};
use super::{ClientNode, Config, Outbox};
use crate::pod::Rectangle;

#[test]
fn ping_flood_while_buffers_pending_fails_instead_of_growing() {
    let size = Rectangle {
        width: 64,
        height: 64,
    };

    let mut outbox = Outbox::new();
    let mut node = ClientNode::connect(&Config::video("pong-test", size, 30), &mut outbox).unwrap();

    node.buffers = Some(BufferSet::pending_for_test());

    let mut failed = false;

    for seq in 0..(MAX_HELD_PONGS as i32 * 4) {
        if node.pong(2, seq, &mut outbox).is_err() {
            failed = true;
            break;
        }
    }

    assert!(failed, "held pongs must be capped");
    assert!(node.held_pongs.len() <= MAX_HELD_PONGS);
}
