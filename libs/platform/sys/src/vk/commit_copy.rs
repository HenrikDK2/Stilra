//! Client pixels copied at commit time straight into upload staging.
//!
//! A surface that already has a texture keeps no CPU pixel copy. The commit writes its
//! damage into a pooled staging buffer, the next frame records one GPU copy per buffer
//! into the texture, and `read_texture` rebuilds the pixels for the rare reader that
//! needs them.
use super::canvas::{Area, Canvas};
use super::ffi::*;
use super::staging::Staging;
use super::texture::{
    VK_ACCESS_SHADER_READ_BIT, VK_ACCESS_TRANSFER_WRITE_BIT, VK_IMAGE_LAYOUT_GENERAL,
    VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
};

use super::{Format, Uploads};
use std::collections::HashMap;
use std::io::{Error, Result};

const BYTES_PER_PIXEL: usize = 4;
const BUFFER_USAGE_TRANSFER_SRC: u32 = 0x1;
const BUFFER_USAGE_TRANSFER_DST: u32 = 0x2;
const IMAGE_ASPECT_COLOR: u32 = 0x1;
/// Staging sizes round up so buffers serve damage of slightly different sizes.
const GRANULE: usize = 64 * 1024;
/// Idle buffers kept for the next commit; the rest are freed.
const FREE_BUFFERS: usize = 1;

struct Pending {
    area: Area,
    staging: Staging,
}

/// Staging buffers holding commits the next frame has not uploaded yet.
#[derive(Default)]
pub(super) struct CommitCopies {
    pending: HashMap<u32, Vec<Pending>>,
    /// Recorded into the frame in flight.
    inflight: Vec<Staging>,
    free: Vec<Staging>,
}

impl CommitCopies {
    fn recycle(&mut self, staging: Staging) {
        self.free.push(staging);
        self.free
            .sort_by_key(|staging| std::cmp::Reverse(staging.len()));
        self.free.truncate(FREE_BUFFERS);
    }

    /// Drops the commits of textures `keep` rejects.
    pub(super) fn retain(&mut self, keep: impl Fn(u32) -> bool) {
        let gone: Vec<u32> = self
            .pending
            .keys()
            .copied()
            .filter(|id| !keep(*id))
            .collect();

        for id in gone {
            for pending in self.pending.remove(&id).unwrap_or_default() {
                self.recycle(pending.staging);
            }
        }
    }

    /// Buffers no commit is waiting on.
    pub(super) fn holds_idle(&self) -> bool {
        !self.free.is_empty() || !self.inflight.is_empty()
    }

    /// Frees idle buffers once no frame is using them.
    pub(super) fn trim(&mut self) {
        self.free.clear();
    }

    /// The frame that recorded the in-flight copies completed.
    pub(super) fn complete(&mut self) {
        for staging in std::mem::take(&mut self.inflight) {
            self.recycle(staging);
        }
    }

    pub(super) fn bytes(&self) -> usize {
        let pending = self.pending.values().flatten().map(|p| p.staging.len());

        pending
            .chain(self.inflight.iter().map(Staging::len))
            .chain(self.free.iter().map(Staging::len))
            .sum()
    }
}

fn covers(outer: Area, inner: Area) -> bool {
    outer.x <= inner.x
        && outer.y <= inner.y
        && outer.x + outer.width as i32 >= inner.x + inner.width as i32
        && outer.y + outer.height as i32 >= inner.y + inner.height as i32
}

impl Canvas {
    /// Whether `id` has a plain surface texture of this size, ready for commit copies.
    pub fn texture_matches(&self, id: u32, width: u32, height: u32, alpha: bool) -> bool {
        self.textures.get(&id).is_some_and(|texture| {
            texture.dimensions == (width, height, alpha)
                && texture.format == Format::AR24.raw()
                && !texture.linear
                && !self.created.contains(&id)
        })
    }

    /// Whether commits of texture `id` wait for the next frame's upload.
    pub fn commit_pending(&self, id: u32) -> bool {
        self.commits.pending.get(&id).is_some_and(|v| !v.is_empty())
    }

    /// Reserves packed BGRA rows for `rect` of texture `id`; the next frame uploads
    /// them in order. Earlier copies that `rect` overwrites are dropped.
    pub fn commit_reserve(&mut self, id: u32, rect: Area) -> Result<&mut [u8]> {
        let size = rect.width as usize * rect.height as usize * BYTES_PER_PIXEL;
        let commits = &mut self.commits;
        let list = commits.pending.entry(id).or_default();
        let dropped = list
            .extract_if(.., |old| covers(rect, old.area))
            .collect::<Vec<_>>();

        for old in dropped {
            commits.recycle(old.staging);
        }

        let fit = commits
            .free
            .iter()
            .position(|staging| staging.len() >= size);
        let staging = match fit {
            Some(index) => commits.free.remove(index),
            None => {
                let capacity = size.next_multiple_of(GRANULE);
                let graphics = self.target.graphics.clone();
                let staging = Staging::new(graphics, capacity, BUFFER_USAGE_TRANSFER_SRC)?;

                // The mapping is handed out as initialized bytes.
                staging.zero();
                staging
            }
        };

        let list = commits.pending.entry(id).or_default();
        list.push(Pending {
            area: rect,
            staging,
        });

        Ok(list.last_mut().unwrap().staging.bytes_mut(size))
    }

