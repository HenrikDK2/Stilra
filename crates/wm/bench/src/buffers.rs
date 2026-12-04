//! Release-paced SHM buffers backed by a deterministic scrolling scene.
use crate::surface::Surface;
use crate::{Result, content};
use std::{
    env, fs,
    os::{fd::AsFd, unix::fs::FileExt},
    path::Path,
    rc::Rc,
};

use wayland_client::{
    QueueHandle,
    protocol::{wl_buffer, wl_shm},
};

pub(crate) struct Atlas {
    pixels: Vec<u8>,
    width: usize,
    rows: usize,
}

impl Atlas {
    fn fit(
        previous: Option<&Rc<Self>>,
        kind: &str,
        width: usize,
        height: usize,
        scroll: usize,
    ) -> Result<Rc<Self>> {
        let rows = height + scroll;
        if let Some(atlas) = previous.filter(|atlas| atlas.width >= width && atlas.rows >= rows) {
            return Ok(Rc::clone(atlas));
        }

        // Grow geometrically so a continuous resize can keep using the same pixels.
        let width = previous.map_or(width, |atlas| (atlas.width * 2).min(8192).max(width));
        let rows = previous.map_or(rows, |atlas| (atlas.rows * 2).min(8192 + scroll).max(rows));
        let mut pixels = Vec::with_capacity(width * rows * 4);
        content::draw(&mut pixels, kind, width, rows, content::seed()?, "rgb")?;
        Ok(Rc::new(Self {
            pixels,
            width,
            rows,
        }))
    }
}

fn draw_prompt(frame: &mut [u8], stride: usize, height: usize) {
    // Keep the command prompt in place while the scrollback moves.
    let first_row = height.saturating_sub(16);
    for (row_index, row) in frame[first_row * stride..]
        .chunks_exact_mut(stride)
        .enumerate()
    {
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let cursor = (8..15).contains(&x) && (2..14).contains(&row_index);
            *pixel = if cursor {
                [187, 209, 172, 255]
            } else {
                [39, 32, 28, 255]
            };
        }
    }
}

fn draw_shadow(frame: &mut [u8], stride_pixels: usize, (width, height): (i32, i32)) {
    for (index, pixel) in frame.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (index % stride_pixels) as i32;
        let y = (index / stride_pixels) as i32;
        if x < width {
            let edge = x.min(width - 1 - x).min(y.min(height - 1 - y));
            if edge < 8 {
                *pixel = [0, 0, 0, (edge * 16) as u8];
            }
        }
    }
}

struct Slot {
    buffer: wl_buffer::WlBuffer,
    busy: bool,
}

pub struct Buffers {
    file: fs::File,
    slots: Vec<Slot>,
    pub(crate) atlas: Rc<Atlas>,
    offsets: Vec<usize>,
    stride: usize,
    shadow: bool,
    browser: bool,
    frame: usize,
    next: usize,
    pub size: (i32, i32),
    mode: String,
    terminal: bool,
}

impl Buffers {
    pub fn new(
        shm: &wl_shm::WlShm,
        q: &QueueHandle<Surface>,
        size: (i32, i32),
        animate: bool,
        previous: Option<&Rc<Atlas>>,
    ) -> Result<Self> {
        let path =
            Path::new(&env::var("XDG_RUNTIME_DIR")?).join(format!("shm-{}", std::process::id()));
        let file = fs::OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)?;
        fs::remove_file(path)?;

        let (w, h) = size;
        let kind = env::var("WM_BENCH_CONTENT")
            .unwrap_or_else(|_| if animate { "video" } else { "terminal" }.into());
        let kind = content::canonical(&kind);
        let offsets = content::offsets(kind, animate);
        let scroll = offsets.iter().copied().max().unwrap_or(0);
        let atlas = Atlas::fit(previous, kind, w as usize, h as usize, scroll)?;
        let stride = atlas.width * 4;
        let mode = env::var("WM_BENCH_DAMAGE").unwrap_or_else(|_| "auto".into());
        if !matches!(mode.as_str(), "auto" | "full" | "cell" | "line" | "25%") {
            return Err("invalid WM_BENCH_DAMAGE".into());
        }

