//! Memory blocks, activations, IO areas and port mixes
//! (`client_node_transport`, `client_node_set_io`,
//! `client_node_port_set_io`, `client_node_set_activation` and
//! `client_node_port_set_mix_info` in
//! `src/modules/module-client-node/remote-node.c`).

use super::{ClientNode, Event, Memory, Outbox};
use crate::abi::{activation, clock, io_buffers, io_type, position};
use crate::activation::Activation;
use crate::protocol::ID_INVALID;
use crate::shm::SharedWords;
use crate::{Error, Result};

/// Most peer activations (nodes this node drives) tracked at once.
pub const MAX_PEERS: usize = 32;

/// Most memory blocks the daemon may share at once.
const MAX_MEMS: usize = 256;

/// Most extra consumers tracked at once.
pub const MAX_EXTRA_VIEWERS: usize = 8;

/// Alignment of every shared struct the node maps.
const AREA_ALIGN: usize = 8;

/// A struct inside a mapped memory block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Area {
    pub mem_id: u32,
    pub offset: usize,
}

/// An area as the daemon names it: block, offset and size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct AreaRequest {
    pub mem_id: u32,
    pub offset: u32,
    pub size: u32,
}

/// A node woken by this driver each cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Peer {
    pub node_id: u32,
    pub activation: Area,
}

/// The one port mix that receives frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Mix {
    pub mix_id: u32,
    /// Its `spa_io_buffers`, once PortSetIo mapped it.
    pub io: Option<Area>,
}

/// Shared-memory topology the daemon announced.
#[derive(Clone, Debug, Default)]
pub(super) struct Graph {
    /// Mem ids from AddMem not yet removed.
    mems: Vec<u32>,
    /// Own `pw_node_activation` from Transport.
    pub own: Option<Area>,
    /// Node IO areas from SetIo. The position names the driver
    /// ([`ClientNode::is_driving`]); the driver writes position and clock
    /// through the own activation.
    pub position: Option<Area>,
    pub clock: Option<Area>,
    pub peers: Vec<Peer>,
    pub mix: Option<Mix>,
    /// Mix ids of refused extra consumers.
    extras: Vec<u32>,
}

impl ClientNode {
    /// Area of at least `min_size` bytes in a known, mapped block (see
    /// [`check_mapped`]).
    pub(super) fn checked_area<M: Memory>(
        &self,
        request: AreaRequest,
        min_size: usize,
        memory: &mut M,
    ) -> Result<Area> {
        if !self.graph.mems.contains(&request.mem_id) {
            return Err(Error::Malformed("unknown mem id"));
        }

        if (request.size as usize) < min_size {
            return Err(Error::Malformed("shared area too small"));
        }

        let offset = request.offset as usize;
        check_mapped(memory, request.mem_id, offset, request.size as usize)?;

        Ok(Area {
            mem_id: request.mem_id,
            offset,
        })
    }

    pub(super) fn on_add_mem(
        &mut self,
        mem_id: u32,
        mem_type: u32,
        fd_index: usize,
        flags: u32,
    ) -> Result<()> {
        if self.graph.mems.contains(&mem_id) {
            return Err(Error::Malformed("duplicate mem id"));
        }

        if self.graph.mems.len() >= MAX_MEMS {
            return Err(Error::TooLarge);
        }

        self.graph.mems.push(mem_id);
        self.emit(Event::MapMemory {
            mem_id,
            mem_type,
            fd_index,
            flags,
        });

        Ok(())
    }

    /// Forgets a block. Removing the own activation's block fails
    /// closed; peers, IO areas and graph buffers in it are dropped, so a
    /// reused mem id never redirects writes. (libpipewire keeps such
    /// mappings alive by refcount; a conforming daemon never removes a
    /// block in use.)
    pub(super) fn on_remove_mem(&mut self, mem_id: u32) -> Result<()> {
        let Some(index) = self.graph.mems.iter().position(|id| *id == mem_id) else {
            return Ok(());
        };

        if self.graph.own.is_some_and(|own| own.mem_id == mem_id) {
            return Err(Error::State("own activation memory removed"));
        }

        self.graph.mems.swap_remove(index);
        self.drop_areas_in(mem_id);

        if self.buffers_use_mem(mem_id) {
            self.clear_buffers();
        }

        self.emit(Event::UnmapMemory { mem_id });

        Ok(())
    }

    /// Drops the peers and IO areas that live in block `mem_id`.
    fn drop_areas_in(&mut self, mem_id: u32) {
        let outside = |area: Option<Area>| area.filter(|area| area.mem_id != mem_id);

        self.graph.position = outside(self.graph.position);
        self.graph.clock = outside(self.graph.clock);

        if let Some(mix) = &mut self.graph.mix {
            mix.io = outside(mix.io);
        }

        while let Some(index) = self
            .graph
            .peers
            .iter()
            .position(|peer| peer.activation.mem_id == mem_id)
        {
            let peer = self.graph.peers.swap_remove(index);
            self.emit(Event::PeerRemoved {
                node_id: peer.node_id,
            });
        }
    }

