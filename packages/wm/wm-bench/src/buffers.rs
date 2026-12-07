//! Release-paced SHM buffers backed by a deterministic scrolling scene.
use crate::damage::{
    BROWSER_TOOLBAR_HEIGHT, DAMAGED_LINE_ROWS, DamageMode, SHADOW_WIDTH, TEXT_LINE_HEIGHT,
};

use crate::slot_buffers::{AttachedFrame, Slot, SlotBuffers};
use crate::surface::Surface;
use crate::{MAX_DIMENSION, Result, content, udmabuf};
use std::{env, fs, os::fd::AsFd, os::unix::fs::FileExt, rc::Rc};

use stilra_sys::memory::OutputMemory;

use wayland_client::{
    QueueHandle,
    protocol::{wl_buffer, wl_shm, wl_surface},
};

use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1;

/// Pre-rendered scene taller than the surface; frames scroll through its rows.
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
        let width = previous.map_or(width, |atlas| {
            (atlas.width * 2).min(MAX_DIMENSION as usize).max(width)
        });
        let rows = previous.map_or(rows, |atlas| {
            (atlas.rows * 2)
                .min(MAX_DIMENSION as usize + scroll)
                .max(rows)
        });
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

/// Two release-paced buffers plus the atlas that scrolls through them.
pub struct Buffers {
    file: fs::File,
    mapped: Option<OutputMemory>,
    slots: Vec<Slot>,
    pub(crate) atlas: Rc<Atlas>,
    /// Atlas row offsets, one per animation frame.
    offsets: Vec<usize>,
    stride: usize,
    shadow: bool,
    browser: bool,
    /// Frames committed so far.
    frame: usize,
    /// Slot to try first on the next commit.
    next: usize,
    pub size: (i32, i32),
    damage_mode: DamageMode,
    terminal: bool,
}

/// Pixel rectangle `[left, right) x [top, bottom)` updated each animated frame.
struct Patch {
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
}

impl Buffers {
    pub fn new(
        shm: &wl_shm::WlShm,
        queue_handle: &QueueHandle<Surface>,
        size: (i32, i32),
        animate: bool,
        previous: Option<&Rc<Atlas>>,
        dmabuf: Option<&ZwpLinuxDmabufV1>,
    ) -> Result<Self> {
        let (width, height) = size;
        let kind = env::var("WM_BENCH_CONTENT")
            .unwrap_or_else(|_| if animate { "video" } else { "terminal" }.into());
        let kind = content::canonical(&kind);
        let mut offsets = content::offsets(kind, animate);
        let scroll = offsets.iter().copied().max().unwrap_or(0);
        let atlas = Atlas::fit(previous, kind, width as usize, height as usize, scroll)?;
        let stride = atlas.width * 4;
        let damage_mode = DamageMode::from_env()?;

        let buffer_bytes = stride as i32 * height;
        let map_shm = dmabuf.is_none() && env::var("WM_BENCH_SHM_MAPPED").as_deref() == Ok("1");

        let (mapped, file) = if map_shm {
            let (mapping, file) = OutputMemory::wayland_pool(2 * buffer_bytes as usize)?;
            (Some(mapping), file)
        } else {
            (None, stilra_sys::memory::anonymous_file()?)
        };
        let shadow = env::var("WM_BENCH_SHADOW").as_deref() == Ok("1");

        // Newly extended SHM is zero-filled, which already represents black XRGB.
        let mut initial = if kind == "synthetic-solid" && !shadow {
            Vec::new()
        } else {
            atlas.pixels[..buffer_bytes as usize].to_vec()
        };

        if kind == "terminal" {
            draw_prompt(&mut initial, stride, height as usize);
        }

        if shadow {
            draw_shadow(&mut initial, atlas.width, size);
        }

        let layout = udmabuf::Layout {
            width,
            height,
            stride: stride as i32,
            alpha: shadow,
        };

        let factory = SlotBuffers::new(shm, &file, layout, 2, dmabuf, queue_handle)?;
        let mut slots = Vec::new();

        for slot_index in 0..2 {
            file.write_all_at(&initial, (slot_index * buffer_bytes) as u64)?;
            slots.push(factory.buffer(slot_index, &initial)?);

            if slot_index == 0 && crate::gpu::requested() && damage_mode == DamageMode::Quarter {
                initial.resize(buffer_bytes as usize, 0);
                tint_quarter(&mut initial, stride, size);
            }
        }

        // Fixed slots never scroll: frames reattach them unchanged.
        if factory.fixed() {
            offsets.truncate(1);
        }

        drop(factory);

        Ok(Self {
            file,
            mapped,
            slots,
            atlas,
            offsets,
            stride,
            shadow,
            browser: kind == "browser",
            frame: 0,
            next: 0,
            size,
            damage_mode,
            terminal: kind == "terminal",
        })
    }

