//! Client pixels copied at commit time straight into upload staging.
//!
//! A surface that already has a texture keeps no CPU pixel copy. The commit writes its
//! damage into a pooled staging buffer, the next frame records one GPU copy per buffer
//! into the texture, and `read_texture` rebuilds the pixels for the rare reader that
//! needs them.
use super::canvas::{Area, Canvas};
use super::ffi::*;
use super::host_pixels::HostPixels;
use super::staging::Staging;
use super::texture::{
    Texture, VK_ACCESS_SHADER_READ_BIT, VK_ACCESS_TRANSFER_WRITE_BIT, VK_IMAGE_LAYOUT_GENERAL,
    VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
};
use stilra_sys::memory::PixelMemory;

use super::commit_pool::{BUFFER_USAGE_TRANSFER_SRC, Pending, bucket};
use super::commit_stats::CommitStats;
use super::{Format, Uploads};
use std::io::{Error, Result};
use std::rc::Rc;

const BYTES_PER_PIXEL: usize = 4;
const BUFFER_USAGE_TRANSFER_DST: u32 = 0x2;
const IMAGE_ASPECT_COLOR: u32 = 0x1;

fn covers(outer: Area, inner: Area) -> bool {
    outer.x <= inner.x
        && outer.y <= inner.y
        && outer.x + outer.width as i32 >= inner.x + inner.width as i32
        && outer.y + outer.height as i32 >= inner.y + inner.height as i32
}

pub(super) enum Destination {
    Pages(HostPixels),
    Staging(Staging),
}

impl Canvas {
    /// Whether `id` has a surface texture of this size and filter, ready for commit
    /// copies. `linear` textures are buffer-size images sampled at another size.
    pub fn texture_matches(
        &self,
        id: u32,
        width: u32,
        height: u32,
        alpha: bool,
        linear: bool,
    ) -> bool {
        self.textures.get(&id).is_some_and(|texture| {
            texture.dimensions == (width, height, alpha)
                && texture.format == Format::AR24.raw()
                && texture.linear == linear
                && !self.created.contains(&id)
        })
    }

    /// Whether commits of texture `id` wait for the next frame's upload.
    pub fn commit_pending(&self, id: u32) -> bool {
        self.commits.pending.get(&id).is_some_and(|v| !v.is_empty())
    }

    /// Commits of texture `id` waiting for the next frame, and the area they cover.
    /// Callers merge many into one before reserving more (SYS-03).
    pub fn commit_extent(&self, id: u32) -> (usize, Option<Area>) {
        let list = self.commits.pending.get(&id).map_or(&[][..], Vec::as_slice);
        let extent = list.iter().map(|pending| pending.area).reduce(|a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            let right = (a.x + a.width as i32).max(b.x + b.width as i32);
            let bottom = (a.y + a.height as i32).max(b.y + b.height as i32);

            Area {
                x,
                y,
                width: (right - x) as u32,
                height: (bottom - y) as u32,
            }
        });

