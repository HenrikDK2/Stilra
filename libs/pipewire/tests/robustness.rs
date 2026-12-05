//! Damaged frames and daemon messages fail cleanly: no panic, hang or huge allocation.

mod protocol_support;

use protocol_support::every_event;
use stilra_pipewire::frame;
use stilra_pipewire::pod::Pod;
use stilra_pipewire::protocol::{Interface, decode};
use stilra_test::{AllocationProbe, robustness};

#[global_allocator]
static ALLOCATOR: AllocationProbe = AllocationProbe;

const INTERFACES: [Interface; 4] = [
    Interface::Core,
    Interface::Client,
    Interface::Registry,
    Interface::ClientNode,
];

const MAX_PAYLOAD: usize = 1 << 20;

#[test]
fn decoders_survive_damaged_messages() {
    let events = every_event();
    let samples: Vec<&[u8]> = events.iter().map(|event| event.bytes.as_slice()).collect();

    robustness("pipewire", &samples, |bytes| {
        if let Ok(Some(message)) = frame::decode(bytes, MAX_PAYLOAD) {
            for interface in INTERFACES {
                let _ = decode(&message, interface);
            }
        }

        let _ = Pod::parse(bytes);
        let _ = Pod::parse_prefix(bytes);
    });
}
