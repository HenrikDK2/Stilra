//! Node commands from the daemon (`client_node_command` in
//! `src/modules/module-client-node/remote-node.c`) and lifecycle
//! commands from the caller.

use super::{ClientNode, Event, Memory, NODE_ID, Outbox, Phase, StreamState};
use crate::activation::Activation;
use crate::pod::Object;
use crate::pod::ids::{node_command, object_type};
use crate::protocol::ClientMessage;
use crate::{Error, Result};

impl ClientNode {
    /// Start, Pause and Suspend change the stream state; other commands
    /// (Flush, Drain, ...) do not apply to a video source and are
    /// ignored.
    pub(super) fn on_command<M: Memory>(
        &mut self,
        command: Object<'_>,
        memory: &mut M,
        outbox: &mut Outbox,
    ) -> Result<()> {
        if command.object_type() != object_type::COMMAND_NODE {
            return Err(Error::Malformed("not a node command"));
        }

        match command.id() {
            node_command::START => {
                // A repeated Start must not reset a cycle in flight.
                if self.stream != StreamState::Running {
                    self.activate_own(memory)?;
                }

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

    /// `do_node_prepare` (`src/pipewire/impl-node.c`) on the client:
    /// marks the own activation `FINISHED`, which the daemon leaves
    /// `INACTIVE` for client nodes, so the first cycle after Start does
    /// not recover a phantom previous cycle. No-op before Transport.
    fn activate_own<M: Memory>(&self, memory: &mut M) -> Result<()> {
        let Some(own) = self.graph.own else {
            return Ok(());
        };

        let region = memory
            .region(own.mem_id)
            .ok_or(Error::State("activation memory not mapped"))?;

        Activation::new(region, own.offset)?.activate()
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

    /// Removes the node: writes Core Destroy and forgets all state.
    /// Later messages are ignored; close the connection after sending
    /// the outbox. Also allowed after failure.
    pub fn destroy(&mut self, outbox: &mut Outbox) -> Result<()> {
        if self.phase == Phase::Destroyed {
            return Ok(());
        }

        self.send(outbox, &ClientMessage::Destroy { id: NODE_ID })?;

        self.phase = Phase::Destroyed;
        self.stream = StreamState::Idle;
        self.buffers = None;
        self.slots = None;
        self.graph = Default::default();
        self.events.clear();

        Ok(())
    }
}