    /// Forgets commits that texture `id` will never upload.
    pub fn commit_discard(&mut self, id: u32) {
        if let Some(list) = self.commits.pending.remove(&id) {
            for pending in list {
                self.commits.recycle(pending.staging);
            }
        }
    }

    /// Reads texture `id` as packed BGRA rows into `out`, then overlays the commits
    /// no frame has uploaded yet. Waits for the frame in flight.
    pub fn read_texture(&mut self, id: u32, out: &mut [u8]) -> Result<()> {
        let texture = self
            .textures
            .get(&id)
            .ok_or_else(|| Error::other("unknown texture"))?;
        let (width, height, _) = texture.dimensions;
        let size = width as usize * height as usize * BYTES_PER_PIXEL;

        if texture.pixel_bytes != BYTES_PER_PIXEL || out.len() != size {
            return Err(Error::other("texture readback size mismatch"));
        }

        let image = texture.image;
        self.slot.wait()?;
        let staging = Staging::readback(
            self.target.graphics.clone(),
            size,
            BUFFER_USAGE_TRANSFER_DST,
        )?;
        self.slot.begin()?;
        self.record_texture_read(image, &staging, width, height);
        let submission = self.slot.submit();
        self.slot.wait()?;
        drop(submission?);
        out.copy_from_slice(&staging.dump_bytes()[..size]);

        for pending in self.commits.pending.get(&id).into_iter().flatten() {
            let area = pending.area;
            let row = area.width as usize * BYTES_PER_PIXEL;
            let source = pending.staging.dump_bytes();

            for y in 0..area.height as usize {
                let dst =
                    ((area.y as usize + y) * width as usize + area.x as usize) * BYTES_PER_PIXEL;
                out[dst..dst + row].copy_from_slice(&source[y * row..(y + 1) * row]);
            }
        }

        Ok(())
    }

    fn record_texture_read(&self, image: Handle, staging: &Staging, width: u32, height: u32) {
        let barrier = MemoryBarrier {
            src_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT | VK_ACCESS_SHADER_READ_BIT,
            dst_access_mask: 0x800,
            ..Default::default()
        };

        let copy = BufferImageCopy {
            image_subresource: ImageSubresourceLayers {
                aspect_mask: IMAGE_ASPECT_COLOR,
                layer_count: 1,
                ..Default::default()
            },
            image_extent: Extent3D {
                width,
                height,
                depth: 1,
            },
            ..Default::default()
        };

        let functions = &self.target.graphics.functions;

        // SAFETY: recorded outside a pass on the owning queue; the texture stays in
        // GENERAL, and the packed rectangle fills the readback buffer.
        unsafe {
            (functions.barrier)(
                self.slot.command,
                VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                0,
                1,
                &barrier,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
            );
            (functions.download)(
                self.slot.command,
                image,
                VK_IMAGE_LAYOUT_GENERAL,
                staging.buffer,
                1,
                &copy,
            );
        }

        self.record_host_read_barrier();
    }
}

impl Uploads<'_> {
    /// Records the copies of commits waiting for texture `id`. Returns whether any.
    pub fn apply_commits(&mut self, id: u32) -> Result<bool> {
        let canvas = &mut self.canvas;
        let Some(list) = canvas.commits.pending.remove(&id) else {
            return Ok(false);
        };

        let texture = canvas
            .textures
            .get(&id)
            .ok_or_else(|| Error::other("unknown texture"))?;
        let any = !list.is_empty();

        for pending in list {
            canvas.before_upload();
            let area = pending.area;
            let copy = BufferImageCopy {
                image_subresource: ImageSubresourceLayers {
                    aspect_mask: IMAGE_ASPECT_COLOR,
                    layer_count: 1,
                    ..Default::default()
                },
                image_offset: Offset3D {
                    x: area.x,
                    y: area.y,
                    z: 0,
                },
                image_extent: Extent3D {
                    width: area.width,
                    height: area.height,
                    depth: 1,
                },
                ..Default::default()
            };

            // SAFETY: the rectangle lies in the texture and fits the buffer, which
            // `inflight` keeps alive until the frame completes.
            unsafe {
                (canvas.target.graphics.functions.upload)(
                    canvas.slot.command,
                    pending.staging.buffer,
                    texture.image,
                    VK_IMAGE_LAYOUT_GENERAL,
                    1,
                    &copy,
                )
            };
            canvas.commits.inflight.push(pending.staging);
        }

        Ok(any)
    }
}
