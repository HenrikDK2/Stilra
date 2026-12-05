//! Transport, memory, peer activations and port mixes.

mod client_node_support;

use client_node_support::*;
use stilra_pipewire::Error;
use stilra_pipewire::abi::data_type;
use stilra_pipewire::node::{Event, MAX_EXTRA_VIEWERS};
use stilra_pipewire::protocol::ID_INVALID;
use stilra_pipewire::protocol::opcode::{client_node_event, client_node_method};

#[test]
fn transport_gates_activation_and_sets_active() {
    let mut harness = Harness::created(&config());
    harness.feed(&add_mem(OWN_MEM)).unwrap();

    let map = Event::MapMemory {
        mem_id: OWN_MEM,
        mem_type: data_type::MEM_FD,
        fd_index: 0,
        flags: 0b1011,
    };

    assert_eq!(harness.take_events(), [map]);
    harness.memory.map(OWN_MEM, activation_block(4096, 1));
    harness.feed(&transport(OWN_MEM, 0)).unwrap();

    let transport_event = Event::Transport {
        read_fd_index: 0,
        write_fd_index: 1,
    };

    assert_eq!(harness.take_events(), [transport_event]);

    let block = harness.memory.block(OWN_MEM);
    assert_eq!(block[540..544], 1u32.to_le_bytes(), "client_version");

    let sent = harness.take_sent();
    assert_eq!(sent[0].header.opcode, client_node_method::SET_ACTIVE);
    assert_eq!(sent[0].fields().next_bool(), Ok(true));

    harness.node.set_active(false, &mut harness.outbox).unwrap();
    assert_eq!(harness.take_sent()[0].fields().next_bool(), Ok(false));
}

#[test]
fn activation_version_mismatch_fails_closed() {
    let mut harness = Harness::created(&config());
    harness.add_mem(OWN_MEM, activation_block(4096, 0));
    let error = harness.feed(&transport(OWN_MEM, 0)).unwrap_err();

    assert!(matches!(error, Error::VersionMismatch { found: 0, .. }));
    assert!(harness.take_events().contains(&Event::Failed(error)));

    let mut harness = Harness::transported(&config());
    harness.add_mem(GRAPH_MEM, activation_block(GRAPH_SIZE, 2));
    let peer = set_activation(50, GRAPH_MEM, 0, 2312);

    assert!(matches!(
        harness.feed(&peer),
        Err(Error::VersionMismatch { found: 2, .. })
    ));
    assert!(harness.node.is_failed());
}

#[test]
fn unmapped_or_unknown_memory_fails_closed() {
    let mut harness = Harness::created(&config());
    harness.feed(&add_mem(OWN_MEM)).unwrap();
    assert!(matches!(
        harness.feed(&transport(OWN_MEM, 0)),
        Err(Error::State(_))
    ));

    let mut harness = Harness::created(&config());
    assert_eq!(
        harness.feed(&transport(9, 0)),
        Err(Error::Malformed("unknown mem id"))
    );
}

#[test]
fn set_activation_adds_replaces_and_removes_peers() {
    let mut harness = Harness::transported(&config());
    harness.add_mem(GRAPH_MEM, activation_block(GRAPH_SIZE, 1));
    harness.take_events();

    harness
        .feed(&set_activation(50, GRAPH_MEM, 0, 2312))
        .unwrap();
    let added = Event::PeerAdded {
        node_id: 50,
        signal_fd_index: 0,
    };

    assert_eq!(harness.take_events(), [added]);

    harness.feed(&set_activation(50, ID_INVALID, 0, 0)).unwrap();
    harness.feed(&set_activation(51, ID_INVALID, 0, 0)).unwrap();
    assert_eq!(harness.take_events(), [Event::PeerRemoved { node_id: 50 }]);

    // Signalfd -1 removes the peer even with a mem id, and so does
    // mem id SPA_ID_INVALID with an fd.
    harness
        .feed(&set_activation(50, GRAPH_MEM, 0, 2312))
        .unwrap();
    harness.take_events();

    let without_fd = message(NODE_ID, client_node_event::SET_ACTIVATION, 0, |builder| {
        int(builder, 50);
        builder.fd(-1);
        int(builder, GRAPH_MEM);
        int(builder, 0);
        int(builder, 2312);
    });

    harness.feed(&without_fd).unwrap();
    assert_eq!(harness.take_events(), [Event::PeerRemoved { node_id: 50 }]);

    harness
        .feed(&set_activation(50, GRAPH_MEM, 0, 2312))
        .unwrap();
    harness.take_events();

    let invalid_mem = message(NODE_ID, client_node_event::SET_ACTIVATION, 1, |builder| {
        int(builder, 50);
        builder.fd(0);
        int(builder, ID_INVALID);
        int(builder, 0);
        int(builder, 0);
    });

    harness.feed(&invalid_mem).unwrap();
    assert_eq!(harness.take_events(), [Event::PeerRemoved { node_id: 50 }]);

    // A short area fails closed.
    assert!(harness.feed(&set_activation(52, GRAPH_MEM, 0, 64)).is_err());
}

#[test]
fn second_mix_is_refused_and_reported() {
    let mut harness = negotiated(None);

    harness.feed(&mix_info(6, 61)).unwrap();
    let extra = Event::ExtraViewer {
        mix_id: 6,
        peer_id: 61,
    };

    assert_eq!(harness.take_events(), [extra]);

    harness.feed(&mix_info(6, ID_INVALID)).unwrap();
    assert_eq!(
        harness.take_events(),
        [Event::ExtraViewerGone { mix_id: 6 }]
    );

    // Removing the active mix frees the slot: the next consumer is not an
    // extra viewer. Frame delivery: client_node_cycle_state.rs.
    harness.feed(&mix_info(5, ID_INVALID)).unwrap();
    harness.feed(&mix_info(7, 62)).unwrap();
    assert!(harness.take_events().is_empty());
}

/// Every reported extra viewer can later be reported gone; one more than
/// the table holds fails closed instead of going untracked.
#[test]
fn extra_viewers_beyond_table_fail_closed() {
    let mut harness = negotiated(None);
    let extras = MAX_EXTRA_VIEWERS as u32;

    for mix_id in 10..10 + extras {
        harness.feed(&mix_info(mix_id, mix_id + 100)).unwrap();
    }

    assert_eq!(harness.take_events().len(), MAX_EXTRA_VIEWERS);

    let overflow = harness.feed(&mix_info(10 + extras, 999));
    assert_eq!(overflow, Err(Error::TooLarge));
    assert!(harness.node.is_failed());
}

/// IO areas past their block or misaligned fail closed when they arrive,
/// as `pw_memblock_map` refuses them, not on a later cycle.
#[test]
fn io_areas_outside_their_block_fail_closed() {
    let cases = [
        port_set_io(5, GRAPH_MEM, 0x7fff_fff1),
        port_set_io(5, GRAPH_MEM, GRAPH_SIZE as u32 - 4),
        port_set_io(5, GRAPH_MEM, 4),
        set_position_io(GRAPH_MEM, GRAPH_SIZE as u32 - 64),
    ];

    for bytes in &cases {
        let mut harness = negotiated(None);
        harness.add_mem(GRAPH_MEM, vec![0; GRAPH_SIZE]);

        assert!(harness.feed(bytes).is_err());
        assert!(harness.node.is_failed());
    }
}
