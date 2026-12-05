//! Damaged frames and daemon messages fail cleanly: no panic, hang or huge allocation.

mod protocol_support;

use protocol_support::every_event;
use stilra_pipewire::abi::{activation, io_buffers, status};
use stilra_pipewire::activation::Driver;
use stilra_pipewire::activation::{Activation, ClockUpdate, Fraction};
use stilra_pipewire::frame;
use stilra_pipewire::pod::Pod;
use stilra_pipewire::protocol::{Interface, decode};
use stilra_pipewire::shm::{SharedWords, io_buffers as shared_io_buffers};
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

/// Activation region as a daemon peer maps it: right version, then every
/// field filled with a distinct value so mutations land on meaningful bytes.
fn activation_sample() -> Vec<u8> {
    let mut region: Vec<u8> = (0..activation::SIZE).map(|index| index as u8).collect();
    region.store_u32(activation::SERVER_VERSION, 1).unwrap();
    region
        .store_u32(activation::STATUS, activation::STATUS_FINISHED)
        .unwrap();

    region
}

/// Peers write shared memory, so any byte may change between reads. Readers
/// and the driver cycle must return errors or values, never panic or hang.
#[test]
fn shared_memory_readers_survive_damaged_regions() {
    let valid = activation_sample();
    let ports = io_buffers_bytes();
    let samples: [&[u8]; 3] = [&valid, &ports, &valid[..activation::SIZE / 2]];

    robustness("pipewire shm", &samples, |bytes| {
        let mut region = bytes.to_vec();

        for offset in [0, 4, bytes.len().saturating_sub(4), bytes.len()] {
            let _ = shared_io_buffers::read(region.as_slice(), offset);
            let _ = region.load_u64(offset);
            let _ = region.fetch_sub_u32(offset, 1);
        }

        let Ok(mut peer) = Activation::new(region.as_mut_slice(), 0) else {
            return;
        };

        let _ = peer.check_version();
        let _ = peer.clock();
        let _ = peer.position_offset();
        let _ = peer.xrun_count();
        let _ = peer.activate();
        let _ = peer.trigger(1);

        let mut driver = Driver::new();
        let update = ClockUpdate {
            nsec: 1_000,
            next_nsec: 2_000,
            duration: 256,
            rate: Fraction {
                num: 1,
                denom: 48_000,
            },
        };

        let _ = driver.prepare_target(&mut peer);
        let _ = driver.begin_cycle(&mut peer, &update);
        let _ = driver.commit(&mut peer);
        let _ = driver.complete_cycle(&mut peer, 1_500, 1_800, 0);
    });
}

fn io_buffers_bytes() -> Vec<u8> {
    let mut port = vec![0; io_buffers::SIZE];
    port.store_u32(io_buffers::STATUS, status::HAVE_DATA)
        .unwrap();

    port
}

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
