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

pub struct Slot {
    pub buffer: WlBuffer,
    pub memory: Option<OutputMemory>,
    pub edge: Option<usize>,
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
        let (memory, file) = OutputMemory::wayland_pool(bytes)?;
        let pool = shm.create_pool(file.as_fd(), bytes as i32, q, ());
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
            memory: Some(memory),
            edge: None,
            buffer,
            busy: false,
        })
    }
}

/// Bounds of differences between the row before the push and its new pixels.
pub fn slide_damage(old: &[u32], new: &[u32], from: usize, to: usize, damage: &mut (usize, usize)) {
    let w = old.len();
    let delta = to - from;
    let a = w - to;
    let b = w - from;
    for (x, before, after) in [
        (0, &old[from..from + a], &old[to..]),
        (a, &old[from + a..], &new[..delta]),
        (b, &new[..from], &new[delta..to]),
    ] {
        let n = before.len();
        let prefix = damage.0.saturating_sub(x).min(n);
        if before[..prefix] != after[..prefix] {
            damage.0 = x + before[..prefix]
                .iter()
                .zip(after)
                .position(|(a, b)| a != b)
                .unwrap();
        }
        let start = damage.1.saturating_sub(x).min(n);
        if before[start..] != after[start..] {
            damage.1 = x
                + start
                + before[start..]
                    .iter()
                    .zip(&after[start..])
                    .rposition(|(a, b)| a != b)
                    .unwrap()
                + 1;
        }
    }
}
