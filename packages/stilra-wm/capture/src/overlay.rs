//! What a capture copy draws instead of the composed pixels for excluded content:
//! the underlay restored under hidden content, then masks and frost over
//! covered pieces (the compositor builds the layout). The raw copy skips them all.

use crate::{damage::FrameDamage, target::Target};

use std::io;
use wm_core_api::layout::Rect;
use wm_settings::config::ExcludeMode;

/// Pixels per mask write.
const MASK_RUN: usize = 256;

/// Side of the square blocks frost averages, on a grid fixed to the output.
pub const FROST_BLOCK: i32 = 16;

fn mask_row(color: [u8; 4]) -> [u8; MASK_RUN * 4] {
    let mut row = [0; MASK_RUN * 4];
    let mut index = 0;

    while index < row.len() {
        row[index] = color[index % 4];
        index += 1;
    }

    row
}

/// A rectangle owned by one piece of hidden content.
#[derive(Clone, Copy, PartialEq)]
pub struct Piece {
    pub id: u32,
    pub rect: Rect,
}

/// A visible piece of covered excluded content.
#[derive(Clone, Copy, PartialEq)]
pub struct Covered {
    pub rect: Rect,
    pub mode: ExcludeMode,
}

/// What one capture copy draws over the composed pixels.
pub struct Overlay<'a> {
    pub mask: [u8; 4],
    /// Rectangles restored from the underlay, bottom to top.
    pub restored: &'a [Piece],
    /// Visible pieces of covered excluded content, bottom to top.
    pub covered: &'a [Covered],
    /// Saved pixels under hidden content, laid out like `frame`.
    pub underlay: &'a [u8],
    pub frame: &'a [u8],
    pub stride: usize,
}

impl Overlay<'_> {
    /// The parts of `damage` outside every restored and covered piece: the only
    /// pixels a raw copy may write. Hidden or covered content never reaches the
    /// buffer, not even until [`Self::apply`] replaces it, since the client maps
    /// the buffer shared and reads it whenever it likes.
    pub fn uncovered(&self, damage: &[Rect]) -> Vec<Rect> {
        let mut pieces = damage.to_vec();
        let mut next = Vec::with_capacity(pieces.len());
        let cuts = self.restored.iter().map(|piece| piece.rect);
        let cuts = cuts.chain(self.covered.iter().map(|covered| covered.rect));

        for cut in cuts {
            next.clear();

            for piece in &pieces {
                next.extend_from_slice(piece.subtract(cut).as_slice());
            }

            std::mem::swap(&mut pieces, &mut next);
        }

        pieces
    }

    /// Damage whole frosted pieces the damage touches, so frost redoes their blocks.
    ///
    /// Masks are a fill, the same pixels under any damage split.
    pub fn expand(&self, damage: &mut FrameDamage) {
        let frosted = self
            .covered
            .iter()
            .filter(|covered| covered.mode == ExcludeMode::Blur);

        for covered in frosted {
            let touched = damage
                .rects()
                .iter()
                .any(|rect| !rect.clip(covered.rect).is_empty());

            if touched {
                damage.add(covered.rect);
            }
        }
    }

    /// Restore hidden content's underlay, then mask or frost covered pieces, within `damage`.
    pub fn apply(&self, target: &Target, damage: &[Rect]) -> io::Result<()> {
        let zero = [0u8; MASK_RUN * 4];

        for piece in self.restored {
            for rect in damage {
                let part = piece.rect.clip(*rect);

                if !part.is_empty() {
                    if self.underlay.is_empty() {
                        fill(target, part, &zero)?;
                    } else {
                        target.write_rows(
                            self.underlay,
                            self.stride,
                            part,
                            0..part.h as usize,
                            0,
                        )?;
                    }
                }
            }
        }

        let mut mask = None;

        for covered in self.covered {
            for rect in damage {
                let part = covered.rect.clip(*rect);

                if part.is_empty() {
                    continue;
                }

                match covered.mode {
                    ExcludeMode::Mask => fill(
                        target,
                        part,
                        mask.get_or_insert_with(|| mask_row(self.mask)),
                    )?,
                    ExcludeMode::Blur => self.frost(target, covered.rect, part)?,
                }
            }
        }

        Ok(())
    }

    /// Fill each block of `part` with the mean of the block within `piece`.
    ///
    /// Blocks sit on a grid fixed to the output and are clipped to the whole
    /// piece, so any damage split yields the same pixels.
    fn frost(&self, target: &Target, piece: Rect, part: Rect) -> io::Result<()> {
        let first_row = part.y - part.y.rem_euclid(FROST_BLOCK);
        let first_column = part.x - part.x.rem_euclid(FROST_BLOCK);

        for block_y in (first_row..part.y + part.h).step_by(FROST_BLOCK as usize) {
            for block_x in (first_column..part.x + part.w).step_by(FROST_BLOCK as usize) {
                let block = Rect::new(block_x, block_y, FROST_BLOCK, FROST_BLOCK);
                let color = mean(self.frame, self.stride, block.clip(piece));
                let fill = block.clip(part);
                let mut row = [0; FROST_BLOCK as usize * 4];

                for pixel in row.as_chunks_mut::<4>().0.iter_mut().take(fill.w as usize) {
                    *pixel = color;
                }

                for y in fill.y..fill.y + fill.h {
                    target.write_span(fill.x, y, &row[..fill.w as usize * 4])?;
                }
            }
        }

        Ok(())
    }
}

pub fn mean(frame: &[u8], stride: usize, block: Rect) -> [u8; 4] {
    let mut sums = [0_u64; 3];

    for y in block.y..block.y + block.h {
        let start = y as usize * stride + block.x as usize * 4;
        let row = &frame[start..start + block.w as usize * 4];

        for pixel in row.as_chunks::<4>().0 {
            for channel in 0..3 {
                sums[channel] += u64::from(pixel[channel]);
            }
        }
    }

    let count = (i64::from(block.w) * i64::from(block.h)).max(1) as u64;

    [
        (sums[0] / count) as u8,
        (sums[1] / count) as u8,
        (sums[2] / count) as u8,
        255,
    ]
}

pub fn black(target: &Target, damage: &[Rect]) -> io::Result<()> {
    static BLACK_ROW: [u8; MASK_RUN * 4] = [0; MASK_RUN * 4];

    damage
        .iter()
        .try_for_each(|rect| fill(target, *rect, &BLACK_ROW))
}

fn fill(target: &Target, part: Rect, row: &[u8; MASK_RUN * 4]) -> io::Result<()> {
    for y in part.y..part.y + part.h {
        let mut x = part.x;

        while x < part.x + part.w {
            let run = (part.x + part.w - x).min(MASK_RUN as i32);
            target.write_span(x, y, &row[..run as usize * 4])?;
            x += run;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::mean;
    use wm_core_api::layout::Rect;

    #[test]
    fn mean_widens_accumulators_past_u32_overflow() {
        // 4100 * 4120 = 16_892_000 pixels; 255 * 16_892_000 = 4_307_460_000 > u32::MAX.
        // stride = 0 reuses one 4100-pixel white row across 4120 rows in 16 KiB of RAM.
        let row = [0xFFu8; 4100 * 4];
        let got = mean(&row, 0, Rect::new(0, 0, 4100, 4120));
        assert_eq!(got, [0xFF, 0xFF, 0xFF, 0xFF]);
    }
}
