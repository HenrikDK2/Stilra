//! Makes the `wl_buffer` of each bench slot: a range of the shm pool.
use crate::{Result, surface::Surface};
use std::{fs::File, os::fd::AsFd};

use wayland_client::{
    QueueHandle,
    protocol::{wl_buffer, wl_shm, wl_shm_pool},
};

/// Pixel layout of one slot: `stride` bytes per row, `alpha` for ARGB.
#[derive(Clone, Copy)]
pub(crate) struct Layout {
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) stride: i32,
    pub(crate) alpha: bool,
}

/// Creates slot buffers over `file`, which holds the slots back to back.
pub(crate) struct SlotBuffers<'a> {
    pool: wl_shm_pool::WlShmPool,
    layout: Layout,
    queue_handle: &'a QueueHandle<Surface>,
}

impl<'a> SlotBuffers<'a> {
    /// Sizes `file` for `slots` buffers of `layout`.
    pub(crate) fn new(
        shm: &wl_shm::WlShm,
        file: &File,
        layout: Layout,
        slots: i32,
        queue_handle: &'a QueueHandle<Surface>,
    ) -> Result<Self> {
        let buffer_bytes = layout.stride * layout.height;
        file.set_len((buffer_bytes * slots) as u64)?;
        let pool = shm.create_pool(file.as_fd(), buffer_bytes * slots, queue_handle, ());

        Ok(Self {
            pool,
            layout,
            queue_handle,
        })
    }

    /// The buffer of slot `index`.
    pub(crate) fn buffer(&self, index: i32) -> Slot {
        let layout = self.layout;
        let offset = index * layout.stride * layout.height;
        let buffer = self.pool.create_buffer(
            offset,
            layout.width,
            layout.height,
            layout.stride,
            shm_format(layout.alpha),
            self.queue_handle,
            (),
        );

        Slot {
            buffer,
            busy: false,
        }
    }
}

/// One buffer slot, reusable only after the compositor releases it.
pub(crate) struct Slot {
    pub(crate) buffer: wl_buffer::WlBuffer,
    pub(crate) busy: bool,
}

impl Drop for SlotBuffers<'_> {
    fn drop(&mut self) {
        self.pool.destroy();
    }
}

fn shm_format(alpha: bool) -> wl_shm::Format {
    if alpha {
        wl_shm::Format::Argb8888
    } else {
        wl_shm::Format::Xrgb8888
    }
}