        (list.len(), extent)
    }

    /// Reserves packed BGRA rows for `rect` of texture `id`; the next frame uploads
    /// them in order. Earlier copies that `rect` overwrites are dropped.
    pub fn commit_reserve(&mut self, id: u32, rect: Area) -> Result<&mut [u8]> {
        let size = rect.width as usize * rect.height as usize * BYTES_PER_PIXEL;
        // An identical pending upload is unsubmitted and fully replaced. Move its
        // buffer to the tail so intervening overlaps still paint in commit order.
        let replaced = self.commits.pending.get_mut(&id).and_then(|list| {
            let index = list.iter().position(|old| {
                old.area.x == rect.x
                    && old.area.y == rect.y
                    && old.area.width == rect.width
                    && old.area.height == rect.height
            })?;
            Some(list.remove(index).staging)
        });
        let free = replaced.or_else(|| self.commits.take(id, size));
        let hit = free.is_some();

        let staging = match free {
            Some(staging) => staging,
            None => {
                let capacity = bucket(size);
                let graphics = self.target.graphics.clone();
                let staging = Staging::new(graphics, capacity, BUFFER_USAGE_TRANSFER_SRC)?;

                // The mapping is handed out as initialized bytes.
                staging.zero();
                staging
            }
        };

        let list = self.commit_insert(id, rect, staging, hit);

        Ok(list.last_mut().unwrap().staging.bytes_mut(size))
    }

    /// Queues `staging` as the copy of `rect` into texture `id`; earlier copies that
    /// `rect` overwrites are dropped.
    pub(super) fn commit_insert(
        &mut self,
        id: u32,
        rect: Area,
        staging: Staging,
        hit: bool,
    ) -> &mut Vec<Pending> {
        let size = rect.width as usize * rect.height as usize * BYTES_PER_PIXEL;
        let commits = &mut self.commits;
        let list = commits.pending.entry(id).or_default();
        let dropped = list
            .extract_if(.., |old| covers(rect, old.area))
            .collect::<Vec<_>>();

        for old in dropped {
            commits.recycle_for(id, old.staging);
        }

        commits.stats.reserved(id, size, hit);
        let list = commits.pending.entry(id).or_default();
        list.push(Pending {
            area: rect,
            staging,
        });

        list
    }

    /// Bytes, rect count and staging pool hit/miss of the commits reserved for texture `id`
    /// since the last call.
    pub fn commit_stats_take(&mut self, id: u32) -> CommitStats {
        self.commits.stats.take(id)
    }

    /// Forgets commits that texture `id` will never upload; their buffers stay
    /// pooled for its next commits.
    pub fn commit_discard(&mut self, id: u32) {
        self.commits.stats.take(id);

        if let Some(list) = self.commits.pending.remove(&id) {
            for pending in list {
                self.commits.recycle_for(id, pending.staging);
            }
        }
    }

    /// Also frees the staging buffer texture `id` keeps for its next commits.
    pub fn commit_release(&mut self, id: u32) {
        self.commit_discard(id);
        self.commits.release(id);
    }

    /// Rebuilds packed BGRA pixels in fresh storage, including unsubmitted commits.
    /// Only private, unpublished pages can be a GPU destination. A failed transfer
    /// must never leave a caller holding memory that the device may still write.
    pub fn read_texture_pixels(&mut self, id: u32, size: usize) -> Result<PixelMemory> {
        let texture = self.read_source(id, size)?;
        self.slot.confirm_completion()?;
        let mut pixels = PixelMemory::for_full_write(size);
        let imported = pixels.pin().and_then(|pin| {
            HostPixels::import(&self.target.graphics, &pin, BUFFER_USAGE_TRANSFER_DST).ok()
        });

        if let Some(host) = imported {
            let width = texture.dimensions.0;
            self.download_texture(texture, Destination::Pages(host))?;
            self.overlay_commits(id, width, &mut pixels);
        } else {
            self.read_texture(id, &mut pixels)?;
        }

        Ok(pixels)
    }

    /// Reads texture `id` as packed BGRA rows into `out`, then overlays the commits
    /// no frame has uploaded yet. Waits for the frame in flight.
    pub fn read_texture(&mut self, id: u32, out: &mut [u8]) -> Result<()> {
        let texture = self.read_source(id, out.len())?;
        let width = texture.dimensions.0;
        self.slot.wait()?;
        let staging = Staging::readback(
            self.target.graphics.clone(),
            out.len(),
            BUFFER_USAGE_TRANSFER_DST,
        )?;
        let staging = Destination::Staging(staging);
        if let Destination::Staging(result) = self.download_texture(texture, staging)? {
            out.copy_from_slice(result.dump_bytes());
        }
        self.overlay_commits(id, width, out);
        Ok(())
    }

    fn read_source(&self, id: u32, len: usize) -> Result<Rc<Texture>> {
        // A discarded upload never submitted the initial transition to GENERAL.
        if self.created.contains(&id) {
            return Err(Error::other("texture has not been submitted"));
        }

        let texture = self
            .textures
            .get(&id)
            .ok_or_else(|| Error::other("unknown texture"))?;
        let (width, height, _) = texture.dimensions;
        let size = width as usize * height as usize * BYTES_PER_PIXEL;

        if texture.pixel_bytes != BYTES_PER_PIXEL || len != size {
            return Err(Error::other("texture readback size mismatch"));
        }

        Ok(texture.clone())
    }

    fn download_texture(
        &mut self,
        texture: Rc<Texture>,
        target: Destination,
    ) -> Result<Destination> {
        let buffer = match &target {
            Destination::Pages(host) => host.buffer,
            Destination::Staging(staging) => staging.buffer,
        };
        self.slot.begin()?;
        let (width, height, _) = texture.dimensions;
        self.record_texture_read(texture.image, buffer, width, height);
        let submission = self.slot.submit();
        if let Err(error) = self.slot.wait() {
            // Keep both ends of the transfer alive even if the canvas is dropped.
            self.slot.unfinished_read = Some(Box::new((texture, target)));
            return Err(error);
        }
        drop(submission?);
        Ok(target)
    }

    fn overlay_commits(&self, id: u32, width: u32, out: &mut [u8]) {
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
    }

    fn record_texture_read(&self, image: Handle, buffer: Handle, width: u32, height: u32) {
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
                buffer,
                1,
                &copy,
            );
        }

        self.record_host_read_barrier();
    }
}

impl Uploads<'_> {
    /// See [`Canvas::commit_stats_take`].
    pub fn commit_stats_take(&mut self, id: u32) -> CommitStats {
        self.canvas.commit_stats_take(id)
    }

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
            canvas.commits.inflight.push((id, pending.staging));
        }

        Ok(any)
    }
}
