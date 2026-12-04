use crate::{
    Result, State,
    options::{Effect, Settings},
    playlist::Playlist,
};
use std::os::fd::AsFd;
use std::{fs::File, os::unix::fs::FileExt};
use wayland_client::{
    Proxy, QueueHandle,
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_output::WlOutput,
        wl_shm::{Format, WlShm},
        wl_surface::WlSurface,
    },
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};
use wm_sys::memory::anonymous_file;

struct Slot {
    buffer: WlBuffer,
    memory: File,
    busy: bool,
}
impl Drop for Slot {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}
pub struct Screen {
    pub output: WlOutput,
    pub surface: Option<WlSurface>,
    pub role: Option<ZwlrLayerSurfaceV1>,
    pub name: String,
    pub scale: i32,
    pub logical: (u32, u32),
    pub generation: u64,
    pub settings: Option<Settings>,
    pub playlist: Option<Playlist>,
    pub current: Option<Vec<u32>>,
    pub next: Option<Vec<u32>>,
    pub working: bool,
    pub shown: Option<std::path::PathBuf>,
    pub frame_ready: bool,
    pub deadline: u64,
    pub started: Option<u64>,
    slots: Vec<Slot>,
    row: Vec<u8>,
    edge: usize,
}
impl Screen {
    pub fn new(output: WlOutput) -> Self {
        Self {
            output,
            surface: None,
            role: None,
            name: String::new(),
            scale: 1,
            logical: (0, 0),
            generation: 0,
            settings: None,
            playlist: None,
            current: None,
            next: None,
            working: false,
            shown: None,
            frame_ready: true,
            deadline: 0,
            started: None,
            slots: vec![],
            row: vec![],
            edge: 0,
        }
    }
    pub fn create(
        &mut self,
        id: u32,
        c: &WlCompositor,
        shell: &ZwlrLayerShellV1,
        q: &QueueHandle<State>,
    ) {
        let s = c.create_surface(q, ());
        let role = shell.get_layer_surface(
            &s,
            Some(&self.output),
            Layer::Background,
            "wallpaper".into(),
            q,
            id,
        );
        role.set_size(0, 0);
        role.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
        role.set_exclusive_zone(-1);
        role.set_keyboard_interactivity(KeyboardInteractivity::None);
        let empty = c.create_region(q, ());
        s.set_input_region(Some(&empty));
        empty.destroy();
        s.commit();
        self.surface = Some(s);
        self.role = Some(role);
    }
    pub fn reset(&mut self) {
        self.generation += 1;
        self.settings = None;
        self.playlist = None;
        self.current = None;
        self.next = None;
        self.slots.clear();
        self.started = None;
        self.working = false;
        self.frame_ready = true;
    }
    pub fn size(&self) -> Option<(usize, usize)> {
        (self.logical.0 != 0 && self.logical.1 != 0).then(|| {
            (
                self.logical.0 as usize * self.scale as usize,
                self.logical.1 as usize * self.scale as usize,
            )
        })
    }
    pub fn release(&mut self, buf: &WlBuffer) {
        if let Some(slot) = self.slots.iter_mut().find(|s| s.buffer == *buf) {
            slot.busy = false;
        }
        if self.started.is_none()
            && self.slots.len() > 1
            && let Some(i) = self.slots.iter().position(|s| !s.busy)
        {
            self.slots.swap_remove(i);
        }
    }
    pub fn paint(&mut self, id: u32, shm: &WlShm, q: &QueueHandle<State>, now: u64) -> Result<()> {
        let (w, h) = self.size().ok_or("missing output dimensions")?;
        let i = if let Some(i) = self.slots.iter().position(|s| !s.busy) {
            i
        } else if self.slots.len() < 2 {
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
            self.slots.push(Slot {
                memory,
                buffer,
                busy: false,
            });
            self.slots.len() - 1
        } else {
            return Ok(());
        };
        let s = self.surface.as_ref().unwrap();
        let settings = self.settings.as_ref().unwrap();
        let new = self.next.as_ref().unwrap();
        let slot = &mut self.slots[i];
        let old = self.current.as_deref();
        let elapsed = if old.is_some() && settings.effect != Effect::None {
            now - self.started.unwrap_or(now)
        } else {
            settings.duration
        };
        let finished = elapsed >= settings.duration;
        let edge = if finished {
            w
        } else {
            (u128::from(elapsed) * w as u128 / u128::from(settings.duration)) as usize
        };
        let alpha = if finished {
            256
        } else {
            (u128::from(elapsed) * 256 / u128::from(settings.duration)) as u32
        };
        self.row.resize(w * 4, 0);
        for y in 0..h {
            let base = y * w;
            for (x, dst) in self.row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let p = if let Some(old) = old
                    && !finished
                {
                    match settings.effect {
                        Effect::Slide => {
                            if x + edge < w {
                                old[base + x + edge]
                            } else {
                                new[base + x + edge - w]
                            }
                        }
                        Effect::Wipe => {
                            if x < edge {
                                new[base + x]
                            } else {
                                old[base + x]
                            }
                        }
                        Effect::Fade => blend(old[base + x], new[base + x], alpha),
                        Effect::None => new[base + x],
                    }
                } else {
                    new[base + x]
                };
                dst.copy_from_slice(&p.to_ne_bytes());
            }
            slot.memory.write_all_at(&self.row, (base * 4) as u64)?;
        }
        if s.version() >= 3 {
            s.set_buffer_scale(self.scale);
        }
        s.attach(Some(&slot.buffer), 0, 0);
        let left = if self.started.is_some() && settings.effect == Effect::Wipe {
            self.edge
        } else {
            0
        };
        let right = if old.is_some() && settings.effect == Effect::Wipe {
            edge
        } else {
            w
        };
        if s.version() >= 4 {
            s.damage_buffer(left as i32, 0, (right - left) as i32, h as i32);
        } else {
            s.damage(0, 0, i32::MAX, i32::MAX);
        }
        self.edge = edge;
        if finished {
            self.shown = self.playlist.as_ref().and_then(|list| list.last.clone());
            self.current = self.next.take();
            self.started = None;
            self.deadline = now.saturating_add(settings.interval);
            if settings.interval == 0 || !self.playlist.as_ref().is_some_and(Playlist::multiple) {
                self.current = Some(Vec::new());
            }
        } else {
            self.started.get_or_insert(now);
            self.frame_ready = false;
            s.frame(q, (id, self.generation));
        }
        slot.busy = true;
        s.commit();
        Ok(())
    }
}
fn blend(a: u32, b: u32, t: u32) -> u32 {
    let rb = ((a & 0xff00ff) * (256 - t) + (b & 0xff00ff) * t) >> 8 & 0xff00ff;
    let g = ((a & 0xff00) * (256 - t) + (b & 0xff00) * t) >> 8 & 0xff00;
    0xff000000 | rb | g
}
impl Drop for Screen {
    fn drop(&mut self) {
        if let Some(role) = self.role.take() {
            role.destroy();
        }
        if let Some(s) = self.surface.take() {
            s.destroy();
        }
        if self.output.version() >= 3 {
            self.output.release();
        }
    }
}