    /// Gates the own activation, announces the client version and
    /// activates the node, as `client_node_transport` does.
    pub(super) fn on_transport<M: Memory>(
        &mut self,
        read_fd_index: usize,
        write_fd_index: usize,
        area: Area,
        memory: &mut M,
        outbox: &mut Outbox,
    ) -> Result<()> {
        self.require_core_checked()?;

        let region = memory
            .region(area.mem_id)
            .ok_or(Error::State("activation memory not mapped"))?;

        let mut own = Activation::new(region, area.offset)?;
        own.check_version()?;
        own.set_client_version()?;

        // The daemon stores the global id as own clock id at register,
        // before Transport; `client_node_transport` sets the own position
        // as position IO, which makes this node follow itself.
        let own_clock_id = own.clock()?.id;
        own.set_active_driver_id(own_clock_id)?;

        self.graph.own = Some(area);
        self.emit(Event::Transport {
            read_fd_index,
            write_fd_index,
        });

        if self.want_active {
            self.send_active(outbox)?;
        }

        Ok(())
    }

    /// Node Position and Clock areas; other ids are not used. A new
    /// position names the driver this node now follows.
    pub(super) fn on_set_io<M: Memory>(
        &mut self,
        id: u32,
        request: AreaRequest,
        memory: &mut M,
    ) -> Result<()> {
        let min_size = match id {
            io_type::POSITION => position::SIZE,
            io_type::CLOCK => clock::SIZE,
            _ => return Ok(()),
        };

        let area = self.optional_area(request, min_size, memory)?;

        if id != io_type::POSITION {
            self.graph.clock = area;
            return Ok(());
        }

        self.graph.position = area;

        if let (Some(position_io), Some(own)) = (area, self.graph.own) {
            self.follow_driver(position_io, own, memory)?;
        }

        Ok(())
    }

    /// Copies the position IO's `clock.id` into the own activation's
    /// `active_driver_id`.
    fn follow_driver<M: Memory>(&self, position_io: Area, own: Area, memory: &mut M) -> Result<()> {
        let clock_id_offset = position_io
            .offset
            .checked_add(position::CLOCK + clock::ID)
            .ok_or(Error::Malformed("position io offset overflows"))?;

        let driver_id = memory
            .region(position_io.mem_id)
            .ok_or(Error::State("position io memory not mapped"))?
            .load_u32(clock_id_offset)?;

        let region = memory
            .region(own.mem_id)
            .ok_or(Error::State("activation memory not mapped"))?;

        Activation::new(region, own.offset)?.set_active_driver_id(driver_id)
    }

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
            mix.io = area;
        }

        Ok(())
    }

    /// Adds, replaces or (signalfd -1 or mem id [`ID_INVALID`]) removes a
    /// peer.
    pub(super) fn on_set_activation<M: Memory>(
        &mut self,
        node_id: u32,
        signal_fd_index: Option<usize>,
        request: AreaRequest,
        memory: &mut M,
    ) -> Result<()> {
        let existing = self
            .graph
            .peers
            .iter()
            .position(|peer| peer.node_id == node_id);

        // client-node.c `node_peer_removed` sends signalfd -1 with mem id
        // SPA_ID_INVALID; remote-node.c keys on the mem id, decision 0004
        // on the signalfd. Either one removes the peer.
        let Some(signal_fd_index) = signal_fd_index.filter(|_| request.mem_id != ID_INVALID) else {
            if let Some(index) = existing {
                self.graph.peers.swap_remove(index);
                self.emit(Event::PeerRemoved { node_id });
            }

            return Ok(());
        };

        let area = self.checked_area(request, activation::SIZE, memory)?;

        let region = memory
            .region(area.mem_id)
            .ok_or(Error::State("peer activation memory not mapped"))?;
        Activation::new(region, area.offset)?.check_version()?;

        let peer = Peer {
            node_id,
            activation: area,
        };

        match existing {
            Some(index) => self.graph.peers[index] = peer,
            None if self.graph.peers.len() >= MAX_PEERS => return Err(Error::TooLarge),
            None => self.graph.peers.push(peer),
        }

        self.emit(Event::PeerAdded {
            node_id,
            signal_fd_index,
        });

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

    /// `None` for mem id [`ID_INVALID`] (area cleared), else a checked area.
    fn optional_area<M: Memory>(
        &self,
        request: AreaRequest,
        min_size: usize,
        memory: &mut M,
    ) -> Result<Option<Area>> {
        if request.mem_id == ID_INVALID {
            return Ok(None);
        }

        self.checked_area(request, min_size, memory).map(Some)
    }

    /// Mem ids announced and not removed.
    pub(super) fn knows_mem(&self, mem_id: u32) -> bool {
        self.graph.mems.contains(&mem_id)
    }
}

/// Fails unless `offset..offset + size` lies inside mapped block `mem_id`
/// and `offset` is 8-byte aligned. `pw_memblock_map` (`src/pipewire/mem.c`)
/// refuses areas past the block, and every shared struct holds 8-byte
/// words.
pub(super) fn check_mapped<M: Memory>(
    memory: &mut M,
    mem_id: u32,
    offset: usize,
    size: usize,
) -> Result<()> {
    let region = memory
        .region(mem_id)
        .ok_or(Error::State("memory not mapped"))?;

    let end = offset.checked_add(size);

    if end.is_none_or(|end| end > region.byte_len()) {
        return Err(Error::OutOfBounds { offset, size });
    }

    if !offset.is_multiple_of(AREA_ALIGN) {
        return Err(Error::Misaligned {
            offset,
            size: AREA_ALIGN,
        });
    }

    Ok(())
}
