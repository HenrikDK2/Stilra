//! Client-node handshake: messages sent, version gate, node creation,
//! registration, liveness and failure handling.

mod client_node_support;

use client_node_support::*;
use shared_pipewire::Error;
use shared_pipewire::node::{ClientNode, Event, Outbox};
use shared_pipewire::protocol::opcode::{
    client_node_method, core_event, core_method, registry_event,
};

use shared_pipewire::protocol::{ClientMessage, Interface, flags};

#[test]
fn connect_sends_hello_properties_registry_and_sync() {
    let harness = Harness::connect(&config());

    let expected = encoded(
        0,
        &[
            ClientMessage::Hello { version: 4 },
            ClientMessage::UpdateProperties {
                props: &CLIENT_PROPS,
            },
            ClientMessage::GetRegistry {
                version: 3,
                new_id: REGISTRY_ID,
            },
            ClientMessage::Sync { id: 0 },
        ],
    );

    assert_eq!(harness.outbox.bytes, expected);
    assert!(harness.outbox.fds.is_empty());
}

#[test]
fn gate_passes_and_creates_node_with_update_and_port_update() {
    let mut harness = Harness::connect(&config());
    harness.take_sent();

    harness.feed(&core_info("1.6.11")).unwrap();
    harness.feed(&factory_global("6")).unwrap();
    assert!(harness.take_sent().is_empty(), "no node before the sync");

    harness.feed(&done(HANDSHAKE_DONE_SEQ)).unwrap();
    let sent = harness.take_sent();
    let opcodes: Vec<(u32, u8)> = sent
        .iter()
        .map(|message| (message.header.object_id, message.header.opcode))
        .collect();

    assert_eq!(
        opcodes,
        [
            (0, core_method::CREATE_OBJECT),
            (NODE_ID, client_node_method::UPDATE),
            (NODE_ID, client_node_method::PORT_UPDATE),
        ]
    );

    let mut create = sent[0].fields();
    assert_eq!(create.next_string(), Ok("client-node"));
    assert_eq!(create.next_string(), Ok(Interface::ClientNode.type_name()));
    assert_eq!(create.next_int(), Ok(6));

    let props = create.next_struct().unwrap().next_dict().unwrap();
    assert_eq!(props.get("media.class"), Some("Video/Source"));
    assert_eq!(props.get("node.name"), Some("wm-share-7"));
    assert_eq!(props.get("node.description"), Some("wm: DP-1"));
    assert_eq!(props.get("node.driver"), Some("true"));
    assert_eq!(props.get("node.dont-reconnect"), Some("true"));
    assert_eq!(props.get("node.autoconnect"), None);
    assert_eq!(create.next_int(), Ok(NODE_ID as i32));

    let mut update = sent[1].fields();
    let update_mask = flags::node_update::PARAMS | flags::node_update::INFO;
    assert_eq!(update.next_int(), Ok(update_mask as i32));
    assert_eq!(update.next_int(), Ok(0));

    let mut info = update.next_struct().unwrap();
    assert_eq!(info.next_int(), Ok(0));
    assert_eq!(info.next_int(), Ok(1));
    assert!(harness.take_events().is_empty());
}

#[test]
fn core_version_mismatch_fails_closed() {
    let mut harness = Harness::connect(&config());

    let error = harness.feed(&core_info("1.4.9")).unwrap_err();
    assert!(matches!(error, Error::VersionMismatch { found: 104, .. }));
    assert_eq!(harness.take_events(), [Event::Failed(error)]);
    assert!(harness.node.is_failed());

    // Everything after the failure is refused, including the sync.
    assert!(harness.feed(&done(HANDSHAKE_DONE_SEQ)).is_err());
    assert!(harness.take_events().is_empty());
}

#[test]
fn client_node_version_mismatch_fails_closed() {
    let mut harness = Harness::connect(&config());
    harness.feed(&core_info("1.6.11")).unwrap();

    let error = harness.feed(&factory_global("5")).unwrap_err();
    assert_eq!(
        error,
        Error::VersionMismatch {
            what: "client-node interface version",
            expected: 6,
            found: 5,
        }
    );
    assert!(harness.node.is_failed());
}

#[test]
fn sync_without_factory_or_core_info_fails() {
    let mut harness = Harness::connect(&config());
    harness.feed(&core_info("1.6.2")).unwrap();
    assert!(harness.feed(&done(HANDSHAKE_DONE_SEQ)).is_err());

    let mut harness = Harness::connect(&config());
    harness.feed(&factory_global("6")).unwrap();
    assert!(harness.feed(&done(HANDSHAKE_DONE_SEQ)).is_err());
}

#[test]
fn other_done_does_not_end_handshake() {
    let mut harness = Harness::connect(&config());
    harness.take_sent();
    harness.feed(&done(0x4000_0001)).unwrap();

    assert!(harness.take_sent().is_empty());
    assert!(!harness.node.is_failed());
}

