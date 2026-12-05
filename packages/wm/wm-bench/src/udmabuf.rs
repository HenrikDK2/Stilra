//! Client buffers backed by udmabuf: memfd pages exported as linux-dmabuf buffers.
//!
//! The compositor imports these through its dmabuf path, which is the path a GPU
//! client uses, while the bench keeps writing frames into the memfd with plain writes.
use crate::{Result, surface::Surface};
use std::{fs::File, os::fd::AsFd};

use stilra_sys::dmabuf::Udmabuf;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop, protocol::wl_buffer};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1::{self as params, Flags},
    zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
};

/// Environment variable that selects the buffer kind; the value `udmabuf` enables this module.
const BUFFER_KIND_VARIABLE: &str = "WM_BENCH_BUFFER";

/// Linear layout: the only modifier udmabuf memory can honestly claim.
const LINEAR_MODIFIER: u32 = 0;

const PAGE_BYTES: i32 = 4096;

/// `XR24` and `AR24` fourcc codes of `XRGB8888` and `ARGB8888`.
const XRGB8888: u32 = u32::from_le_bytes(*b"XR24");
const ARGB8888: u32 = u32::from_le_bytes(*b"AR24");

delegate_noop!(Surface: ignore ZwpLinuxDmabufV1);

impl Dispatch<params::ZwpLinuxBufferParamsV1, ()> for Surface {
    fn event(
        _: &mut Self,
        _: &params::ZwpLinuxBufferParamsV1,
        _: params::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }

    wayland_client::event_created_child!(
        Surface,
        params::ZwpLinuxBufferParamsV1,
        [0 => (wl_buffer::WlBuffer, ())]
    );
}

/// True when the environment asks for udmabuf-backed buffers.
pub(crate) fn requested() -> bool {
    std::env::var(BUFFER_KIND_VARIABLE).as_deref() == Ok("udmabuf")
}

/// Pixel geometry of one buffer.
#[derive(Clone, Copy)]
pub(crate) struct Layout {
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) stride: i32,
    pub(crate) alpha: bool,
}

/// Wraps memfd regions as dmabufs; the memfd must already have its final size.
pub(crate) struct Exporter {
    device: Udmabuf,
}

impl Exporter {
    /// Opens `/dev/udmabuf` and seals `file` against resizing, as udmabuf requires.
    pub(crate) fn new(file: &File, buffer_bytes: i32) -> Result<Self> {
        if buffer_bytes % PAGE_BYTES != 0 {
            return Err("udmabuf buffers need a page-aligned size; pick another size".into());
        }

        stilra_sys::memory::seal_size(file)?;

        Ok(Self {
            device: Udmabuf::open()?,
        })
    }

    /// One compositor-visible buffer over the pixels of `file` starting at `offset`.
    pub(crate) fn buffer(
        &self,
        manager: &ZwpLinuxDmabufV1,
        file: &File,
        offset: i32,
        layout: Layout,
        queue_handle: &QueueHandle<Surface>,
    ) -> Result<wl_buffer::WlBuffer> {
        let bytes = i64::from(layout.stride) * i64::from(layout.height);
        let dmabuf = self
            .device
            .create(file.as_fd(), offset as u64, bytes as u64)?;

        let request = manager.create_params(queue_handle, ());
        request.add(
            dmabuf.as_fd(),
            0,
            0,
            layout.stride as u32,
            0,
            LINEAR_MODIFIER,
        );

        let format = if layout.alpha { ARGB8888 } else { XRGB8888 };
        let buffer = request.create_immed(
            layout.width,
            layout.height,
            format,
            Flags::empty(),
            queue_handle,
            (),
        );
        request.destroy();

        Ok(buffer)
    }
}
