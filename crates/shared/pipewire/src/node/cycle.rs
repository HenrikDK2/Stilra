//! Per-frame driver cycle glue: runs [`crate::activation::Driver`] over
//! the own and peer activations and publishes the frame in the active
//! mix's `spa_io_buffers`, like `pw_impl_node` with a timer-driven video
//! driver (`src/pipewire/impl-node.c`, `spa/plugins/v4l2/v4l2-utils.c`
//! clock: rate `1/Hz`, duration 1). No allocation on this path.

use super::graph::{Area, MAX_PEERS};
use super::{ClientNode, Memory, StreamState};
use crate::abi::{self, clock, position, status};
use crate::activation::{Activation, ClockUpdate, Fraction};
use crate::protocol::ID_INVALID;
use crate::shm::SharedWords;
use crate::shm::io_buffers::{self, IoBuffersState};
use crate::{Error, Result};

const NSEC_PER_SEC: u64 = 1_000_000_000;

/// Result of [`ClientNode::driver_cycle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CycleOutcome {
    published: bool,
    released: Option<u32>,
    signals: [u32; MAX_PEERS],
    signal_count: usize,
}

impl CycleOutcome {
    /// The frame's buffer went to the consumer; keep its slot until it is
    /// released.
    pub fn published(&self) -> bool {
        self.published
    }

    /// Buffer the consumer finished with; its slot is free again.
    pub fn released(&self) -> Option<u32> {
        self.released
    }

    /// Node ids whose eventfds the caller must write (1) now.
    pub fn signals(&self) -> &[u32] {
        self.signals.get(..self.signal_count).unwrap_or_default()
    }

    /// Nothing published, released or signalled yet.
    pub(super) fn empty() -> Self {
        Self {
            published: false,
            released: None,
            signals: [0; MAX_PEERS],
            signal_count: 0,
        }
    }

    pub(super) fn push_signal(&mut self, node_id: u32) {
        if let Some(slot) = self.signals.get_mut(self.signal_count) {
            *slot = node_id;
            self.signal_count += 1;
        }
    }
}

impl ClientNode {
    /// Runs one driver cycle at `now_nsec` (CLOCK_MONOTONIC): publishes
    /// the clock and position in the own activation, resets every peer
    /// (`pending = required`), publishes `buffer_id` (when given) in the
    /// active mix's `spa_io_buffers`, then triggers the peers (status,
    /// `signal_time`). Only while started and driving
    /// ([`ClientNode::is_driving`]); a follower uses
    /// [`ClientNode::follower_cycle`].
    ///
    /// The buffer is published only if the consumer took the previous
    /// one; otherwise [`CycleOutcome::published`] is false and the caller
    /// keeps the slot.
    pub fn driver_cycle<M: Memory>(
        &mut self,
        memory: &mut M,
        now_nsec: u64,
        buffer_id: Option<u32>,
    ) -> Result<CycleOutcome> {
        self.require_node()?;

        if self.stream != StreamState::Running {
            return Err(Error::State("node not started"));
        }

        let own = self.graph.own.ok_or(Error::State("no transport"))?;

        if !self.is_driving(memory)? {
            return Err(Error::State("node is not driving"));
        }

        let rate = self.settings.max_framerate;
        let update = ClockUpdate {
            nsec: now_nsec,
            next_nsec: now_nsec.saturating_add(NSEC_PER_SEC / u64::from(rate)),
            duration: 1,
            rate: Fraction {
                num: 1,
                denom: rate,
            },
        };

        self.driver
            .begin_cycle(&mut activation(memory, own)?, &update)?;

        for peer in &self.graph.peers {
            let mut target = activation(memory, peer.activation)?;
            self.driver.prepare_target(&mut target)?;
        }

        self.driver.commit(&mut activation(memory, own)?)?;

        let mut outcome = CycleOutcome::empty();

        if let Some(buffer_id) = buffer_id {
            self.publish(memory, buffer_id, &mut outcome)?;
        }

        for peer in &self.graph.peers {
            if activation(memory, peer.activation)?.trigger(now_nsec)? {
                outcome.push_signal(peer.node_id);
            }
        }

        Ok(outcome)
    }

    /// Whether this node drives its graph: the position IO's `clock.id`
    /// (the driver's node id) equals the node's global id. The position
    /// IO is the area from SetIo, else the own activation's position, as
    /// `client_node_transport` in `remote-node.c` sets it. `false` before
    /// Transport or BoundProps.
    pub fn is_driving<M: Memory>(&self, memory: &mut M) -> Result<bool> {
        let (Some(own), Some(global_id)) = (self.graph.own, self.handshake.global_id) else {
            return Ok(false);
        };

        let position_io = self.graph.position.unwrap_or(Area {
            mem_id: own.mem_id,
            offset: own.offset.saturating_add(abi::activation::POSITION),
        });

        let clock_id_offset = position_io
            .offset
            .saturating_add(position::CLOCK + clock::ID);
        let driver_id = mapped(memory, position_io)?.load_u32(clock_id_offset)?;

        Ok(driver_id == global_id)
    }

    /// Handles a wakeup of the own eventfd (graph finished the cycle).
    /// Returns `false` for a spurious wakeup.
    pub fn cycle_complete<M: Memory>(&mut self, memory: &mut M, now_nsec: u64) -> Result<bool> {
        self.require_node()?;

        let own = self.graph.own.ok_or(Error::State("no transport"))?;
        let process_status = status::HAVE_DATA as i32;

        self.driver.complete_cycle(
            &mut activation(memory, own)?,
            now_nsec,
            now_nsec,
            process_status,
        )
    }

    /// The active mix's `spa_io_buffers`: whether the consumer took the
    /// last buffer (`NEED_DATA`) and which one. `None` without a mapped
    /// consumer.
    pub fn recycle_state<M: Memory>(&self, memory: &mut M) -> Result<Option<IoBuffersState>> {
        self.require_node()?;

        let Some(io) = self.graph.mix.and_then(|mix| mix.io) else {
            return Ok(None);
        };

        let region = mapped(memory, io)?;

        io_buffers::read(region, io.offset).map(Some)
    }

    /// Writes `buffer_id` + `HAVE_DATA` unless the consumer still holds
    /// the previous buffer.
    pub(super) fn publish<M: Memory>(
        &self,
        memory: &mut M,
        buffer_id: u32,
        outcome: &mut CycleOutcome,
    ) -> Result<()> {
        if buffer_id as usize >= self.ready_buffers() {
            return Err(Error::State("buffer id not negotiated"));
        }

        let Some(io) = self.graph.mix.and_then(|mix| mix.io) else {
            return Ok(());
        };

        let region = mapped(memory, io)?;
        let previous = io_buffers::read(region, io.offset)?;

        if previous.has_data() {
            return Ok(());
        }

        io_buffers::publish(region, io.offset, buffer_id)?;
        outcome.published = true;
        outcome.released = Some(previous.buffer_id).filter(|id| *id != ID_INVALID);

        Ok(())
    }
}

pub(super) fn mapped<M: Memory>(memory: &mut M, area: Area) -> Result<&mut M::Region> {
    memory
        .region(area.mem_id)
        .ok_or(Error::State("memory not mapped"))
}

pub(super) fn activation<M: Memory>(
    memory: &mut M,
    area: Area,
) -> Result<Activation<'_, M::Region>> {
    Activation::new(mapped(memory, area)?, area.offset)
}
