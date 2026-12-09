use crate::handlers::*;
use std::fs::File;
use std::sync::Arc;
use stilra_sys::memory::Mapping;
use wm_core::layout::Rect;

pub(crate) mod budget;
mod pool;
mod retirement;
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
        _: &wl_buffer::WlBuffer,
        buffer: &Buffer,
    ) {
        state.shm_retirement.stage(buffer);
    }
}
