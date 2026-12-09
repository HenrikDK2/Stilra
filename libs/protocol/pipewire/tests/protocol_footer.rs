//! Message footers: the registry generation is exposed, unknown entries
//! are skipped and a malformed footer is ignored.

mod protocol_support;

use protocol_support::{decode_bytes, message_with_footer};
use stilra_pipewire::protocol::Interface;
use stilra_pipewire::protocol::opcode::core_event;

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
