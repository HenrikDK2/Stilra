//! Producer-allocated buffers: PortUseBuffers with
//! `SPA_NODE_BUFFERS_FLAG_ALLOC` answered by PortBuffers
//! (`client_node_port_use_buffers` in
//! `src/modules/module-client-node/remote-node.c`,
//! `client_node_port_buffers` in `client-node.c`).
//!
//! The daemon places each buffer's metas and chunks in a shared block;
//! the caller supplies the pixel memory (one fd per plane) from its pool.
//! With the alloc flag the daemon sends the Buffers param's dataType
//! mask, not a type, in each data, so the node ignores it and answers
//! with the negotiated memory kind.

use super::event::{BufferRequest, MemoryKind};
use super::graph::check_mapped;
use super::params::{FormatState, PLANES};
use super::send::{PORT_ID, errno};
use super::{ClientNode, Event, FdToken, Memory, NODE_ID, Outbox, Plane};
use crate::abi::{chunk, data_flag, meta};
use crate::pod::Rectangle;
use crate::protocol::flags::use_buffers;
use crate::protocol::{Buffer, BufferData, Buffers, ClientMessage, Direction};
use crate::{Error, Result};

/// Most buffers the node accepts per negotiation.
pub const MAX_BUFFERS: usize = 16;

/// Most planes per buffer a layout can describe.
pub const MAX_PLANES: usize = 4;

/// Metas are laid out back to back, each padded to 8 bytes
/// (`SPA_ROUND_UP_N(m->size, 8)` in remote-node.c).
const META_ALIGN: usize = 8;

/// Byte range of one meta inside its memory block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MetaArea {
    pub offset: usize,
    pub size: usize,
}

/// Where one buffer's metas and chunks live in memory block `mem_id`;
/// write them with the [`crate::meta`] writers each frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BufferLayout {
    pub mem_id: u32,
    pub header: Option<MetaArea>,
    pub crop: Option<MetaArea>,
    pub damage: Option<MetaArea>,
    pub cursor: Option<MetaArea>,
    chunks: [usize; MAX_PLANES],
    planes: usize,
}

impl BufferLayout {
    /// Offset of plane `plane`'s `spa_chunk` in the block.
    pub fn chunk(&self, plane: usize) -> Option<usize> {
        self.chunks.get(..self.planes)?.get(plane).copied()
    }

    /// Planes of the buffer.
    pub fn planes(&self) -> usize {
        self.planes
    }
}

/// Graph buffers of the current negotiation.
#[derive(Clone, Debug)]
pub(super) struct BufferSet {
    /// Mix id of PortUseBuffers, echoed in PortBuffers.
    mix_id: u32,
    layouts: Vec<BufferLayout>,
    /// PortBuffers went out; the buffers may carry frames.
    sent: bool,
}

/// Pongs kept while PortBuffers is pending; a daemon pinging past this fails the node.
pub(super) const MAX_HELD_PONGS: usize = 64;

#[cfg(test)]
impl BufferSet {
    pub(super) fn pending_for_test() -> Self {
        Self {
            mix_id: 0,
            layouts: Vec::new(),
            sent: false,
        }
    }
}

/// A PortUseBuffers message for the node's port.
pub(super) struct UseBuffers<'a> {
    pub mix_id: u32,
    /// `SPA_NODE_BUFFERS_FLAG_*` bits.
    pub flags: u32,
    pub buffers: Buffers<'a>,
}

/// The caller's buffer slots, one plane list per slot.
#[derive(Clone, Debug)]
pub(super) struct SlotTable {
    kind: MemoryKind,
    size: Rectangle,
    slots: Vec<Vec<Plane>>,
}

