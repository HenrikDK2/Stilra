//! The last shm attachment of a surface, kept to read its whole image from again.

use std::sync::Arc;
use wayland_server::Weak;
use wayland_server::protocol::wl_buffer::WlBuffer;

/// The last shm attachment, to read the whole image from again.
pub struct Source {
    pub buffer: Attachment,
    /// Row hashes of its image, kept while the shown copy is smaller than the buffer.
    pub rows: Option<Arc<Vec<u64>>>,
}

pub enum Attachment {
    /// Usable only while the client keeps the buffer.
    Live(Weak<WlBuffer>),
    Kept(WlBuffer),
}
