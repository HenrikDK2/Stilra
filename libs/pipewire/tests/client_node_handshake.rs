//! Client-node handshake: messages sent, version gate, node creation,
//! registration, liveness and failure handling.

mod client_node_support;

use client_node_support::*;
use stilra_pipewire::Error;
use stilra_pipewire::abi::PIPEWIRE_VERSION;
use stilra_pipewire::node::{ClientNode, Event, Outbox};
use stilra_pipewire::protocol::opcode::{
    client_method, client_node_method, core_event, core_method, registry_event,
};

use stilra_pipewire::protocol::{ClientMessage, Interface, flags};

#[test]
fn connect_sends_hello_properties_and_creates_node_without_registry() {
    let mut harness = Harness::connect(&config());
    assert!(harness.outbox.fds.is_empty());

    let expected = encoded(
        0,
        &[
            ClientMessage::Hello { version: 4 },
            ClientMessage::UpdateProperties {
                props: &CLIENT_PROPS,
            },
        ],
    );

    assert!(harness.outbox.bytes.starts_with(&expected));

    let sent = harness.take_sent();
    let opcodes: Vec<(u32, u8)> = sent
        .iter()
        .map(|message| (message.header.object_id, message.header.opcode))
        .collect();

    assert_eq!(
        opcodes,
        [
            (0, core_method::HELLO),
            (1, client_method::UPDATE_PROPERTIES),
            (0, core_method::CREATE_OBJECT),
            (NODE_ID, client_node_method::UPDATE),
            (NODE_ID, client_node_method::PORT_UPDATE),
        ]
    );

    let mut create = sent[2].fields();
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
    assert_eq!(NODE_ID, 2, "first free proxy id after core and client");

    let mut update = sent[3].fields();
    let update_mask = flags::node_update::PARAMS | flags::node_update::INFO;
    assert_eq!(update.next_int(), Ok(update_mask as i32));
    assert_eq!(update.next_int(), Ok(0));

    let mut info = update.next_struct().unwrap();
    assert_eq!(info.next_int(), Ok(0));
    assert_eq!(info.next_int(), Ok(1));
    assert!(harness.take_events().is_empty());
}

#[test]
fn pinned_core_version_passes_silently() {
    let mut harness = Harness::connect(&config());
    harness.take_sent();

    assert_eq!(PIPEWIRE_VERSION, "1.6.11");
    harness.feed(&core_info(PIPEWIRE_VERSION)).unwrap();
    assert!(harness.take_sent().is_empty());
    assert!(harness.take_events().is_empty());
    assert!(!harness.node.is_failed());
}

#[test]
fn core_version_other_than_pinned_fails_closed() {
    let mut harness = Harness::connect(&config());

    let error = harness.feed(&core_info("1.4.9")).unwrap_err();
    assert!(matches!(error, Error::VersionMismatch { found: 10409, .. }));
    assert_eq!(harness.take_events(), [Event::Failed(error)]);
    assert!(harness.node.is_failed());

    // Everything after the failure is refused.
    assert!(harness.feed(&done(1)).is_err());
    assert!(harness.take_events().is_empty());

    // Another patch release of the pinned minor fails too.
    for version in ["1.6.10", "1.6.12", "1.6.11.1", "1.6.11-rc1", ""] {
        let mut harness = Harness::connect(&config());
        let error = harness.feed(&core_info(version)).unwrap_err();

        assert!(
            matches!(
                error,
                Error::VersionMismatch {
                    expected: 10611,
                    ..
                }
            ),
            "{version}: {error:?}"
        );
    }
}

#[test]
fn transport_before_core_info_fails_closed() {
    let mut harness = Harness::connect(&config());
    harness.add_mem(
        OWN_MEM,
        activation_block(stilra_pipewire::abi::activation::SIZE, 1),
    );

    assert_eq!(
        harness.feed(&transport(OWN_MEM, 0)),
        Err(Error::State("no core info before transport"))
    );
}

#[test]
fn registry_messages_fail_closed() {
    let mut harness = Harness::created(&config());
    let global_remove = message(3, registry_event::GLOBAL_REMOVE, 0, |builder| {
        int(builder, 45);
    });

    assert_eq!(
        harness.feed(&global_remove),
        Err(Error::Malformed("message for unknown object"))
    );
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

#[test]
fn node_bound_from_bound_props_id_and_serial() {
    let mut harness = Harness::created(&config());
    assert_eq!(harness.node.global_id(), None);

    // BoundProps for other proxies and BoundId are not the node's binding.
    harness
        .feed(&bound_props(1, 30, &[("object.serial", "31")]))
        .unwrap();
    let bound_id = message(0, core_event::BOUND_ID, 0, |builder| {
        int(builder, NODE_ID);
        int(builder, 45);
    });
    harness.feed(&bound_id).unwrap();
    assert!(harness.take_events().is_empty());

    let props = [("object.serial", "2001"), ("node.name", "wm-share-7")];
    harness.feed(&bound_props(NODE_ID, 45, &props)).unwrap();

    let bound = Event::NodeBound {
        global_id: 45,
        serial: 2001,
    };

    assert_eq!(harness.take_events(), [bound]);
    assert_eq!(harness.node.global_id(), Some(45));
    assert!(harness.take_sent().is_empty());
}

#[test]
fn bound_props_without_serial_or_twice_fails_closed() {
    let mut harness = Harness::created(&config());
    let error = harness.feed(&bound_props(NODE_ID, 45, &[])).unwrap_err();
    assert_eq!(error, Error::Malformed("node bound without object.serial"));

    let mut harness = Harness::created(&config());
    let props = [("object.serial", "2001")];
    harness.feed(&bound_props(NODE_ID, 45, &props)).unwrap();

    assert_eq!(
        harness.feed(&bound_props(NODE_ID, 45, &props)),
        Err(Error::State("node bound twice"))
    );
}

#[test]
fn node_removed_fails() {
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

    // The node exists from connect on, so destroy right after it
    // removes it too; a second destroy writes nothing.
    let mut outbox = Outbox::new();
    let mut node = ClientNode::connect(&config(), &mut outbox).unwrap();
    outbox.clear();
    node.destroy(&mut outbox).unwrap();
    assert!(!outbox.is_empty());

    outbox.clear();
    node.destroy(&mut outbox).unwrap();
    assert!(outbox.is_empty());
}

#[test]
fn messages_for_unknown_objects_fail_closed() {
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
        bound_props(NODE_ID, 45, &[("object.serial", "2001")]),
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