        let bytes = stride as i32 * h;
        file.set_len((bytes * 2) as u64)?;
        let pool = shm.create_pool(file.as_fd(), bytes * 2, q, ());
        let shadow = env::var("WM_BENCH_SHADOW").as_deref() == Ok("1");
        let format = if shadow {
            wl_shm::Format::Argb8888
        } else {
            wl_shm::Format::Xrgb8888
        };

        let mut slots = Vec::new();
        // Newly extended SHM is zero-filled, which already represents black XRGB.
        let mut initial = if kind == "synthetic-solid" && !shadow {
            Vec::new()
        } else {
            atlas.pixels[..bytes as usize].to_vec()
        };
        if kind == "terminal" {
            draw_prompt(&mut initial, stride, h as usize);
        }
        if shadow {
            draw_shadow(&mut initial, atlas.width, size);
        }

        for i in 0..2 {
            file.write_all_at(&initial, (i * bytes) as u64)?;
            let buffer = pool.create_buffer(i * bytes, w, h, stride as i32, format, q, ());
            slots.push(Slot {
                buffer,
                busy: false,
            });
        }
        pool.destroy();
        Ok(Self {
            file,
            slots,
            atlas,
            offsets,
            stride,
            shadow,
            browser: kind == "browser",
            frame: 0,
            next: 0,
            size,
            mode,
            terminal: kind == "terminal",
        })
    }

    pub fn release(&mut self, buf: &wl_buffer::WlBuffer) {
        if let Some(slot) = self.slots.iter_mut().find(|slot| &slot.buffer == buf) {
            slot.busy = false;
        }
    }

    pub fn attach(&mut self, surface: &wayland_client::protocol::wl_surface::WlSurface) -> bool {
        let Some(i) = (0..2)
            .map(|d| (d + self.next) % 2)
            .find(|&i| !self.slots[i].busy)
        else {
            return false;
        };
        let (w, h) = self.size;
        let (dw, dh) = match self.mode.as_str() {
            "cell" => (w.min(8), h.min(16)),
            "line" => (w, h.min(16)),
            "25%" => (1.max(w / 2), 1.max(h / 2)),
            _ => (w, h),
        };
        let bytes = self.stride * h as usize;
        let base = i * bytes;
        let src = self.offsets[self.frame % self.offsets.len()] * self.stride;
        let margin = if self.shadow { 8 } else { 0 };
        let top = margin.max(if self.browser { 36 } else { 0 });
        let right = (margin + dw).min(w - margin);
        let bottom = (top + dh)
            .min(if self.terminal { (h - 16).max(0) } else { h })
            .min(h - margin);
        if self.offsets.len() > 1 && self.frame != 0 && right > margin && bottom > top {
            if right == w {
                let start = top as usize * self.stride;
                let end = bottom as usize * self.stride;
                self.file
                    .write_all_at(
                        &self.atlas.pixels[src + start..src + end],
                        (base + start) as u64,
                    )
                    .expect("write benchmark frame");
            } else {
                for y in top..bottom {
                    let row = y as usize * self.stride;
                    let start = row + margin as usize * 4;
                    let end = row + right as usize * 4;
                    self.file
                        .write_all_at(
                            &self.atlas.pixels[src + start..src + end],
                            (base + start) as u64,
                        )
                        .expect("write benchmark patch");
                }
            }
        }
        surface.attach(Some(&self.slots[i].buffer), 0, 0);
        if self.frame == 0 || self.mode == "full" {
            surface.damage(0, 0, w, h);
        } else if self.terminal && self.mode == "auto" {
            for y in (0..h).step_by(16) {
                surface.damage(0, y, w, 13.min(h - y));
            }
        } else {
            surface.damage(margin, top, (right - margin).max(0), (bottom - top).max(0));
        }
        self.frame = self.frame.wrapping_add(1);
        self.slots[i].busy = true;
        self.next = (i + 1) % 2;
        true
    }
}

impl Drop for Buffers {
    fn drop(&mut self) {
        for slot in &self.slots {
            slot.buffer.destroy();
        }
    }
}
