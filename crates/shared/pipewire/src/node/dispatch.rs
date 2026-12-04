//! Entry point for daemon messages: maps the addressed object to its
//! interface, decodes and routes client-node events the way
//! `client_node_events` in `src/modules/module-client-node/remote-node.c`
//! does.

use super::graph::AreaRequest;
use super::send::{PORT_ID, errno};
use super::{ClientNode, Memory, NODE_ID, Outbox, Phase, REGISTRY_ID};
use crate::abi::activation;
use crate::frame::Frame;
use crate::pod::ids::param;
use crate::protocol::{
    self, CLIENT_ID, CORE_ID, ClientNodeEvent, DaemonEvent, Direction, Interface,
};

use crate::{Error, Result};

impl ClientNode {
    /// Handles one framed daemon message; fd indices in it refer to the
    /// fds that arrived with it.
    ///
    /// Replies go to `outbox`, news to [`ClientNode::next_event`].
    /// `memory` must hold every block announced with
    /// [`super::Event::MapMemory`] so far. On error the node has failed
    /// (see [`super::Event::Failed`]); after [`ClientNode::destroy`]
    /// messages are ignored.
    pub fn handle<M: Memory>(
        &mut self,
        frame: &Frame<'_>,
        memory: &mut M,
        outbox: &mut Outbox,
    ) -> Result<()> {
        match self.phase {
            Phase::Failed => return Err(Error::State("client node failed")),
            Phase::Destroyed => return Ok(()),
            Phase::Handshake(_) | Phase::Node => {}
        }

        let result = self.dispatch(frame, memory, outbox);

        if let Err(error) = &result {
            self.fail(error.clone());
        }

        result
    }

    fn dispatch<M: Memory>(
        &mut self,
        frame: &Frame<'_>,
        memory: &mut M,
        outbox: &mut Outbox,
    ) -> Result<()> {
        let interface = self.interface_of(frame.header.object_id)?;
        let message = protocol::decode(frame, interface)?;

        match message.event {
            DaemonEvent::Core(event) => self.on_core(event, outbox),
            DaemonEvent::Client(_) => Ok(()),
            DaemonEvent::Registry(event) => self.on_registry(event),
            DaemonEvent::ClientNode(event) => self.on_node(event, frame.header.seq, memory, outbox),
        }
    }

    /// Objects this client created; anything else fails closed.
    fn interface_of(&self, object_id: u32) -> Result<Interface> {
        match object_id {
            CORE_ID => Ok(Interface::Core),
            CLIENT_ID => Ok(Interface::Client),
            REGISTRY_ID => Ok(Interface::Registry),
            NODE_ID if self.phase == Phase::Node => Ok(Interface::ClientNode),
            _ => Err(Error::Malformed("message for unknown object")),
        }
    }

    fn on_node<M: Memory>(
        &mut self,
        event: ClientNodeEvent<'_>,
        seq: u32,
        memory: &mut M,
        outbox: &mut Outbox,
    ) -> Result<()> {
        match event {
            ClientNodeEvent::Transport {
                read_fd_index,
                write_fd_index,
                mem_id,
                offset,
                size,
            } => {
                let request = AreaRequest {
                    mem_id,
                    offset,
                    size,
                };

                let area = self.checked_area(request, activation::SIZE)?;
                self.on_transport(read_fd_index, write_fd_index, area, memory, outbox)
            }
            ClientNodeEvent::SetIo {
                id,
                mem_id,
                offset,
                size,
            } => self.on_set_io(
                id,
                AreaRequest {
                    mem_id,
                    offset,
                    size,
                },
            ),
            ClientNodeEvent::Command(command) => self.on_command(command, outbox),
            // Node params and node events carry nothing a video source
            // uses; remote-node.c forwards them to a node without params.
            ClientNodeEvent::SetParam { .. } | ClientNodeEvent::Event(_) => Ok(()),
            ClientNodeEvent::AddPort { .. } | ClientNodeEvent::RemovePort { .. } => {
                self.refuse(outbox, seq, errno::ENOTSUP, "port changes not supported")
            }
            ClientNodeEvent::PortSetParam {
                direction,
                port_id,
                id,
                param: format,
                ..
            } => {
                check_port(direction, port_id)?;

                if id != param::FORMAT {
                    return Ok(());
                }

                self.on_port_format(format, seq, outbox)
            }
            ClientNodeEvent::PortUseBuffers {
                direction,
                port_id,
                mix_id,
                flags,
                buffers,
            } => {
                check_port(direction, port_id)?;
                self.on_use_buffers(mix_id, flags, buffers, seq, outbox)
            }
            ClientNodeEvent::PortSetIo {
                direction,
                port_id,
                mix_id,
                id,
                mem_id,
                offset,
                size,
            } => {
                check_port(direction, port_id)?;
                let request = AreaRequest {
                    mem_id,
                    offset,
                    size,
                };

                self.on_port_set_io(mix_id, id, request)
            }
            ClientNodeEvent::SetActivation {
                node_id,
                signal_fd_index,
                mem_id,
                offset,
                size,
            } => {
                let request = AreaRequest {
                    mem_id,
                    offset,
                    size,
                };

                self.on_set_activation(node_id, signal_fd_index, request, memory)
            }
            ClientNodeEvent::PortSetMixInfo {
                direction,
                port_id,
                mix_id,
                peer_id,
                ..
            } => {
                check_port(direction, port_id)?;
                self.on_mix_info(mix_id, peer_id);
                Ok(())
            }
        }
    }
}

/// The node has one output port; a message for another port is a
/// daemon bug and fails closed.
fn check_port(direction: Direction, port_id: u32) -> Result<()> {
    if direction != Direction::Output || port_id != PORT_ID {
        return Err(Error::Malformed("message for unknown port"));
    }

    Ok(())
}
