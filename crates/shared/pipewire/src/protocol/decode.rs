//! Single entry point turning a framed daemon message into a typed event.

use super::Interface;
use super::core_events::{
    ClientEvent, CoreEvent, RegistryEvent, decode_client, decode_core, decode_registry,
};

use super::node_events::{ClientNodeEvent, decode_client_node};
use super::opcode::footer;
use super::reader::Reader;
use crate::frame::Frame;
use crate::pod::Pod;
use crate::{Error, Result};

/// A decoded daemon message, borrowing strings, dicts and pods from the
/// frame payload.
#[derive(Clone, Debug)]
pub struct DaemonMessage<'a> {
    pub event: DaemonEvent<'a>,
    /// Server registry generation from the message footer, when present.
    /// A malformed footer is ignored, as libpipewire does.
    pub generation: Option<u64>,
}

/// Event of one of the interfaces this codec knows.
#[derive(Clone, Debug)]
pub enum DaemonEvent<'a> {
    Core(CoreEvent<'a>),
    Client(ClientEvent<'a>),
    Registry(RegistryEvent<'a>),
    ClientNode(ClientNodeEvent<'a>),
}

/// Decodes `frame`, addressed to an object of `interface`.
///
/// The caller maps `frame.header.object_id` to its interface: core and
/// client have fixed ids ([`super::CORE_ID`], [`super::CLIENT_ID`]);
/// registry and client-node ids are the `new_id`s the caller chose.
/// Fails with [`Error::UnknownOpcode`] for an opcode the interface does
/// not define, and closed on any malformed payload or fd index not below
/// the header's `n_fds`. Extra trailing fields are ignored, like libspa.
pub fn decode<'a>(frame: &Frame<'a>, interface: Interface) -> Result<DaemonMessage<'a>> {
    let header = frame.header;
    let (body, rest) = Pod::parse_prefix(frame.payload)?;
    let mut reader = Reader::new(body.as_struct()?, header.n_fds);
    let opcode = header.opcode;

    let event = match interface {
        Interface::Core => decode_core(opcode, &mut reader)?.map(DaemonEvent::Core),
        Interface::Client => decode_client(opcode, &mut reader)?.map(DaemonEvent::Client),
        Interface::Registry => decode_registry(opcode, &mut reader)?.map(DaemonEvent::Registry),
        Interface::ClientNode => {
            decode_client_node(opcode, &mut reader)?.map(DaemonEvent::ClientNode)
        }
    };

    let event = event.ok_or(Error::UnknownOpcode {
        object: header.object_id,
        opcode,
    })?;

    Ok(DaemonMessage {
        event,
        generation: footer_generation(rest),
    })
}

/// Reads the version 3 footer `Struct { [Id opcode, Struct { ... }]* }`
/// tolerantly (`pre_demarshal` in
/// `src/modules/module-protocol-native.c`): unknown entries are skipped,
/// a malformed footer yields `None`.
fn footer_generation(rest: &[u8]) -> Option<u64> {
    if rest.is_empty() {
        return None;
    }

    let (pod, _) = Pod::parse_prefix(rest).ok()?;
    let mut entries = pod.as_struct().ok()?;
    let mut generation = None;

    while let Ok(opcode) = entries.next_id() {
        let Ok(mut entry) = entries.next_struct() else {
            break;
        };

        if opcode == footer::GENERATION {
            generation = entry.next_long().ok().map(|value| value as u64);
        }
    }

    generation
}
