use crate::handlers::*;
use std::fs::File;
use std::sync::Arc;
use stilra_sys::memory::Mapping;
use wm_core::layout::Rect;

pub(crate) mod budget;
mod pool;
mod retirement;
pub(crate) mod warm;
pub(crate) use retirement::ShmRetirement;
pub struct Buffer {
    /// Keeps the pool fd and mapping charged to the client while this buffer lives.
    #[expect(
        dead_code,
        reason = "held for its Drop, which releases the client charge"
    )]
    pub(crate) lease: budget::BufferLease,
    pub(crate) file: Arc<File>,
    pub(crate) host_shareable: std::sync::atomic::AtomicBool,
    pub(crate) uses: std::sync::atomic::AtomicUsize,
    pub map: Arc<Mapping>,
    pub offset: usize,
    pub stride: usize,
    pub w: i32,
    pub h: i32,
    pub alpha: bool,
    pub ten_bit: bool,
}

impl Buffer {
    #[expect(
        clippy::too_many_arguments,
        reason = "quality backlog: group related parameters"
    )]
    #[expect(
        clippy::similar_names,
        reason = "quality backlog: distinguish local bindings"
    )]
    pub fn copy_damage(
        &self,
        rect: wm_core::layout::Rect,
        image_width: usize,
        new_image: bool,
        pixels: &mut [u8],
        solid_rows: &mut [Option<[u8; 4]>],
        scratch: &mut [u8],
    ) -> bool {
        let _tag = stilra_sys::heap_profile::Tag::new(stilra_sys::heap_profile::Subsystem::Shm);

        let x = rect.x as usize * 4;
        let y = rect.y as usize;
        let width = rect.w as usize * 4;
        let rows = rect.h as usize;
        let stride = image_width * 4;
        let src = self.offset + y * self.stride + x;
        let dst = y * stride + x;

        if !new_image && !self.alpha && width == stride && self.stride > width {
            return self.map.copy_packed_rows(
                src,
                self.stride,
                width,
                &mut pixels[dst..dst + rows * width],
            );
        }

        if !self.alpha || (!new_image && solid_rows[y..y + rows].iter().all(Option::is_none)) {
            if !self
                .map
                .copy_rows(src, self.stride, &mut pixels[dst..], stride, width, rows)
            {
                return false;
            }

            if self.alpha && width == stride {
                for (row, solid) in pixels[dst..dst + rows * width]
                    .chunks_exact(width)
                    .zip(&mut solid_rows[y..y + rows])
                {
                    *solid = solid_color(row);
                }
            }

            return true;
        }

        let batch = scratch.len() / width;

        for first in (0..rows).step_by(batch) {
            let count = batch.min(rows - first);
            let block = &mut scratch[..count * width];

            if !self.map.copy_rows(
                src + first * self.stride,
                self.stride,
                block,
                width,
                width,
                count,
            ) {
                return false;
            }

            for (i, row) in block.chunks_exact(width).enumerate() {
                let index = y + first + i;
                let solid = &mut solid_rows[index];

                if let Some(color) = solid_color(row)
                    && (width == stride || *solid == Some(color))
                {
                    *solid = Some(color);
                    continue;
                }

                let dest = &mut pixels[index * stride..(index + 1) * stride];

                if let Some(old) = solid.take()
                    && width < stride
                {
                    dest.as_chunks_mut::<4>().0.fill(old);
                }

                dest[x..x + width].copy_from_slice(row);
            }
        }

        true
    }
}

/// Damage rects at least this tall are diffed against the retained pixels.
pub(crate) const DIFF_MIN_ROWS: i32 = 32;
/// Unchanged rows between changed ones that still merge into one damage band.
const DIFF_GAP: usize = 4;

impl Buffer {
    /// Copies the rows of `rect` that differ from `pixels` and returns the changed row
    /// bands. Clients often damage a whole surface for a few changed rows; the bands
    /// carry the damage that actually changed. `pixels` must hold the previous image in
    /// full (`!new_image`, no solid rows in range). None when unreadable.
    pub(crate) fn copy_changed(
        &self,
        rect: Rect,
        image_width: usize,
        pixels: &mut [u8],
        solid_rows: &mut [Option<[u8; 4]>],
        scratch: &mut [u8],
    ) -> Option<Vec<Rect>> {
        let mut bands = Vec::new();
        let (x, y) = (rect.x as usize * 4, rect.y as usize);
        let width = rect.w as usize * 4;
        let stride = image_width * 4;
        let batch = (scratch.len() / width).min(16);
        let rows = rect.h as usize;
        let mut open: Option<(usize, usize)> = None;

        for first in (0..rows).step_by(batch.max(1)) {
            let count = batch.min(rows - first);
            let block = &mut scratch[..count * width];
            let source = self.offset + (y + first) * self.stride + x;

            if !self
                .map
                .copy_rows(source, self.stride, block, width, width, count)
            {
                return None;
            }

            for (i, row) in block.chunks_exact(width).enumerate() {
                let index = y + first + i;
                let dest = &mut pixels[index * stride + x..index * stride + x + width];

                if dest == row {
                    continue;
                }

                dest.copy_from_slice(row);

                if self.alpha && width == stride {
                    solid_rows[index] = solid_color(row);
                }

                open = match open {
                    Some((start, end)) if index <= end + DIFF_GAP => Some((start, index)),
                    Some((start, end)) => {
                        bands.push(band(rect, start, end));
                        Some((index, index))
                    }
                    None => Some((index, index)),
                };
            }
        }

        bands.extend(open.map(|(start, end)| band(rect, start, end)));
        Some(bands)
    }
}

fn band(rect: Rect, start: usize, end: usize) -> Rect {
    Rect::new(rect.x, start as i32, rect.w, (end - start + 1) as i32)
}

impl Buffer {
    pub(crate) fn image_span(&self, image: Rect) -> usize {
        (image.h as usize - 1) * self.stride + image.w as usize * 4
    }

    /// The copied pixels own the image. Keep nearby images in the pool warm.
    pub(crate) fn discard_imported_image(&self, image: Rect) {
        self.map
            .discard_image_pages(self.offset, self.image_span(image));
    }

    pub(crate) fn import(
        &self,
        image: crate::render::visibility::FrameImage,
        damage: Rect,
        frame: &mut [u8],
        output_width: i32,
        shadow: &mut [u8],
    ) -> bool {
        let source = self.offset + damage.y as usize * self.stride + damage.x as usize * 4;

        if self.stride == damage.w as usize * 4
            && let Some(bands) = image.packed_destinations(damage, frame, output_width, shadow)
        {
            return self.map.copy_packed_bands(&self.file, source, bands);
        }

        let rows = image.destinations(damage, frame, output_width, shadow);
        self.map
            .scatter_rows(&self.file, source, self.stride, damage.w as usize * 4, rows)
    }
}

fn solid_color(row: &[u8]) -> Option<[u8; 4]> {
    (row[4..] == row[..row.len() - 4]).then(|| *row.first_chunk::<4>().unwrap())
}

impl Dispatch<wl_buffer::WlBuffer, Buffer> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &wl_buffer::WlBuffer,
        _: wl_buffer::Request,
        _: &Buffer,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        resource: &wl_buffer::WlBuffer,
        buffer: &Buffer,
    ) {
        state.forget_shm_import(&resource.id());
        state.shm_retirement.stage(buffer);
    }
}
