//! Follower cycle: another node drives the graph and wakes this node
//! through the Transport read fd. Mirrors `process_node` and
//! `trigger_targets` (`src/pipewire/impl-node.c`) for a node that is not
//! driving. No allocation on this path.

use super::cycle::{CycleOutcome, activation};
use super::{ClientNode, Memory, StreamState};
use crate::abi::status;
use crate::{Error, Result};

impl ClientNode {
    /// Handles a wakeup of the own eventfd while another node drives
    /// ([`ClientNode::is_driving`] is false): `TRIGGERED -> AWAKE`,
    /// publishes `buffer_id` (when given) like
    /// [`ClientNode::driver_cycle`], `AWAKE -> FINISHED`, then triggers
    /// every peer except this node itself. Returns `None` for a spurious
    /// wakeup.
    pub fn follower_cycle<M: Memory>(
        &mut self,
        memory: &mut M,
        now_nsec: u64,
        buffer_id: Option<u32>,
    ) -> Result<Option<CycleOutcome>> {
        self.require_node()?;

        if self.stream != StreamState::Running {
            return Err(Error::State("node not started"));
        }

        let own = self.graph.own.ok_or(Error::State("no transport"))?;

        if self.is_driving(memory)? {
            return Err(Error::State("node is driving"));
        }

        if !activation(memory, own)?.wake(now_nsec)? {
            return Ok(None);
        }

        let mut outcome = CycleOutcome::empty();

        if let Some(buffer_id) = buffer_id {
            self.publish(memory, buffer_id, &mut outcome)?;
        }

        let process_status = status::HAVE_DATA as i32;
        let was_awake = activation(memory, own)?.finish(now_nsec, process_status)?;

        if !was_awake {
            return Ok(Some(outcome));
        }

        for peer in &self.graph.peers {
            if Some(peer.node_id) == self.handshake.global_id {
                continue;
            }

            if activation(memory, peer.activation)?.trigger(now_nsec)? {
                outcome.push_signal(peer.node_id);
            }
        }

        Ok(Some(outcome))
    }
}
