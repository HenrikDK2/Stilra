//! Capture targets over client buffers: wm reads its buffer data into the plain
//! views of `wm_capture::client`; the target itself lives in `wm_capture`.

use std::os::fd::{AsFd, BorrowedFd};

use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_capture::client::{ClientBuffer, Dmabuf, Shm};
use wm_core::layout::Rect;

pub(crate) use wm_capture::target::*;

use crate::handlers::{Buffer, linux_dmabuf::Image};

/// Build a target for `buffer`; see [`Target::new`].
pub(crate) fn target(
    buffer: &WlBuffer,
    crop: Rect,
    fourcc: [u8; 4],
    hdr_allowed: bool,
) -> Result<Target, Refused> {
    Target::new(view(buffer), crop, fourcc, hdr_allowed)
}

/// Validate `buffer` constraints without mapping it; see [`Target::check_constraints`].
pub(crate) fn check_constraints(
    buffer: &WlBuffer,
    crop: Rect,
    fourcc: [u8; 4],
    hdr_allowed: bool,
) -> Result<(), Refused> {
    Target::check_constraints(view(buffer), crop, fourcc, hdr_allowed)
}

fn view(buffer: &WlBuffer) -> ClientBuffer<'_> {
    if let Some(shm) = buffer.data::<Buffer>() {
        return ClientBuffer::Shm(Shm {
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
        return ClientBuffer::Other;
    };

    ClientBuffer::Dmabuf(Dmabuf {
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

fn dmabuf_fd(buffer: &WlBuffer) -> Option<BorrowedFd<'_>> {
    buffer.data::<Image>().map(|image| image.fd.as_fd())
}
