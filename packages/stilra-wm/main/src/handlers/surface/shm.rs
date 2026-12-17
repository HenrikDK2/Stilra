use crate::handlers::*;
use std::sync::Arc;
use std::{borrow::Cow, fs::File, io};
use stilra_sys::memory::Mapping;
use wm_core::layout::Rect;

pub(crate) mod budget;
#[cfg(feature = "unit-tests")]
mod changed;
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
    pub(crate) uses: std::sync::atomic::AtomicUsize,
    pub map: Arc<Mapping>,
    pub offset: usize,
    pub stride: usize,
    pub w: i32,
    pub h: i32,
    pub alpha: bool,
    pub ten_bit: bool,
}

/// The retained image a damaged rectangle is copied into.
pub struct Image<'a> {
    pub width: usize,
    pub pixels: &'a mut [u8],
    pub solid_rows: &'a mut [Option<[u8; 4]>],
}

impl Buffer {
    pub(crate) fn image_span(&self, image: Rect) -> usize {
        (image.h as usize - 1) * self.stride + image.w as usize * 4
    }

    /// One view for a new read attempt. A prior fault leaves the old view poisoned
    /// for concurrent readers; only later attempts open the regrown pool again.
    pub(crate) fn read_mapping(&self) -> io::Result<Cow<'_, Arc<Mapping>>> {
        Ok(match self.map.recovery_mapping(&*self.file)? {
            Some(map) => Cow::Owned(Arc::new(map)),
            None => Cow::Borrowed(&self.map),
        })
    }

    /// Copies from the view selected once for this import, without reopening it
    /// between damaged rectangles or scratch batches.
    pub fn copy_damage(
        &self,
        map: &Mapping,
        rect: wm_core::layout::Rect,
        new_image: bool,
        image: Image<'_>,
        scratch: &mut [u8],
    ) -> bool {
        let Image {
            width: image_width,
            pixels,
            solid_rows,
        } = image;
        let _tag = stilra_sys_profiling::heap_profile::Tag::new(
            stilra_sys_profiling::heap_profile::Subsystem::Shm,
        );

        let x = rect.x as usize * 4;
        let y = rect.y as usize;
        let width = rect.w as usize * 4;
        let rows = rect.h as usize;
        let stride = image_width * 4;
        let src = self.offset + y * self.stride + x;
        let dst = y * stride + x;

        let _rows = crate::profile::pixels::Rows::begin(map, width, self.stride, rows, 5);
        let track_solid = self.alpha && !solid_rows.is_empty();

        if !new_image && !track_solid && width == stride && self.stride > width {
            return map.copy_packed_rows(
                src,
                self.stride,
                width,
                &mut pixels[dst..dst + rows * width],
            );
        }

        if !track_solid || (!new_image && solid_rows[y..y + rows].iter().all(Option::is_none)) {
            if !map.copy_rows(src, self.stride, &mut pixels[dst..], stride, width, rows) {
                return false;
            }

            if track_solid && width == stride {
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

            if !map.copy_rows(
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

                let target = &mut pixels[index * stride..(index + 1) * stride];

                if let Some(old) = solid.take()
                    && width < stride
                {
                    target.as_chunks_mut::<4>().0.fill(old);
                }

                target[x..x + width].copy_from_slice(row);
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
    /// full (`!new_image`, no solid rows in range). `map` is this import's selected
    /// view. None when unreadable; a fault never opens another view in this copy.
    pub(crate) fn copy_changed(
        &self,
        map: &Mapping,
        rect: Rect,
        (image_width, pixels): (usize, &mut [u8]),
        solid_rows: &mut [Option<[u8; 4]>],
        scratch: &mut [u8],
    ) -> Option<Vec<Rect>> {
        let mut bands = Vec::new();
        let (x, y) = (rect.x as usize * 4, rect.y as usize);
        let width = rect.w as usize * 4;
        let stride = image_width * 4;
        let batch = (scratch.len() / width).min(16);
        let rows = rect.h as usize;
        let mut sample = crate::profile::pixels::Rows::begin(map, width, self.stride, rows, 6);
        let mut changed = 0;
        let mut open: Option<(usize, usize)> = None;

        let mut compare = |index: usize, row: &[u8]| {
            let dest = &mut pixels[index * stride + x..index * stride + x + width];
            if dest == row {
                return;
            }

            changed += 1;
            dest.copy_from_slice(row);

            // The client can write again. Derive metadata only from our copy.
            if self.alpha && !solid_rows.is_empty() && width == stride {
                solid_rows[index] = solid_color(dest);
            }

            open = match open {
                Some((start, end)) if index <= end + DIFF_GAP => Some((start, index)),
                Some((start, end)) => {
                    bands.push(band(rect, start, end));
                    Some((index, index))
                }
                None => Some((index, index)),
            };
        };

        // Compare packed rows in place. Only an unavailable fault guard may
        // fall back to the scratch copy. Never retry a failed mapping read.
        let source = self.offset + y * self.stride + x;
        if width == self.stride
            && let Ok(success) = map.try_read_image(source, width, width, rows, |bytes| {
                for (i, row) in bytes.chunks_exact(width).enumerate() {
                    compare(y + i, row);
                }
            })
        {
            if !success {
                return None;
            }
        } else {
            for first in (0..rows).step_by(batch.max(1)) {
                let count = batch.min(rows - first);
                let block = &mut scratch[..count * width];

                if !map.copy_rows(
                    source + first * self.stride,
                    self.stride,
                    block,
                    width,
                    width,
                    count,
                ) {
                    return None;
                }

                for (i, row) in block.chunks_exact(width).enumerate() {
                    compare(y + first + i, row);
                }
            }
        }

        bands.extend(open.map(|(start, end)| band(rect, start, end)));
        if let Some(sample) = &mut sample {
            sample.changed(changed);
        }
        Some(bands)
    }
}

fn band(rect: Rect, start: usize, end: usize) -> Rect {
    Rect::new(rect.x, start as i32, rect.w, (end - start + 1) as i32)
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

#[cfg(feature = "unit-tests")]
impl Buffer {
    pub(crate) fn test_shm(client: &Client, w: i32, h: i32) -> Self {
        let stride = w as usize * 4;
        let size = stride * h as usize;
        let file = Arc::new(stilra_sys::memory::anonymous_file().unwrap());
        file.set_len(size as u64).unwrap();
        let pool = budget::BUDGET.pool(&client.id(), 1).unwrap();

        Self {
            lease: pool.map(size).unwrap().buffer().unwrap(),
            map: Arc::new(Mapping::new(&file, size).unwrap()),
            file,
            offset: 0,
            stride,
            w,
            h,
            uses: Default::default(),
            alpha: false,
            ten_bit: false,
        }
    }
}