#[test]
fn ping_is_answered_with_pong() {
    let mut harness = Harness::created(&config());
    let ping = message(0, core_event::PING, 0, |builder| {
        int(builder, 0);
        builder.int(0x4000_0042);
    });

    harness.feed(&ping).unwrap();
    let sent = harness.take_sent();

    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].header.opcode, core_method::PONG);

    let mut reply = sent[0].fields();
    assert_eq!(reply.next_int(), Ok(0));
    assert_eq!(reply.next_int(), Ok(0x4000_0042));
}

#[test]
fn daemon_error_fails_node() {
    let mut harness = Harness::created(&config());
    let error = message(0, core_event::ERROR, 0, |builder| {
        int(builder, NODE_ID);
        int(builder, 5);
        builder.int(-22);
        builder.string("bad");
    });

    harness.feed(&error).unwrap_err();
    let expected = Error::Remote {
        id: NODE_ID,
        res: -22,
        message: "bad".into(),
    };

    assert_eq!(harness.take_events(), [Event::Failed(expected)]);
}

fn bound_props(global_id: u32) -> Vec<u8> {
    message(0, core_event::BOUND_PROPS, 0, |builder| {
        int(builder, NODE_ID);
        int(builder, global_id);
        builder.dict([("object.serial", "1999")]);
    })
}

fn node_global(id: u32, name: &str, serial: &str) -> Vec<u8> {
    let props = [("node.name", name), ("object.serial", serial)];

    global(id, "PipeWire:Interface:Node", &props)
}

#[test]
fn node_bound_after_bound_id_and_registry_global_in_either_order() {
    let bound = Event::NodeBound {
        global_id: 45,
        serial: 2001,
    };

    let mut harness = Harness::created(&config());
    harness.feed(&bound_props(45)).unwrap();
    assert!(harness.take_events().is_empty(), "waits for the global");
    harness.feed(&node_global(44, "other", "2000")).unwrap();
    harness
        .feed(&node_global(45, "wm-share-7", "2001"))
        .unwrap();
    assert_eq!(harness.take_events(), std::slice::from_ref(&bound));

    let mut harness = Harness::created(&config());
    harness
        .feed(&node_global(45, "wm-share-7", "2001"))
        .unwrap();
    harness.feed(&bound_props(45)).unwrap();
    assert_eq!(harness.take_events(), [bound]);
}

#[test]
fn node_global_removed_or_node_removed_fails() {
    let mut harness = Harness::created(&config());
    harness.feed(&bound_props(45)).unwrap();

    let remove = message(REGISTRY_ID, registry_event::GLOBAL_REMOVE, 0, |builder| {
        int(builder, 45);
    });

    assert!(harness.feed(&remove).is_err());

    let mut harness = Harness::created(&config());
    let remove_id = message(0, core_event::REMOVE_ID, 0, |builder| {
        int(builder, NODE_ID);
    });

    assert!(harness.feed(&remove_id).is_err());
}

#[test]
fn destroy_removes_node_and_ignores_later_messages() {
    let mut harness = Harness::created(&config());
    harness.node.destroy(&mut harness.outbox).unwrap();
    let sent = harness.take_sent();

    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].header.opcode, core_method::DESTROY);
    assert_eq!(sent[0].fields().next_int(), Ok(NODE_ID as i32));
    assert_eq!(harness.feed(&done(1)), Ok(()));

    // Before the node exists there is nothing to destroy.
    let mut outbox = Outbox::new();
    let mut node = ClientNode::connect(&config(), &mut outbox).unwrap();
    outbox.clear();
    node.destroy(&mut outbox).unwrap();
    assert!(outbox.is_empty());
}

#[test]
fn messages_for_unknown_objects_fail_closed() {
    let mut harness = Harness::connect(&config());

    // The node object does not exist before the gate passed.
    assert!(harness.feed(&transport(OWN_MEM, 0)).is_err());

    let mut harness = Harness::created(&config());
    let stray = message(77, 0, 0, |builder| int(builder, 1));
    assert_eq!(
        harness.feed(&stray),
        Err(Error::Malformed("message for unknown object"))
    );
}

#[test]
fn garbage_messages_fail_closed_without_panic() {
    let valid = [
        core_info("1.6.11"),
        factory_global("6"),
        transport(OWN_MEM, 0),
        use_buffers(2, flags::use_buffers::ALLOC, &METAS),
        mix_info(5, 60),
        set_activation(50, GRAPH_MEM, 0, 2312),
    ];

    for bytes in &valid {
        for cut in 16..bytes.len() {
            let mut truncated = bytes[..cut].to_vec();
            let payload = (cut - 16) as u32;
            truncated[4..8].copy_from_slice(&(payload | (bytes[7] as u32) << 24).to_le_bytes());
            let mut harness = Harness::created(&config());
            let _ = harness.feed(&truncated);
        }

        for index in 16..bytes.len() {
            for flip in [0x01u8, 0x80, 0xff] {
                let mut flipped = bytes.clone();
                flipped[index] ^= flip;
                let mut harness = Harness::created(&config());
                let _ = harness.feed(&flipped);
            }
        }
    }

    let unknown_opcode = message(NODE_ID, 200, 0, |builder| int(builder, 1));
    let mut harness = Harness::created(&config());
    assert!(harness.feed(&unknown_opcode).is_err());
    assert!(harness.node.is_failed());
}
