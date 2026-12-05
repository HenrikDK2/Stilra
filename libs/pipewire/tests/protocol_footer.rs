//! Message footers: the registry generation is exposed, unknown entries
//! are skipped and a malformed footer is ignored.

mod protocol_support;

use protocol_support::{decode_bytes, message_with_footer};
use stilra_pipewire::protocol::opcode::{core_event, footer};
use stilra_pipewire::protocol::{CoreEvent, DaemonEvent, Interface};

#[test]
fn footer_generation_is_exposed_and_unknown_entries_skipped() {
    let bytes = message_with_footer(
        0,
        core_event::REMOVE_ID,
        0,
        |builder| builder.int(9),
        |builder| {
            let entries = builder.push_struct();
            builder.id(99);
            let unknown = builder.push_struct();
            builder.string("future");
            builder.pop(unknown);
            builder.id(footer::GENERATION);
            let generation = builder.push_struct();
            builder.long(42);
            builder.pop(generation);
            builder.pop(entries);
        },
    );

    let message = decode_bytes(&bytes, Interface::Core).unwrap();

    assert_eq!(message.generation, Some(42));
    assert!(matches!(
        message.event,
        DaemonEvent::Core(CoreEvent::RemoveId { id: 9 })
    ));
}

#[test]
fn malformed_footer_is_ignored() {
    let bytes = message_with_footer(
        0,
        core_event::REMOVE_ID,
        0,
        |builder| builder.int(9),
        |builder| builder.string("not a footer struct"),
    );

    let message = decode_bytes(&bytes, Interface::Core).unwrap();

    assert_eq!(message.generation, None);
}
