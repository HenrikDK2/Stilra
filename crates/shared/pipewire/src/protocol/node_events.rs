//! Client-node v6 events, daemon to client
//! (`src/modules/module-client-node/protocol-native.c`).

use super::Direction;
use super::buffers::Buffers;
use super::opcode::client_node_event;
use super::reader::Reader;
use crate::Result;
use crate::pod::{Dict, Object};

/// Events on a client-node object.
///
/// Mem ids refer to blocks announced with Core AddMem; [`super::ID_INVALID`]
/// as mem id clears an area. Fd indices refer to the fds of this message.
#[derive(Clone, Debug)]
pub enum ClientNodeEvent<'a> {
    /// Node activation area and its eventfds (legacy transport).
    Transport {
        read_fd_index: usize,
        write_fd_index: usize,
        mem_id: u32,
        offset: u32,
        size: u32,
    },
    /// Set or clear (`param: None`) a node param.
    SetParam {
        id: u32,
        flags: u32,
        param: Option<Object<'a>>,
    },
    /// Map node IO area `id` ([`crate::abi::io_type`]).
    SetIo {
        id: u32,
        mem_id: u32,
        offset: u32,
        size: u32,
    },
    /// Node event object.
    Event(Object<'a>),
    /// Node command object (Start, Pause, Suspend, ...).
    Command(Object<'a>),
    AddPort {
        direction: Direction,
        port_id: u32,
        props: Dict<'a>,
    },
    RemovePort {
        direction: Direction,
        port_id: u32,
    },
    /// Set or clear (`param: None`) a port param, for example Format.
    PortSetParam {
        direction: Direction,
        port_id: u32,
        id: u32,
        flags: u32,
        param: Option<Object<'a>>,
    },
    /// Use these buffers on a port mix; `flags` are
    /// [`super::flags::use_buffers`] bits. Empty `buffers` clears them.
    PortUseBuffers {
        direction: Direction,
        port_id: u32,
        mix_id: u32,
        flags: u32,
        buffers: Buffers<'a>,
    },
    /// Map port mix IO area `id` ([`crate::abi::io_type`]).
    PortSetIo {
        direction: Direction,
        port_id: u32,
        mix_id: u32,
        id: u32,
        mem_id: u32,
        offset: u32,
        size: u32,
    },
    /// Activation area of peer `node_id` and the eventfd that wakes it;
    /// `signal_fd_index: None` (signalfd -1) or mem id
    /// [`super::ID_INVALID`] removes it.
    SetActivation {
        node_id: u32,
        signal_fd_index: Option<usize>,
        mem_id: u32,
        offset: u32,
        size: u32,
    },
    /// A peer linked (or, with `peer_id` [`super::ID_INVALID`], unlinked)
    /// port mix `mix_id`.
    PortSetMixInfo {
        direction: Direction,
        port_id: u32,
        mix_id: u32,
        peer_id: u32,
        props: Dict<'a>,
    },
}

pub(crate) fn decode_client_node<'a>(
    opcode: u8,
    reader: &mut Reader<'a>,
) -> Result<Option<ClientNodeEvent<'a>>> {
    let event = match opcode {
        client_node_event::TRANSPORT => ClientNodeEvent::Transport {
            read_fd_index: reader.fd()?,
            write_fd_index: reader.fd()?,
            mem_id: reader.u32()?,
            offset: reader.u32()?,
            size: reader.u32()?,
        },
        client_node_event::SET_PARAM => ClientNodeEvent::SetParam {
            id: reader.id()?,
            flags: reader.u32()?,
            param: reader.opt_object()?,
        },
        client_node_event::SET_IO => ClientNodeEvent::SetIo {
            id: reader.id()?,
            mem_id: reader.u32()?,
            offset: reader.u32()?,
            size: reader.u32()?,
        },
        client_node_event::EVENT => ClientNodeEvent::Event(reader.object()?),
        client_node_event::COMMAND => ClientNodeEvent::Command(reader.object()?),
        client_node_event::ADD_PORT => ClientNodeEvent::AddPort {
            direction: reader.direction()?,
            port_id: reader.u32()?,
            props: reader.dict_struct()?,
        },
        client_node_event::REMOVE_PORT => ClientNodeEvent::RemovePort {
            direction: reader.direction()?,
            port_id: reader.u32()?,
        },
        client_node_event::PORT_SET_PARAM => ClientNodeEvent::PortSetParam {
            direction: reader.direction()?,
            port_id: reader.u32()?,
            id: reader.id()?,
            flags: reader.u32()?,
            param: reader.opt_object()?,
        },
        client_node_event::PORT_USE_BUFFERS => ClientNodeEvent::PortUseBuffers {
            direction: reader.direction()?,
            port_id: reader.u32()?,
            mix_id: reader.u32()?,
            flags: reader.u32()?,
            buffers: Buffers::read(reader.fields())?,
        },
        client_node_event::PORT_SET_IO => ClientNodeEvent::PortSetIo {
            direction: reader.direction()?,
            port_id: reader.u32()?,
            mix_id: reader.u32()?,
            id: reader.id()?,
            mem_id: reader.u32()?,
            offset: reader.u32()?,
            size: reader.u32()?,
        },
        client_node_event::SET_ACTIVATION => ClientNodeEvent::SetActivation {
            node_id: reader.u32()?,
            signal_fd_index: reader.opt_fd()?,
            mem_id: reader.u32()?,
            offset: reader.u32()?,
            size: reader.u32()?,
        },
        client_node_event::PORT_SET_MIX_INFO => ClientNodeEvent::PortSetMixInfo {
            direction: reader.direction()?,
            port_id: reader.u32()?,
            mix_id: reader.u32()?,
            peer_id: reader.u32()?,
            props: reader.dict_struct()?,
        },
        _ => return Ok(None),
    };

    Ok(Some(event))
}
