//! Events the client node reports to its caller.

use super::config::VideoFormat;
use crate::Error;
use crate::abi::data_type;
use crate::pod::{Fraction, Rectangle};

/// Memory a negotiated stream uses for pixel data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemoryKind {
    /// Mappable memfd (`SPA_DATA_MemFd`).
    MemFd,
    /// Linux dmabuf (`SPA_DATA_DmaBuf`).
    DmaBuf,
}

impl MemoryKind {
    /// [`crate::abi::data_type`] value sent in PortBuffers.
    pub fn data_type(self) -> u32 {
        match self {
            Self::MemFd => data_type::MEM_FD,
            Self::DmaBuf => data_type::DMA_BUF,
        }
    }
}

/// The fixed format of a negotiated stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NegotiatedFormat {
    pub format: VideoFormat,
    pub size: Rectangle,
    /// `0/1` for a variable-rate stream.
    pub framerate: Fraction,
    pub max_framerate: Fraction,
    /// DmaBuf modifier; `None` for a MemFd stream.
    pub modifier: Option<u64>,
}

impl NegotiatedFormat {
    /// Memory the stream's buffers use.
    pub fn memory_kind(&self) -> MemoryKind {
        match self.modifier {
            Some(_) => MemoryKind::DmaBuf,
            None => MemoryKind::MemFd,
        }
    }
}

/// Buffers the caller must allocate after [`Event::AllocateBuffers`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferRequest {
    /// Slots to pass to [`super::ClientNode::provide_buffers`].
    pub n_buffers: u32,
    pub kind: MemoryKind,
    /// Planes (fds) per buffer.
    pub planes: u32,
    /// Minimum bytes per row.
    pub stride: u32,
    /// Minimum bytes per plane.
    pub size: u32,
}

/// Something the caller acts on; drain with
/// [`super::ClientNode::next_event`] after every call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Map memory block `mem_id`, received as fd `fd_index` of the message
    /// just handled, before handling the next message. `mem_type` is a
    /// [`crate::abi::data_type`] value, `flags` are
    /// [`crate::protocol::flags::mem`] bits.
    MapMemory {
        mem_id: u32,
        mem_type: u32,
        fd_index: usize,
        flags: u32,
    },
    /// Unmap and close memory block `mem_id`.
    UnmapMemory { mem_id: u32 },
    /// The node's own activation is set up. Watch fd `read_fd_index` of
    /// the message just handled: it fires when the graph completed a cycle
    /// (call [`super::ClientNode::cycle_complete`]). Fd `write_fd_index`
    /// wakes the daemon's data loop.
    Transport {
        read_fd_index: usize,
        write_fd_index: usize,
    },
    /// Node `node_id` joined the graph this node drives; keep fd
    /// `signal_fd_index` of the message just handled to wake it.
    PeerAdded {
        node_id: u32,
        signal_fd_index: usize,
    },
    /// Node `node_id` left; close its eventfd.
    PeerRemoved { node_id: u32 },
    /// The node is registered: report `global_id` as PipeWire node id and
    /// `serial` as `object.serial`.
    NodeBound { global_id: u32, serial: u64 },
    /// The consumer left the DmaBuf modifier open; the node picked
    /// `modifier` and re-announced it. Check that buffers of this format,
    /// size and modifier can be allocated; call
    /// [`super::ClientNode::modifier_failed`] if not.
    ModifierChosen {
        format: VideoFormat,
        size: Rectangle,
        modifier: u64,
    },
    /// The stream format is fixed.
    FormatNegotiated(NegotiatedFormat),
    /// The format was cleared; the stream is unnegotiated again.
    FormatCleared,
    /// Allocate buffers and pass them to
    /// [`super::ClientNode::provide_buffers`].
    AllocateBuffers(BufferRequest),
    /// PortBuffers was sent; [`super::ClientNode::buffer_layout`] holds the
    /// meta and chunk offsets of each buffer.
    BuffersReady { n_buffers: u32 },
    /// The graph dropped its buffers. The caller's slots stay with the
    /// node and are offered again on the next buffer negotiation.
    BuffersCleared,
    /// Start producing frames: drain the own eventfd (Transport read
    /// fd), then call [`super::ClientNode::driver_cycle`] each frame. The
    /// own activation is already marked schedulable (`FINISHED`).
    Started,
    /// Stop producing frames; buffers stay.
    Paused,
    /// Stop producing frames; format and graph buffers are cleared.
    Suspended,
    /// Another consumer linked to the port. It gets no frames; show it
    /// with `peer_id` so the user can stop it.
    ExtraViewer { mix_id: u32, peer_id: u32 },
    /// The extra consumer of `mix_id` unlinked.
    ExtraViewerGone { mix_id: u32 },
    /// The node failed and ignores all further messages. A
    /// [`Error::VersionMismatch`] means the PipeWire version is not
    /// supported.
    Failed(Error),
}
