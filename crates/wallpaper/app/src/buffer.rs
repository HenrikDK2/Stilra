//! Shared-memory buffer slots.

use crate::{Result, State};
use std::os::fd::AsFd;
use wayland_client::{
    QueueHandle,
    protocol::{
        wl_buffer::WlBuffer,
        wl_shm::{Format, WlShm},
    },
};

use wm_sys::memory::OutputMemory;

/// Bytes per Xrgb8888 pixel.
const BYTES_PER_PIXEL: usize = 4;

/// One wl_buffer with its mapped pixels.
pub struct Slot {
    pub buffer: WlBuffer,
    /// Mapping; dropped once the final image is shown to free memory.
    pub memory: Option<OutputMemory>,
    /// Columns of the new image already drawn into this buffer, during a transition.
    pub edge: Option<usize>,
    /// The compositor holds this buffer until it sends release.
    pub busy: bool,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}

impl Slot {
    pub fn new(
        width: usize,
        height: usize,
        id: u32,
        shm: &WlShm,
        queue: &QueueHandle<State>,
    ) -> Result<Self> {
        let bytes = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(BYTES_PER_PIXEL))
            .filter(|&bytes| bytes <= i32::MAX as usize)
            .ok_or("output too large")?;
        let (memory, file) = OutputMemory::wayland_pool(bytes)?;
        let pool = shm.create_pool(file.as_fd(), bytes as i32, queue, ());
        let buffer = pool.create_buffer(
            0,
            width as i32,
            height as i32,
            (width * BYTES_PER_PIXEL) as i32,
            Format::Xrgb8888,
            queue,
            id,
        );
        pool.destroy();

        Ok(Self {
            memory: Some(memory),
            edge: None,
            buffer,
            busy: false,
        })
    }
}
