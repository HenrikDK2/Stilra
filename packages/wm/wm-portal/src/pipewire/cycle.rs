//! Graph cycles over the link: driver and follower cycles, the own wake
//! fd, and signalling the nodes a cycle triggered. No allocation here.

use std::io;
use std::os::fd::{AsFd, BorrowedFd};

use stilra_pipewire::node::CycleOutcome;
use stilra_pipewire::shm::io_buffers::IoBuffersState;
use stilra_pipewire::{Error, Result};
use stilra_sys::eventfd::EventFd;

use super::link::NodeLink;
use super::{Wake, codec_error};

impl NodeLink {
    /// The own wake fd (Transport read fd) to watch; `None` before
    /// Transport.
    pub(crate) fn cycle_fd(&self) -> Option<BorrowedFd<'_>> {
        self.transport
            .as_ref()
            .map(|transport| transport.read.as_fd())
    }

    /// Whether this node drives its graph; `false` before Transport and
    /// on error.
    pub(crate) fn is_driving(&mut self) -> bool {
        self.node.is_driving(&mut self.memory).unwrap_or(false)
    }

    /// The consumer's `spa_io_buffers`: whether it took the last buffer
    /// and which one it handed back. `None` without a linked consumer or
    /// on error.
    pub(crate) fn recycle_state(&mut self) -> Option<IoBuffersState> {
        self.node.recycle_state(&mut self.memory).ok().flatten()
    }

    /// Runs one driver cycle at `now_ns` publishing `buffer_id`, then
    /// signals every node the cycle triggered.
    pub(crate) fn driver_cycle(
        &mut self,
        now_ns: u64,
        buffer_id: Option<u32>,
    ) -> Result<CycleOutcome> {
        let outcome = self
            .node
            .driver_cycle(&mut self.memory, now_ns, buffer_id)?;

        self.signal(&outcome)?;

        Ok(outcome)
    }

    /// Handles readiness of [`cycle_fd`](Self::cycle_fd): drains it, then
    /// completes the cycle when driving or reports [`Wake::Follower`].
    pub(crate) fn on_cycle_wake(&mut self, now_ns: u64) -> io::Result<Wake> {
        let Some(transport) = &self.transport else {
            return Ok(Wake::Spurious);
        };

        if transport.read.read()?.is_none() {
            return Ok(Wake::Spurious);
        }

        if !self.is_driving() {
            return Ok(Wake::Follower);
        }

        let completed = self
            .node
            .cycle_complete(&mut self.memory, now_ns)
            .map_err(codec_error)?;

        if completed {
            Ok(Wake::Completed)
        } else {
            Ok(Wake::Spurious)
        }
    }

    /// Runs a follower cycle after [`Wake::Follower`], publishing
    /// `buffer_id`, then signals the triggered nodes. `None` for a
    /// spurious wakeup.
    pub(crate) fn follower_cycle(
        &mut self,
        now_ns: u64,
        buffer_id: Option<u32>,
    ) -> Result<Option<CycleOutcome>> {
        let outcome = self
            .node
            .follower_cycle(&mut self.memory, now_ns, buffer_id)?;

        if let Some(outcome) = &outcome {
            self.signal(outcome)?;
        }

        Ok(outcome)
    }

    /// Writes 1 to the eventfd of every node in `outcome.signals()`.
    ///
    /// Node ids resolve through the SetActivation table: the daemon lists
    /// every target there, the own node included (its signal fd is the
    /// node's own wake fd). Should the own global id be signalled without
    /// an entry, the Transport read fd, which is that same wake fd, is
    /// written. The Transport write fd is never written: it wakes the
    /// daemon's server-side node, which no cycle step here triggers.
    /// Unknown ids are skipped; a saturated counter already wakes its
    /// reader.
    fn signal(&self, outcome: &CycleOutcome) -> Result<()> {
        for node_id in outcome.signals() {
            let Some(eventfd) = self.signal_fd(*node_id) else {
                continue;
            };

            match eventfd.signal(1) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(_) => return Err(Error::State("cannot signal graph node eventfd")),
            }
        }

        Ok(())
    }

    fn signal_fd(&self, node_id: u32) -> Option<&EventFd> {
        let peer = self
            .peers
            .iter()
            .find(|peer| peer.node_id == node_id)
            .map(|peer| &peer.eventfd);

        let own_wake = || {
            self.transport
                .as_ref()
                .filter(|_| self.global_id == Some(node_id))
                .map(|transport| &transport.read)
        };

        peer.or_else(own_wake)
    }
}
