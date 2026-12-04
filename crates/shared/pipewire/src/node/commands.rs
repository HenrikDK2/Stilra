//! Node commands from the daemon (`client_node_command` in
//! `src/modules/module-client-node/remote-node.c`) and lifecycle
//! commands from the caller.

use super::{ClientNode, Event, NODE_ID, Outbox, Phase, StreamState};
use crate::pod::Object;
use crate::pod::ids::{node_command, object_type};
use crate::protocol::ClientMessage;
use crate::{Error, Result};

impl ClientNode {
    /// Start, Pause and Suspend change the stream state; other commands
    /// (Flush, Drain, ...) do not apply to a video source and are
    /// ignored.
    pub(super) fn on_command(&mut self, command: Object<'_>, outbox: &mut Outbox) -> Result<()> {
        if command.object_type() != object_type::COMMAND_NODE {
            return Err(Error::Malformed("not a node command"));
        }

        match command.id() {
            node_command::START => {
                self.stream = StreamState::Running;
                self.emit(Event::Started);
            }
            node_command::PAUSE => {
                self.stream = StreamState::Paused;
                self.emit(Event::Paused);
            }
            node_command::SUSPEND => {
                // `suspend_node` (src/pipewire/impl-node.c) clears every
                // port format, which drops the graph buffers.
                self.stream = StreamState::Suspended;
                self.clear_format();
                self.emit(Event::Suspended);

                return self.announce(outbox);
            }
            _ => {}
        }

        Ok(())
    }

    /// Asks the daemon to schedule (`true`, the default) or stop
    /// scheduling the node. Before Transport the wish is kept and sent
    /// with it.
    pub fn set_active(&mut self, active: bool, outbox: &mut Outbox) -> Result<()> {
        self.want_active = active;

        if self.phase != Phase::Node || self.graph.own.is_none() {
            return Ok(());
        }

        self.send_active(outbox)
    }

    /// Removes the node: writes Core Destroy when it exists daemon-side
    /// and forgets all state. Later messages are ignored; close the
    /// connection after sending the outbox. Also allowed after failure.
    pub fn destroy(&mut self, outbox: &mut Outbox) -> Result<()> {
        let created = match self.phase {
            Phase::Node | Phase::Failed => self.node_created,
            Phase::Handshake(_) => false,
            Phase::Destroyed => return Ok(()),
        };

        if created {
            self.send(outbox, &ClientMessage::Destroy { id: NODE_ID })?;
        }

        self.phase = Phase::Destroyed;
        self.stream = StreamState::Idle;
        self.buffers = None;
        self.slots = None;
        self.graph = Default::default();
        self.events.clear();

        Ok(())
    }
}
