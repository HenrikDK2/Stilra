//! Client buffers as capture sees them: the compositor reads its buffer data
//! into these views, so capture needs no compositor types.

use std::{fs::File, os::fd::BorrowedFd};
use wayland_server::protocol::wl_buffer::WlBuffer;

/// Descriptor of a live dma-buf client buffer, read from the compositor's buffer
/// data; `None` once the client destroyed the buffer. Called around each CPU
/// access window (fence, sync start, sync end), never per row.
pub type DmabufFd = for<'b> fn(&'b WlBuffer) -> Option<BorrowedFd<'b>>;

/// A client buffer as the compositor's buffer data describes it.
pub enum ClientBuffer<'a> {
    Shm(Shm<'a>),
    Dmabuf(Dmabuf<'a>),
    /// Neither shm nor dma-buf: never a capture target.
    Other,
}

/// A `wl_shm` buffer: its pool file and layout.
pub struct Shm<'a> {
    pub file: &'a File,
    pub offset: usize,
    pub stride: usize,
    pub width: i32,
    pub height: i32,
    pub alpha: bool,
    pub ten_bit: bool,
}

/// A `linux-dmabuf` buffer: its first plane and the object to re-resolve it by.
pub struct Dmabuf<'a> {
    pub buffer: &'a WlBuffer,
    pub fd: &'a File,
    pub resolve: DmabufFd,
    pub format: [u8; 4],
    pub modifier: u64,
    pub offset: usize,
    pub stride: usize,
    pub width: i32,
    pub height: i32,
    pub inverted: bool,
}
