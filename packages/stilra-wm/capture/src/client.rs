//! Client buffers as capture sees them: the layouts read from the buffer data
//! of `wm_buffer`.

use std::{
    fs::File,
    os::fd::{AsFd, BorrowedFd},
};
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_buffer::{dmabuf::Image, shm::Buffer};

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

impl<'a> ClientBuffer<'a> {
    /// The layout of `buffer`, read from the data its global attached.
    pub fn of(buffer: &'a WlBuffer) -> Self {
        if let Some(shm) = buffer.data::<Buffer>() {
            return Self::Shm(Shm {
                file: &shm.file,
                offset: shm.offset,
                stride: shm.stride,
                width: shm.w,
                height: shm.h,
                alpha: shm.alpha,
                ten_bit: shm.ten_bit,
            });
        }

        let Some(image) = buffer.data::<Image>() else {
            return Self::Other;
        };

        Self::Dmabuf(Dmabuf {
            buffer,
            fd: &image.fd,
            resolve: dmabuf_fd,
            format: image.format,
            modifier: image.modifier,
            offset: image.offset,
            stride: image.stride,
            width: image.width,
            height: image.height,
            inverted: image.inverted,
        })
    }
}

fn dmabuf_fd(buffer: &WlBuffer) -> Option<BorrowedFd<'_>> {
    buffer.data::<Image>().map(|image| image.fd.as_fd())
}
