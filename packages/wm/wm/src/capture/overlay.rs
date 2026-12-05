//! What a capture copy draws over the composed pixels for excluded content:
//! the underlay restored under hidden content, then masks and frost over
//! covered pieces (`exclude.rs` builds the layout).

use super::{damage::FrameDamage, exclude::Layout, target::Target};

use std::io;
use wm_core::{config::ExcludeMode, layout::Rect};

/// Mask fill, little-endian B, G, R, X: the desktop background.
const MASK: [u8; 4] = [30, 24, 21, 255];

/// Pixels per mask write.
const MASK_RUN: usize = 256;

static MASK_ROW: [u8; MASK_RUN * 4] = mask_row();

/// Side of the square blocks frost averages, on a grid fixed to the output.
const FROST_BLOCK: i32 = 16;

const fn mask_row() -> [u8; MASK_RUN * 4] {
    let mut row = [0; MASK_RUN * 4];
    let mut index = 0;

    while index < row.len() {
        row[index] = MASK[index % 4];
        index += 1;
    }

    row
}

/// What one capture copy draws over the composed pixels.
pub(crate) struct Overlay<'a> {
    pub(crate) layout: &'a Layout,
    /// Saved pixels under hidden content, laid out like `frame`.
    pub(crate) underlay: &'a [u8],
    pub(crate) frame: &'a [u8],
    pub(crate) stride: usize,
}

impl Overlay<'_> {
    /// Damage whole frosted pieces the damage touches, so frost redoes their blocks.
    ///
    /// Masks are a fill, the same pixels under any damage split.
    pub(crate) fn expand(&self, damage: &mut FrameDamage) {
        let frosted = self
            .layout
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
    pub(crate) fn apply(&self, target: &Target, damage: &[Rect]) -> io::Result<()> {
        for piece in &self.layout.restored {
            for rect in damage {
                let part = piece.rect.clip(*rect);

                if !part.is_empty() {
                    target.write_rows(self.underlay, self.stride, part, 0..part.h as usize, 0)?;
                }
            }
        }

        for covered in &self.layout.covered {
            for rect in damage {
                let part = covered.rect.clip(*rect);

                if part.is_empty() {
                    continue;
                }

                match covered.mode {
                    ExcludeMode::Mask => fill(target, part, &MASK_ROW)?,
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
                let color = self.mean(block.clip(piece));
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

    fn mean(&self, block: Rect) -> [u8; 4] {
        let mut sums = [0_u32; 3];

        for y in block.y..block.y + block.h {
            let start = y as usize * self.stride + block.x as usize * 4;
            let row = &self.frame[start..start + block.w as usize * 4];

            for pixel in row.as_chunks::<4>().0 {
                for channel in 0..3 {
                    sums[channel] += u32::from(pixel[channel]);
                }
            }
        }

        let count = (block.w * block.h).max(1) as u32;

        [
            (sums[0] / count) as u8,
            (sums[1] / count) as u8,
            (sums[2] / count) as u8,
            255,
        ]
    }
}

pub(super) fn black(target: &Target, damage: &[Rect]) -> io::Result<()> {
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