impl ClientNode {
    pub(super) fn on_use_buffers<M: Memory>(
        &mut self,
        message: UseBuffers<'_>,
        memory: &mut M,
        seq: u32,
        outbox: &mut Outbox,
    ) -> Result<()> {
        let UseBuffers {
            mix_id,
            flags,
            buffers,
        } = message;

        let count = buffers.len();

        if count == 0 {
            self.clear_buffers();
            return Ok(());
        }

        // Decision 0004: wm always allocates; consumer buffers end the
        // stream instead of a recoverable refusal.
        if flags & use_buffers::ALLOC == 0 {
            return Err(Error::State("buffers without alloc flag"));
        }

        let FormatState::Negotiated(negotiated) = self.format else {
            return self.refuse(outbox, seq, errno::EINVAL, "no format");
        };

        if count > MAX_BUFFERS {
            return self.refuse(outbox, seq, errno::ENOSPC, "too many buffers");
        }

        let layouts = buffers
            .map(|buffer| self.layout(&buffer, memory))
            .collect::<Result<Vec<_>>>()?;

        self.clear_buffers();
        self.buffers = Some(BufferSet {
            mix_id,
            layouts,
            sent: false,
        });

        let kind = negotiated.memory_kind();
        let size = self.settings.max_size;
        let reusable = self.slots.as_ref().is_some_and(|table| {
            table.kind == kind
                && table.slots.len() >= count
                && table.size.width >= size.width
                && table.size.height >= size.height
        });

        if reusable {
            return self.send_port_buffers(outbox);
        }

        self.emit(Event::AllocateBuffers(BufferRequest {
            n_buffers: count as u32,
            kind,
            planes: PLANES,
            stride: self.settings.max_stride(),
            size: self.settings.max_buffer_size(),
        }));

        Ok(())
    }

    /// Answers [`Event::AllocateBuffers`]: one plane list per requested
    /// buffer, each with [`BufferRequest::planes`] planes. The node keeps
    /// the slots and offers them again when they fit a later negotiation.
    pub fn provide_buffers(&mut self, slots: &[&[Plane]], outbox: &mut Outbox) -> Result<()> {
        self.require_node()?;

        let requested = match &self.buffers {
            Some(set) if !set.sent => set.layouts.len(),
            _ => return Err(Error::State("no buffer request pending")),
        };

        let FormatState::Negotiated(negotiated) = self.format else {
            return Err(Error::State("no format"));
        };

        if slots.len() != requested {
            return Err(Error::Malformed("slot count differs from request"));
        }

        let valid = slots.iter().all(|planes| {
            planes.len() == PLANES as usize && planes.iter().all(|plane| plane.size > 0)
        });

        if !valid {
            return Err(Error::Malformed("slot planes differ from request"));
        }

        self.slots = Some(SlotTable {
            kind: negotiated.memory_kind(),
            size: self.settings.max_size,
            slots: slots.iter().map(|planes| planes.to_vec()).collect(),
        });

        self.send_port_buffers(outbox)
    }

    /// Meta and chunk offsets of buffer `buffer_id`, once PortBuffers was
    /// sent ([`Event::BuffersReady`]). `None` once the node failed.
    pub fn buffer_layout(&self, buffer_id: u32) -> Option<&BufferLayout> {
        self.require_node().ok()?;

        let set = self.buffers.as_ref().filter(|set| set.sent)?;

        set.layouts.get(buffer_id as usize)
    }

    /// Buffers that may carry frames, or 0.
    pub(super) fn ready_buffers(&self) -> usize {
        self.buffers
            .as_ref()
            .filter(|set| set.sent)
            .map_or(0, |set| set.layouts.len())
    }

    /// Whether a graph buffer lives in block `mem_id`.
    pub(super) fn buffers_use_mem(&self, mem_id: u32) -> bool {
        self.buffers
            .as_ref()
            .is_some_and(|set| set.layouts.iter().any(|layout| layout.mem_id == mem_id))
    }

    /// Answers a daemon Ping. After PortUseBuffers the daemon pings the
    /// node and hands the buffers to the consumer as soon as the Pong
    /// arrives (`do_allocation` in `src/pipewire/impl-link.c`), so the
    /// Pong must follow PortBuffers; it waits while the caller allocates.
    pub(super) fn pong(&mut self, id: u32, seq: i32, outbox: &mut Outbox) -> Result<()> {
        if self.held_pongs.len() >= MAX_HELD_PONGS {
            return Err(Error::Malformed("ping flood while buffers are pending"));
        }

        self.held_pongs.push((id, seq));

        self.release_pongs(outbox)
    }

    /// Sends the held Pongs, oldest first, unless PortBuffers is pending.
    pub(super) fn release_pongs(&mut self, outbox: &mut Outbox) -> Result<()> {
        let pending = self.buffers.as_ref().is_some_and(|set| !set.sent);

        if pending {
            return Ok(());
        }

        for (id, seq) in std::mem::take(&mut self.held_pongs) {
            self.send(outbox, &ClientMessage::Pong { id, seq })?;
        }

        Ok(())
    }

