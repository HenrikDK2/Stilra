//! What the caller hands the node for I/O: an outbox for messages and
//! access to mapped memory blocks.

use crate::shm::SharedWords;

/// Caller-chosen handle of an fd the caller owns, for example a buffer
/// pool slot's memfd. The node never touches fds; it only lists which
/// handles go with which message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FdToken(pub u64);

/// Encoded messages waiting to be sent.
///
/// Send `bytes` with `fds` attached (in order, no later than the bytes of
/// the message that names them), then [`clear`](Self::clear). Fd indices
/// inside each message count from that message's first fd, in the order
/// the fds appear here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outbox {
    pub bytes: Vec<u8>,
    pub fds: Vec<FdToken>,
}

impl Outbox {
    /// Empty outbox.
    pub fn new() -> Self {
        Self::default()
    }

    /// Nothing to send.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty() && self.fds.is_empty()
    }

    /// Forgets sent content, keeping capacity.
    pub fn clear(&mut self) {
        self.bytes.clear();
        self.fds.clear();
    }
}

/// Memory blocks the caller mapped after [`super::Event::MapMemory`].
///
/// A region covers its whole block from byte 0: offsets the daemon sends
/// (activations, IO areas, buffer metas) index it directly. Use real
/// atomics in the [`SharedWords`] implementation for memory peers write
/// concurrently.
pub trait Memory {
    type Region: SharedWords + ?Sized;

    /// Mapped block `mem_id`, or `None` when it is not mapped.
    fn region(&mut self, mem_id: u32) -> Option<&mut Self::Region>;
}

/// One plane of a caller buffer slot for
/// [`super::ClientNode::provide_buffers`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plane {
    /// The plane's memfd or dmabuf.
    pub fd: FdToken,
    /// Byte offset of the plane in the fd (`mapoffset`).
    pub offset: u32,
    /// Bytes available from `offset` (`maxsize`).
    pub size: u32,
}
