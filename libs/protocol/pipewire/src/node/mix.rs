//! Port mixes: the first consumer gets frames, later ones are reported
//! (`client_node_port_set_io` and `client_node_port_set_mix_info` in
//! `src/modules/module-client-node/remote-node.c`).

use super::cycle::mapped;
use super::graph::{Area, AreaRequest};
use super::{ClientNode, Event, Memory};
use crate::abi::{io_buffers, io_type};
use crate::protocol::ID_INVALID;
use crate::shm;
use crate::{Error, Result};

/// Most extra consumers tracked at once.
pub const MAX_EXTRA_VIEWERS: usize = 8;

/// The one port mix that receives frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Mix {
    pub mix_id: u32,
    /// Its `spa_io_buffers`, once PortSetIo mapped it.
    pub io: Option<Area>,
}

impl ClientNode {
    /// `spa_io_buffers` of the active mix. Areas of extra mixes are never
    /// written, which is how they get no frames.
    pub(super) fn on_port_set_io<M: Memory>(
        &mut self,
        mix_id: u32,
        id: u32,
        request: AreaRequest,
        memory: &mut M,
    ) -> Result<()> {
        let active = self.graph.mix.is_some_and(|mix| mix.mix_id == mix_id);

        if id != io_type::BUFFERS || !active {
            return Ok(());
        }

        let area = self.optional_area(request, io_buffers::SIZE, memory)?;

        if let Some(mix) = &mut self.graph.mix {
            // PipeWire detaches the mix during renegotiation and can reattach
            // the same area with HAVE_DATA for a buffer from the old pool.
            if let Some(io) = area.filter(|_| area != mix.io) {
                shm::io_buffers::reset(mapped(memory, io)?, io.offset)?;
            }

            mix.io = area;
        }

        Ok(())
    }

    /// First mix gets frames; later ones are refused and reported. More
    /// extras than can be tracked fail closed: an untracked viewer could
    /// never be reported gone.
    pub(super) fn on_mix_info(&mut self, mix_id: u32, peer_id: u32) -> Result<()> {
        let is_active = self.graph.mix.is_some_and(|mix| mix.mix_id == mix_id);
        let extra = self.graph.extras.iter().position(|id| *id == mix_id);

        if peer_id == ID_INVALID {
            if is_active {
                self.graph.mix = None;
            } else if let Some(index) = extra {
                self.graph.extras.swap_remove(index);
                self.emit(Event::ExtraViewerGone { mix_id });
            }

            return Ok(());
        }

        if self.graph.mix.is_none() {
            self.graph.mix = Some(Mix { mix_id, io: None });
            return Ok(());
        }

        if is_active || extra.is_some() {
            return Ok(());
        }

        if self.graph.extras.len() >= MAX_EXTRA_VIEWERS {
            return Err(Error::TooLarge);
        }

        self.graph.extras.push(mix_id);
        self.emit(Event::ExtraViewer { mix_id, peer_id });

        Ok(())
    }
}