    pub fn release(&mut self, released: &wl_buffer::WlBuffer) {
        if let Some(slot) = self.slots.iter_mut().find(|slot| &slot.buffer == released) {
            slot.busy = false;
        }
    }

    /// Update and attach the next free slot. Returns None when both are busy.
    pub(crate) fn attach(
        &mut self,
        surface: &wl_surface::WlSurface,
        queue: &QueueHandle<Surface>,
        sync: Option<&mut crate::syncobj::ExplicitSync>,
    ) -> Result<Option<AttachedFrame>> {
        let Some(slot_index) = (0..2)
            .map(|distance| (distance + self.next) % 2)
            .find(|&index| !self.slots[index].busy)
        else {
            return Ok(None);
        };

        let patch = self.patch();
        let scrolls = self.offsets.len() > 1
            && self.frame != 0
            && patch.right > patch.left
            && patch.bottom > patch.top;
        if scrolls {
            self.write_patch(slot_index, &patch);
        }

        if self.slots[slot_index].rendered {
            sync.as_ref()
                .expect("GPU game needs explicit sync")
                .wait_release(slot_index)?;
        }

        let render_fence = self.slots[slot_index].refresh(queue)?;

        if let Some(sync) = sync {
            sync.points(slot_index, render_fence.as_ref().map(AsFd::as_fd))?;
        }

        surface.attach(Some(&self.slots[slot_index].buffer), 0, 0);
        self.damage(surface, &patch);
        self.frame = self.frame.wrapping_add(1);
        self.slots[slot_index].busy = true;
        self.next = (slot_index + 1) % 2;

        Ok(Some(AttachedFrame { render_fence }))
    }

    /// Rectangle that changes between animated frames.
    fn patch(&self) -> Patch {
        let (width, height) = self.size;
        let (damage_width, damage_height) = self.damage_mode.extent(self.size);
        let margin = if self.shadow { SHADOW_WIDTH } else { 0 };
        let top = margin.max(if self.browser {
            BROWSER_TOOLBAR_HEIGHT
        } else {
            0
        });

        let terminal_bottom = if self.terminal {
            (height - TEXT_LINE_HEIGHT).max(0)
        } else {
            height
        };

        Patch {
            left: margin,
            right: (margin + damage_width).min(width - margin),
            top,
            bottom: (top + damage_height)
                .min(terminal_bottom)
                .min(height - margin),
        }
    }

    /// Copy the current scroll offset's pixels for `patch` into slot `slot_index`.
    fn write_patch(&mut self, slot_index: usize, patch: &Patch) {
        let width = self.size.0;
        let slot_base = slot_index * self.stride * self.size.1 as usize;
        let source = self.offsets[self.frame % self.offsets.len()] * self.stride;
        let mut write = |start, end| {
            let bytes = &self.atlas.pixels[source + start..source + end];
            let target = slot_base + start;

            if let Some(mapped) = &mut self.mapped {
                mapped.copy(target, bytes)
            } else {
                self.file.write_all_at(bytes, target as u64)
            }
            .expect("write benchmark patch");
        };

        // A full-width patch is contiguous: copy it with one write.
        if patch.right == width {
            let start = patch.top as usize * self.stride;
            let end = patch.bottom as usize * self.stride;
            write(start, end);
            return;
        }

        for y in patch.top..patch.bottom {
            let row = y as usize * self.stride;
            let start = row + patch.left as usize * 4;
            let end = row + patch.right as usize * 4;
            write(start, end);
        }
    }

    fn damage(&self, surface: &wl_surface::WlSurface, patch: &Patch) {
        let (width, height) = self.size;

        if self.frame == 0 || self.damage_mode == DamageMode::Full {
            surface.damage(0, 0, width, height);
        } else if self.terminal && self.damage_mode == DamageMode::Auto {
            for y in (0..height).step_by(TEXT_LINE_HEIGHT as usize) {
                surface.damage(0, y, width, DAMAGED_LINE_ROWS.min(height - y));
            }
        } else {
            surface.damage(
                patch.left,
                patch.top,
                (patch.right - patch.left).max(0),
                (patch.bottom - patch.top).max(0),
            );
        }
    }
}

fn tint_quarter(pixels: &mut [u8], stride: usize, size: (i32, i32)) {
    let (width, height) = DamageMode::Quarter.extent(size);

    for row in pixels.chunks_exact_mut(stride).take(height as usize) {
        for pixel in row[..width as usize * 4].as_chunks_mut::<4>().0 {
            pixel[2] ^= 0x80;
        }
    }
}

impl Drop for Buffers {
    fn drop(&mut self) {
        for slot in &self.slots {
            slot.buffer.destroy();
        }
    }
}
