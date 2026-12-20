//! Client pixels copied at commit time straight into upload staging.
//!
//! A surface that already has a texture keeps no CPU pixel copy. The commit writes its
//! damage into a pooled staging buffer, the next frame records one GPU copy per buffer
//! into the texture, and `read_texture` rebuilds the pixels for the rare reader that
//! needs them.
use super::canvas::{Area, Canvas};
use super::constants::VK_IMAGE_LAYOUT_GENERAL;
use super::host_pixels::HostPixels;
use super::staging::Staging;

mod download;
mod regions;
pub use download::TextureReadTiming;

use super::commit_pool::{BUFFER_USAGE_TRANSFER_SRC, Pending, bucket};
use super::commit_stats::CommitStats;
use super::{Format, Uploads};
use std::io::{Error, ErrorKind, Result};

const BYTES_PER_PIXEL: usize = 4;

fn covers(outer: Area, inner: Area) -> bool {
    let outer_right = i64::from(outer.x) + i64::from(outer.width);
    let inner_right = i64::from(inner.x) + i64::from(inner.width);
    let outer_bottom = i64::from(outer.y) + i64::from(outer.height);
    let inner_bottom = i64::from(inner.y) + i64::from(inner.height);
    outer.x <= inner.x
        && outer.y <= inner.y
        && outer_right >= inner_right
        && outer_bottom >= inner_bottom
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
            let right =
                (i64::from(a.x) + i64::from(a.width)).max(i64::from(b.x) + i64::from(b.width));
            let bottom =
                (i64::from(a.y) + i64::from(a.height)).max(i64::from(b.y) + i64::from(b.height));

            Area {
                x,
                y,
                width: (right - i64::from(x)) as u32,
                height: (bottom - i64::from(y)) as u32,
            }
        });

        (list.len(), extent)
    }

    /// Validates that texture `id` exists and `rect` is a non-empty sub-rectangle inside it,
    /// returning the packed BGRA byte count.
    pub(super) fn commit_rect_bytes(&self, id: u32, rect: Area) -> Result<usize> {
        let texture = self
            .textures
            .get(&id)
            .ok_or_else(|| Error::new(ErrorKind::NotFound, "unknown texture"))?;
        if texture.pixel_bytes != BYTES_PER_PIXEL {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "commit texture format is not 4-byte BGRA",
            ));
        }

        let (tex_w, tex_h, _) = texture.dimensions;
        let x_end = i64::from(rect.x) + i64::from(rect.width);
        let y_end = i64::from(rect.y) + i64::from(rect.height);
        if rect.x < 0
            || rect.y < 0
            || rect.width == 0
            || rect.height == 0
            || x_end > i64::from(tex_w)
            || y_end > i64::from(tex_h)
        {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "commit rect out of texture bounds",
            ));
        }

        (rect.width as usize)
            .checked_mul(rect.height as usize)
            .and_then(|pixels| pixels.checked_mul(BYTES_PER_PIXEL))
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "commit byte size overflow"))
    }

    /// Reserves packed BGRA rows for `rect` of texture `id`; the next frame uploads
    /// them in order. Earlier copies that `rect` overwrites are dropped.
    pub fn commit_reserve(&mut self, id: u32, rect: Area) -> Result<&mut [u8]> {
        let size = self.commit_rect_bytes(id, rect)?;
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
        let list = commits.list(id);
        let dropped = list
            .extract_if(.., |old| covers(rect, old.area))
            .collect::<Vec<_>>();

        for old in dropped {
            commits.recycle_for(id, old.staging);
        }

        commits.stats.reserved(id, size, hit);
        let list = commits.list(id);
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
}

impl Uploads<'_> {
    /// See [`Canvas::commit_stats_take`].
    pub fn commit_stats_take(&mut self, id: u32) -> CommitStats {
        self.canvas.commit_stats_take(id)
    }

    /// Records the copies of commits waiting for texture `id`. Returns whether any.
    pub fn apply_commits(&mut self, id: u32) -> Result<bool> {
        let canvas = &mut self.canvas;
        let Some(mut storage) = canvas.commits.pending.remove(&id) else {
            return Ok(false);
        };

        let texture = canvas
            .textures
            .get(&id)
            .ok_or_else(|| Error::other("unknown texture"))?;
        let any = !storage.is_empty();

        let mut list = storage.drain(..);
        let mut parts = Vec::new();
        let mut copies = Vec::new();
        let mut placed = Vec::new();
        let mut fragmented = false;
        while let Some(pending) = list.next() {
            let area = pending.area;
            let newer = list.as_slice().iter().map(|pending| pending.area);
            let region = regions::visible(area, newer, &mut parts);
            let whole = [regions::copy(area, area)];
            let regions = match region {
                regions::Regions::Whole => &whole,
                regions::Regions::Visible([]) => {
                    canvas.commits.recycle_for(id, pending.staging);
                    continue;
                }
                regions::Regions::Visible(parts) => {
                    copies.clear();
                    copies.extend(parts.iter().map(|&part| regions::copy(area, part)));
                    copies.as_slice()
                }
                regions::Regions::Fragmented => &whole,
            };
            let regions = if texture.windowed() {
                placed.clear();
                placed.extend(regions.iter().filter_map(|&copy| texture.place(copy)));
                placed.as_slice()
            } else {
                regions
            };
            if regions.is_empty() {
                canvas.commits.recycle_for(id, pending.staging);
                continue;
            }

            canvas.before_upload();
            if fragmented {
                canvas.order_upload_writes();
            }
            fragmented |= matches!(region, regions::Regions::Fragmented);

            // SAFETY: disjoint rectangles lie in the texture and fit the buffer, which
            // `inflight` keeps alive until the frame completes.
            unsafe {
                (canvas.target.graphics.functions.upload)(
                    canvas.slot.command,
                    pending.staging.buffer,
                    texture.image(canvas.recording),
                    VK_IMAGE_LAYOUT_GENERAL,
                    regions.len() as u32,
                    regions.as_ptr(),
                )
            };
            canvas.commits.inflight.push((id, pending.staging));
        }

        drop(list);
        canvas.commits.keep_list(storage);
        Ok(any)
    }
}
