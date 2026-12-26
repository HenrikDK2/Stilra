//! Release-paced SHM buffers backed by a deterministic scrolling scene.
use crate::damage::{
    BROWSER_TOOLBAR_HEIGHT, DAMAGED_LINE_ROWS, DamageMode, SHADOW_WIDTH, TEXT_LINE_HEIGHT,
};

use crate::slot_buffers::{Layout, Slot, SlotBuffers};
use crate::surface::Surface;
use crate::{Result, content};
use std::{env, fs, os::unix::fs::FileExt, rc::Rc};

use wayland_client::{
    QueueHandle,
    protocol::{wl_buffer, wl_shm, wl_surface},
};

mod atlas;
use atlas::Atlas;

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
    ) -> Result<Self> {
        let (width, height) = size;
        let kind = env::var("WM_BENCH_CONTENT")
            .unwrap_or_else(|_| if animate { "video" } else { "terminal" }.into());
        let kind = content::canonical(&kind);
        let offsets = content::offsets(kind, animate);
        let scroll = offsets.iter().copied().max().unwrap_or(0);
        let scratch = atlas::scratch_dir(kind, animate);
        let atlas = Atlas::fit(
            previous,
            kind,
            width as usize,
            height as usize,
            scroll,
            scratch,
        )?;
        let stride = atlas.width * 4;
        let damage_mode = DamageMode::from_env()?;

        let buffer_bytes = stride as i32 * height;
        let file = stilra_sys::memory::anonymous_file()?;
        let shadow = env::var("WM_BENCH_SHADOW").as_deref() == Ok("1");

        // Newly extended SHM is zero-filled, which already represents black XRGB.
        let mut initial = if kind == "synthetic-solid" && !shadow {
            Vec::new()
        } else {
            atlas.initial(buffer_bytes as usize)?
        };

        if kind == "terminal" {
            draw_prompt(&mut initial, stride, height as usize);
        }

        if shadow {
            draw_shadow(&mut initial, atlas.width, size);
        }

        let layout = Layout {
            width,
            height,
            stride: stride as i32,
            alpha: shadow,
        };

        let factory = SlotBuffers::new(shm, &file, layout, 2, queue_handle)?;
        let mut slots = Vec::new();

        // `WM_BENCH_SHM_SPARSE=1` leaves the pool unpopulated, so the compositor refuses its
        // GPU import and copies on the CPU.
        let sparse = env::var("WM_BENCH_SHM_SPARSE").as_deref() == Ok("1");

        for slot_index in 0..2 {
            if !sparse {
                file.write_all_at(&initial, (slot_index * buffer_bytes) as u64)?;
            }
            slots.push(factory.buffer(slot_index));
        }

        drop(factory);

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
            damage_mode,
            terminal: kind == "terminal",
        })
    }

    pub fn release(&mut self, released: &wl_buffer::WlBuffer) {
        if let Some(slot) = self.slots.iter_mut().find(|slot| &slot.buffer == released) {
            slot.busy = false;
        }
    }

    /// Update and attach the next free slot. Returns false when both are busy.
    pub(crate) fn attach(&mut self, surface: &wl_surface::WlSurface, scale: i32) -> Result<bool> {
        let Some(slot_index) = (0..2)
            .map(|distance| (distance + self.next) % 2)
            .find(|&index| !self.slots[index].busy)
        else {
            return Ok(false);
        };

        let patch = self.patch();
        let scrolls = self.offsets.len() > 1
            && self.frame != 0
            && patch.right > patch.left
            && patch.bottom > patch.top;
        if scrolls {
            self.write_patch(slot_index, &patch);
        }

        surface.attach(Some(&self.slots[slot_index].buffer), 0, 0);
        self.damage(surface, &patch, scale);
        self.frame = self.frame.wrapping_add(1);
        self.slots[slot_index].busy = true;
        self.next = (slot_index + 1) % 2;

        Ok(true)
    }

    /// Rectangle that changes between animated frames.
    fn patch(&self) -> Patch {
        let (width, height) = self.size;
        let (damage_width, damage_height) = self.size;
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
        let write = |start, end| {
            let bytes = &self.atlas.animated_pixels()[source + start..source + end];
            let target = slot_base + start;

            self.file
                .write_all_at(bytes, target as u64)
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

    fn damage(&self, surface: &wl_surface::WlSurface, patch: &Patch, scale: i32) {
        let damage = |x, y, w, h| {
            let (left, width) = crate::damage::logical_span(x, w, scale);
            let (top, height) = crate::damage::logical_span(y, h, scale);
            surface.damage(left, top, width, height);
        };

        let (width, height) = self.size;

        if self.frame == 0 || self.damage_mode.claims_all() {
            damage(0, 0, width, height);
        } else if self.terminal && self.damage_mode == DamageMode::Auto {
            for y in (0..height).step_by(TEXT_LINE_HEIGHT as usize) {
                damage(0, y, width, DAMAGED_LINE_ROWS.min(height - y));
            }
        } else {
            damage(
                patch.left,
                patch.top,
                (patch.right - patch.left).max(0),
                (patch.bottom - patch.top).max(0),
            );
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
