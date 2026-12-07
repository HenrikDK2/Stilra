//! While the frame owns visible pixels, pack the four clipped margins without row padding.
use super::visibility::FrameImage;
use crate::state::PixelStorage;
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

    /// Full-width source rows can be copied into runs above, inside and below the frame.
    pub(crate) fn packed_destinations<'a>(
        self,
        damage: Rect,
        frame: &'a mut [u8],
        output_width: i32,
        shadow: &'a mut [u8],
    ) -> Option<[&'a mut [u8]; 3]> {
        let local = self.local();

        if damage.x != 0
            || local.x != 0
            || damage.w != output_width
            || damage.w != self.buffer.w
            || damage.w != local.w
        {
            return None;
        }

        let stride = damage.w as usize * 4;
        let above = (local.y - damage.y).clamp(0, damage.h);
        let below = (damage.y + damage.h - local.y - local.h).clamp(0, damage.h - above);
        let visible = damage.h - above - below;
        let packed = shadow.len() == self.margin_bytes();

        let omitted = if packed {
            (damage.y - local.y).clamp(0, local.h)
        } else {
            0
        };
        let preserved = if packed { 0 } else { visible as usize * stride };
        let start = (damage.y - omitted) as usize * stride;
        let (prefix, rest) = shadow[start..].split_at_mut(above as usize * stride);
        let suffix = &mut rest[preserved..preserved + below as usize * stride];

        let middle = if visible == 0 {
            &mut [][..]
        } else {
            let start = (self.buffer.y + damage.y + above) as usize * stride;
            &mut frame[start..start + visible as usize * stride]
        };

        Some([prefix, middle, suffix])
    }

    /// Destinations follow source byte order, including both sides of each visible span.
    pub(crate) fn destinations<'a>(
        self,
        damage: Rect,
        frame: &'a mut [u8],
        output_width: i32,
        shadow: &'a mut [u8],
    ) -> impl Iterator<Item = [&'a mut [u8]; 3]> {
        let local = self.local();
        let stride = self.buffer.w as usize * 4;
        let width = damage.w as usize * 4;
        let x = damage.x as usize * 4;
        let y = damage.y as usize;
        let hit = damage.clip(local);
        let visible_bytes = local.w as usize * 4;
        let middle = hit.w as usize * 4;
        let left = local.x as usize * 4;
        let before = left.saturating_sub(x).min(width);
        let after = width - before - middle;

        // A dense shadow reserves space underneath the frame. A compact shadow omits it.
        let packed = shadow.len() == self.margin_bytes();
        let omitted = if packed { visible_bytes } else { 0 };
        let skipped_rows = (damage.y - local.y).clamp(0, local.h) as usize;
        let mut margins = &mut shadow[y * stride - skipped_rows * omitted..];
        let shadow_x = x - x.saturating_sub(left).min(omitted);
        let stored_middle = if packed { 0 } else { middle };

        let output_stride = output_width as usize * 4;

        let output_start = if hit.w > 0 && hit.h > 0 {
            (self.buffer.y + hit.y) as usize * output_stride + (self.buffer.x + hit.x) as usize * 4
        } else {
            0
        };
        let mut output = frame[output_start..].chunks_mut(output_stride);

        (damage.y..damage.y + damage.h).map(move |row| {
            if !(local.y..local.y + local.h).contains(&row) {
                let full_row = margins.split_off_mut(..stride).unwrap();
                return [&mut full_row[x..x + width], &mut [], &mut []];
            }

            let sides = margins.split_off_mut(..stride - omitted).unwrap();
            let (prefix, rest) = sides[shadow_x..].split_at_mut(before);
            let suffix = &mut rest[stored_middle..stored_middle + after];

            let destination = if middle == 0 {
                &mut [][..]
            } else {
                &mut output.next().unwrap()[..middle]
            };
            [prefix, destination, suffix]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_rows<'a>(rows: impl Iterator<Item = [&'a mut [u8]; 3]>) {
        for (index, byte) in rows.flatten().flatten().enumerate() {
            *byte = index as u8;
        }
    }

    #[test]
    fn packed_bands_preserve_the_same_bytes_as_row_scatter() {
        let output = Rect::new(0, 0, 4, 5);

        for y in -6..5 {
            let buffer = Rect::new(0, y, 4, 7);
            let image = FrameImage {
                id: 1,
                buffer,
                visible: buffer.clip(output),
            };

            for shadow_len in [image.margin_bytes(), 4 * 7 * 4] {
                for start in 0..buffer.h {
                    for end in start + 1..=buffer.h {
                        let damage = Rect::new(0, start, 4, end - start);
                        let mut frame = [255; 4 * 5 * 4];
                        let mut shadow = vec![255; shadow_len];
                        let mut reference_frame = frame;
                        let mut reference_shadow = shadow.clone();

                        write_rows(image.destinations(
                            damage,
                            &mut reference_frame,
                            output.w,
                            &mut reference_shadow,
                        ));
                        let bands = image
                            .packed_destinations(damage, &mut frame, output.w, &mut shadow)
                            .unwrap();
                        write_rows(std::iter::once(bands));

                        assert_eq!(frame, reference_frame);
                        assert_eq!(shadow, reference_shadow);
                    }
                }
            }
        }
    }
}
