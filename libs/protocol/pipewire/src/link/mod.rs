//! PipeWire connection I/O for one exported stream node.
//!
//! [`NodeLink`] owns the socket to the daemon and runs the in-house
//! client node ([`crate::node::ClientNode`]) over it: framing,
//! fd passing, shared memory blocks, the Transport eventfds and peer
//! signal eventfds, and the slot fds named in PortBuffers. The caller
//! watches [`NodeLink::socket`] (readable, and writable while
//! [`NodeLink::wants_write`]) and [`NodeLink::cycle_fd`]; nothing else
//! wakes the process, and the per-frame path neither allocates nor makes
//! syscalls beyond one eventfd write per signalled node.

mod cursor_meta;
mod cycle;
mod frame_meta;
mod incoming;
mod memory;
mod outgoing;
mod slot_fds;
mod transport;

use std::ffi::OsString;
use std::io;
use std::os::fd::BorrowedFd;
use std::path::PathBuf;

use crate::meta::Region;
pub use cursor_meta::CursorFrame;
pub use transport::NodeLink;

/// Socket name libpipewire connects to without `PIPEWIRE_REMOTE`.
const DEFAULT_REMOTE: &str = "pipewire-0";

/// One plane of a caller buffer slot for [`NodeLink::provide_buffers`].
///
/// ```
/// use stilra_pipewire::link::PlaneFd;
/// # fn example(fd: std::os::fd::BorrowedFd<'_>) {
/// let plane = PlaneFd { fd, offset: 0, size: 4096 };
/// # }
/// ```
#[derive(Clone, Copy, Debug)]
pub struct PlaneFd<'a> {
    /// The plane's memfd or dmabuf; duplicated, the caller keeps its fd.
    pub fd: BorrowedFd<'a>,
    /// Byte offset of the plane in the fd.
    pub offset: u32,
    /// Bytes available from `offset`.
    pub size: u32,
}

/// The planes of one buffer slot.
///
/// ```
/// use stilra_pipewire::link::{PlaneFd, SlotPlanes};
/// # fn example(plane: PlaneFd<'_>) {
/// let planes = [plane];
/// let slot = SlotPlanes { planes: &planes };
/// # }
/// ```
#[derive(Clone, Copy, Debug)]
pub struct SlotPlanes<'a> {
    pub planes: &'a [PlaneFd<'a>],
}

/// Metadata of one frame for [`NodeLink::write_frame`].
///
/// ```
/// use stilra_pipewire::{link::FrameMeta, meta::Region};
/// # fn example(crop: Region) {
/// let frame = FrameMeta {
///     pts_ns: 0, seq: 1, corrupted: false, crop, damage: &[crop],
///     chunk_offset: 0, chunk_size: 4096, stride: 128,
/// };
/// # }
/// ```
#[derive(Clone, Copy, Debug)]
pub struct FrameMeta<'a> {
    /// Presentation time, CLOCK_MONOTONIC ns.
    pub pts_ns: u64,
    pub seq: u64,
    /// Marks header and chunk corrupted (`SPA_META_HEADER_FLAG_CORRUPTED`,
    /// `SPA_CHUNK_FLAG_CORRUPTED`).
    pub corrupted: bool,
    pub crop: Region,
    /// Changed regions; more than the damage meta holds collapse into one
    /// bounding box.
    pub damage: &'a [Region],
    /// Valid bytes of plane 0.
    pub chunk_offset: u32,
    pub chunk_size: u32,
    pub stride: i32,
}

/// What a wakeup of [`NodeLink::cycle_fd`] meant.
///
/// ```
/// use stilra_pipewire::link::{NodeLink, Wake};
/// # fn example(node: &mut NodeLink, now_ns: u64) -> std::io::Result<()> {
/// if node.on_cycle_wake(now_ns)? == Wake::Completed {
///     // The driver can submit another frame.
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    /// Nothing to do.
    Spurious,
    /// Driving: the graph finished the cycle; the next frame may go.
    Completed,
    /// Following: another driver woke this node; call
    /// [`NodeLink::follower_cycle`].
    Follower,
}

/// Daemon socket path, resolved like libpipewire: `PIPEWIRE_REMOTE` (or
/// `pipewire-0`) as is when absolute, else inside `PIPEWIRE_RUNTIME_DIR`,
/// falling back to `XDG_RUNTIME_DIR`. Empty variables count as unset.
pub fn socket_path() -> Option<PathBuf> {
    socket_path_from(|name| std::env::var_os(name))
}

fn socket_path_from(lookup: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |name: &str| lookup(name).filter(|value| !value.is_empty());

    let remote =
        set("PIPEWIRE_REMOTE").map_or_else(|| PathBuf::from(DEFAULT_REMOTE), PathBuf::from);

    if remote.is_absolute() {
        return Some(remote);
    }

    let runtime_dir = set("PIPEWIRE_RUNTIME_DIR").or_else(|| set("XDG_RUNTIME_DIR"))?;

    Some(PathBuf::from(runtime_dir).join(remote))
}

fn invalid_data(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Codec errors surfacing on an io path.
fn codec_error(error: crate::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}
