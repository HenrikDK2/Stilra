use crate::{Result, State};
use std::{fs::File, os::fd::AsFd};
use wayland_client::{
    QueueHandle,
    protocol::{
        wl_buffer::WlBuffer,
        wl_shm::{Format, WlShm},
    },
};
use wm_sys::memory::anonymous_file;

pub struct Slot {
    pub buffer: WlBuffer,
    pub memory: File,
    pub busy: bool,
}
impl Drop for Slot {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}

impl Slot {
    pub fn new(w: usize, h: usize, id: u32, shm: &WlShm, q: &QueueHandle<State>) -> Result<Self> {
        let bytes = w
            .checked_mul(h)
            .and_then(|n| n.checked_mul(4))
            .filter(|&n| n <= i32::MAX as usize)
            .ok_or("output too large")?;
        let memory = anonymous_file()?;
        memory.set_len(bytes as u64)?;
        let pool = shm.create_pool(memory.as_fd(), bytes as i32, q, ());
        let buffer = pool.create_buffer(
            0,
            w as i32,
            h as i32,
            (w * 4) as i32,
            Format::Xrgb8888,
            q,
            id,
        );
        pool.destroy();
        Ok(Self {
            memory,
            buffer,
            busy: false,
        })
    }
}
