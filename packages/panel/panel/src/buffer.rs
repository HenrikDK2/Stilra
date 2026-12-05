use crate::{Result, State};
use std::os::fd::AsFd;
use wayland_client::{
    QueueHandle,
    protocol::{
        wl_buffer::WlBuffer,
        wl_shm::{Format, WlShm},
    },
};

use stilra_sys::memory::OutputMemory;

pub struct Slot {
    pub buffer: WlBuffer,
    pub memory: OutputMemory,
    pub stale: Vec<bool>,
    pub busy: bool,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}

impl Slot {
    pub fn record_damage(&mut self, index: usize, widgets: usize) {
        if self.stale.is_empty() {
            self.stale = vec![false; widgets];
            self.stale[0] = true;
        }

        self.stale[index] = true;
    }

    pub fn new(
        width: usize,
        height: usize,
        id: u32,
        shm: &WlShm,
        queue: &QueueHandle<State>,
    ) -> Result<Self> {
        let bytes = width
            .checked_mul(height)
            .and_then(|n| n.checked_mul(4))
            .filter(|&n| n <= i32::MAX as usize)
            .ok_or("output too large")?;
        let (memory, file) = OutputMemory::wayland_pool(bytes)?;
        let pool = shm.create_pool(file.as_fd(), bytes as i32, queue, ());
        let buffer = pool.create_buffer(
            0,
            width as i32,
            height as i32,
            (width * 4) as i32,
            Format::Argb8888,
            queue,
            id,
        );
        pool.destroy();
        Ok(Self {
            memory,
            stale: vec![],
            buffer,
            busy: false,
        })
    }
}
