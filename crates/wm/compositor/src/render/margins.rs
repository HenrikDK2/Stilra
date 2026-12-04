//! While the frame owns visible pixels, pack the four clipped margins without row padding.
use super::visibility::FrameImage;
use crate::{handlers::Buffer, state::PixelStorage};
use std::fs::File;
use wm_core::layout::Rect;

impl FrameImage {
    fn local(self) -> Rect {
        Rect::new(
            self.visible.x - self.buffer.x,
            self.visible.y - self.buffer.y,
            self.visible.w,
            self.visible.h,
        )
    }

    pub(crate) fn margin_bytes(self) -> usize {
        (self.buffer.w as usize * self.buffer.h as usize
            - self.visible.w as usize * self.visible.h as usize)
            * 4
    }

    pub(super) fn expand_margins(self, pixels: &mut PixelStorage) {
        if pixels.len() != self.margin_bytes() {
            return;
        }
        let local = self.local();
        let stride = self.buffer.w as usize * 4;
        let mut dense = PixelStorage::new(stride * self.buffer.h as usize);
        let mut packed = &pixels[..];
        for (y, row) in dense.chunks_exact_mut(stride).enumerate() {
            if (local.y..local.y + local.h).contains(&(y as i32)) {
                let left = local.x as usize * 4;
                let right = (local.x + local.w) as usize * 4;
                row[..left].copy_from_slice(packed.split_off(..left).unwrap());
                row[right..].copy_from_slice(packed.split_off(..stride - right).unwrap());
            } else {
                row.copy_from_slice(packed.split_off(..stride).unwrap());
            }
        }
        *pixels = dense;
    }

    pub(crate) fn import_margins(
        self,
        b: &Buffer,
        file: &File,
        damage: Rect,
        frame: &mut [u8],
        output_width: i32,
        shadow: &mut [u8],
    ) -> bool {
        let local = self.local();
        let stride = self.buffer.w as usize * 4;
        let visible = local.w as usize * 4;
        let width = damage.w as usize * 4;
        let x = damage.x as usize * 4;
        let y = damage.y as usize;
        let skipped = (damage.y - local.y).clamp(0, local.h) as usize;
        let mut margins = &mut shadow[y * stride - skipped * visible..];
        let hit = damage.clip(local);
        let output_stride = output_width as usize * 4;
        let dst = if hit.w > 0 && hit.h > 0 {
            (self.buffer.y + hit.y) as usize * output_stride + (self.buffer.x + hit.x) as usize * 4
        } else {
            0
        };
        let mut output = frame[dst..].chunks_mut(output_stride);
        let left = local.x as usize * 4;
        let before = left.saturating_sub(x).min(width);
        let packed_x = x - x.saturating_sub(left).min(visible);
        let middle = hit.w as usize * 4;
        let rows = (damage.y..damage.y + damage.h).map(|row| {
            if !(local.y..local.y + local.h).contains(&row) {
                let full = margins.split_off_mut(..stride).unwrap();
                return [&mut full[x..x + width], &mut [], &mut []];
            }
            let sides = margins.split_off_mut(..stride - visible).unwrap();
            let (prefix, suffix) = sides[packed_x..packed_x + width - middle].split_at_mut(before);
            let dest = if middle == 0 {
                &mut [][..]
            } else {
                &mut output.next().unwrap()[..middle]
            };
            [prefix, dest, suffix]
        });
        b.map
            .scatter_rows(file, b.offset + y * b.stride + x, b.stride, width, rows)
    }
}