    /// Drops the graph buffers; the caller's slots stay.
    pub(super) fn clear_buffers(&mut self) {
        if self.buffers.take().is_some() {
            self.emit(Event::BuffersCleared);
        }
    }

    /// Offsets of a buffer's metas and chunks, checked against its area
    /// and the area against its mapped block.
    fn layout<M: Memory>(&self, buffer: &Buffer<'_>, memory: &mut M) -> Result<BufferLayout> {
        if !self.knows_mem(buffer.mem_id) {
            return Err(Error::Malformed("unknown buffer mem id"));
        }

        let start = buffer.offset as usize;
        check_mapped(memory, buffer.mem_id, start, buffer.size as usize)?;

        let planes = buffer.datas.len();

        if planes != PLANES as usize {
            return Err(Error::Malformed("unexpected buffer plane count"));
        }

        let end = start
            .checked_add(buffer.size as usize)
            .ok_or(Error::TooLarge)?;
        let mut cursor = start;
        let mut layout = BufferLayout {
            mem_id: buffer.mem_id,
            planes,
            ..BufferLayout::default()
        };

        for buffer_meta in buffer.metas.clone() {
            let size = buffer_meta.size as usize;
            let area = Some(MetaArea {
                offset: cursor,
                size,
            });

            match buffer_meta.meta_type {
                meta::HEADER => layout.header = area,
                meta::VIDEO_CROP => layout.crop = area,
                meta::VIDEO_DAMAGE => layout.damage = area,
                meta::CURSOR => layout.cursor = area,
                _ => {}
            }

            cursor = size
                .checked_next_multiple_of(META_ALIGN)
                .and_then(|padded| cursor.checked_add(padded))
                .ok_or(Error::TooLarge)?;
        }

        for (plane, offset) in layout.chunks.iter_mut().take(planes).enumerate() {
            *offset = cursor + plane * chunk::SIZE;
        }

        let used_end = cursor + planes * chunk::SIZE;

        if used_end > end {
            return Err(Error::Malformed("buffer metas exceed their block"));
        }

        Ok(layout)
    }

    /// PortBuffers with the caller's slots; fds are numbered densely in
    /// order of first use and appended to the outbox.
    fn send_port_buffers(&mut self, outbox: &mut Outbox) -> Result<()> {
        let (mix_id, count) = match &self.buffers {
            Some(set) => (set.mix_id, set.layouts.len()),
            None => return Err(Error::State("no buffers")),
        };

        let table = self.slots.as_ref().ok_or(Error::State("no buffer slots"))?;

        let flags = match table.kind {
            MemoryKind::MemFd => data_flag::READWRITE | data_flag::MAPPABLE,
            MemoryKind::DmaBuf => data_flag::READWRITE,
        };

        let mut fds: Vec<FdToken> = Vec::new();
        let mut buffers: Vec<Vec<BufferData>> = Vec::with_capacity(count);

        for planes in table.slots.iter().take(count) {
            let datas = planes
                .iter()
                .map(|plane| BufferData {
                    data_type: table.kind.data_type(),
                    fd_index: fd_index(&mut fds, plane.fd),
                    flags,
                    map_offset: plane.offset,
                    max_size: plane.size,
                })
                .collect();

            buffers.push(datas);
        }

        let buffer_refs: Vec<&[BufferData]> = buffers.iter().map(Vec::as_slice).collect();
        let message = ClientMessage::PortBuffers {
            node: NODE_ID,
            direction: Direction::Output,
            port_id: PORT_ID,
            mix_id,
            buffers: &buffer_refs,
        };

        self.send(outbox, &message)?;
        outbox.fds.extend_from_slice(&fds);

        if let Some(set) = &mut self.buffers {
            set.sent = true;
        }

        self.emit(Event::BuffersReady {
            n_buffers: count as u32,
        });

        self.release_pongs(outbox)
    }
}

/// Index of `fd` among the message's fds, adding it on first use.
fn fd_index(fds: &mut Vec<FdToken>, fd: FdToken) -> u32 {
    let index = match fds.iter().position(|known| *known == fd) {
        Some(index) => index,
        None => {
            fds.push(fd);
            fds.len() - 1
        }
    };

    index as u32
}
