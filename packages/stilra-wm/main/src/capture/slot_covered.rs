//! Covered excluded pieces projected into `wm_share_v1` ring slots.
//!
//! Projects desktop-space `Covered` rectangles outward into slot pixels, expands
//! partial damage for frosted pieces to `FROST_BLOCK` boundaries, subtracts covered
//! areas before raw copies/scales so secret pixels never enter shared slot memory,
//! and applies `Mask` fills or `Blur` frost means on the capture worker.

use super::{
    copy::Source,
    damage::FrameDamage,
    overlay::{Covered, FROST_BLOCK, mean},
    scale,
    stream::{Placement, Stream},
    target::Target,
};
use std::io;
use wm_core::{config::ExcludeMode, layout::Rect};

/// A covered excluded piece projected into slot pixels, with its clipped source rect.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct SlotCovered {
    /// Clipped source rectangle inside `placement.source` (bounds frost sampling).
    pub(super) source: Rect,
    /// Outward-rounded projection in slot pixels, clipped to `placement.content` and ring bounds.
    pub(super) slot: Rect,
    pub(super) mode: ExcludeMode,
}

/// Project output-space `covered` rectangles into `stream`'s slot coordinates.
pub(super) fn project(
    stream: &Stream,
    placement: Option<Placement>,
    bounds: Option<Rect>,
    covered: &[Covered],
) -> Vec<SlotCovered> {
    let (Some(placement), Some(bounds)) = (placement, bounds) else {
        return Vec::new();
    };

    if covered.is_empty() {
        return Vec::new();
    }

    covered
        .iter()
        .filter_map(|piece| {
            let source = piece.rect.clip(placement.source);
            if source.is_empty() {
                return None;
            }
            let slot = stream.project(source)?.clip(bounds);
            (!slot.is_empty()).then_some(SlotCovered {
                source,
                slot,
                mode: piece.mode,
            })
        })
        .collect()
}

/// Expand slot damage touching any frosted covered piece to whole `FROST_BLOCK` cells.
pub(super) fn expand_damage(
    damage: &mut FrameDamage,
    content: Rect,
    bounds: Rect,
    covered: &[SlotCovered],
) {
    if covered.is_empty() {
        return;
    }

    let snapshot = *damage;

    for piece in covered
        .iter()
        .filter(|piece| piece.mode == ExcludeMode::Blur)
    {
        for rect in snapshot.rects() {
            let hit = rect.clip(piece.slot);

            if hit.is_empty() {
                continue;
            }

            let dx0 = hit.x - content.x;
            let dy0 = hit.y - content.y;
            let dx1 = hit.x + hit.w - content.x;
            let dy1 = hit.y + hit.h - content.y;
            let gx0 = content.x + dx0.div_euclid(FROST_BLOCK) * FROST_BLOCK;
            let gy0 = content.y + dy0.div_euclid(FROST_BLOCK) * FROST_BLOCK;
            let gx1 = content.x + (dx1 + FROST_BLOCK - 1).div_euclid(FROST_BLOCK) * FROST_BLOCK;
            let gy1 = content.y + (dy1 + FROST_BLOCK - 1).div_euclid(FROST_BLOCK) * FROST_BLOCK;
            let snapped = Rect::new(gx0, gy0, gx1 - gx0, gy1 - gy0)
                .clip(piece.slot)
                .clip(bounds);
            damage.add(snapped);
        }
    }
}

/// Subtract covered slot rectangles from `rects` before raw pixel copies.
pub(super) fn subtract(rects: &[Rect], covered: &[SlotCovered]) -> Vec<Rect> {
    let mut pieces = rects.to_vec();
    let mut next = Vec::with_capacity(pieces.len());

    for cover in covered {
        next.clear();
        for piece in &pieces {
            next.extend_from_slice(piece.subtract(cover.slot).as_slice());
        }
        std::mem::swap(&mut pieces, &mut next);
    }

    pieces
}

/// Fill every damaged part of `picture.covered` with either `picture.mask` or a frosted block mean.
pub(super) fn apply(
    target: &Target,
    damage: &[Rect],
    picture: &super::slot_write::Picture,
    source: &Source<'_>,
) -> io::Result<()> {
    let Some(placement) = picture.placement else {
        return Ok(());
    };

    for piece in &picture.covered {
        for rect in damage {
            let part = rect.clip(piece.slot);

            if part.is_empty() {
                continue;
            }

            match piece.mode {
                ExcludeMode::Mask => scale::fill(target, picture.stride, part, picture.mask)?,
                ExcludeMode::Blur => {
                    frost(&placement, piece, part, target, picture.stride, source)?
                }
            }
        }
    }

    Ok(())
}

/// Frost a covered piece into `part`, sampling only inside `covered.source`.
fn frost(
    placement: &Placement,
    covered: &SlotCovered,
    part: Rect,
    target: &Target,
    stride: usize,
    source: &Source<'_>,
) -> io::Result<()> {
    let content = placement.content;
    let area = placement.source;
    let first_row = content.y + (part.y - content.y).div_euclid(FROST_BLOCK) * FROST_BLOCK;
    let first_column = content.x + (part.x - content.x).div_euclid(FROST_BLOCK) * FROST_BLOCK;
    let cw = i64::from(content.w.max(1));
    let ch = i64::from(content.h.max(1));

    for y in (first_row..part.y + part.h).step_by(FROST_BLOCK as usize) {
        for x in (first_column..part.x + part.w).step_by(FROST_BLOCK as usize) {
            let block = Rect::new(x, y, FROST_BLOCK, FROST_BLOCK).clip(content);
            let left = (i64::from(block.x - content.x) * i64::from(area.w) / cw) as i32;
            let top = (i64::from(block.y - content.y) * i64::from(area.h) / ch) as i32;
            let right = ((i64::from(block.x + block.w - content.x) * i64::from(area.w) + cw - 1)
                / cw) as i32;
            let bottom = ((i64::from(block.y + block.h - content.y) * i64::from(area.h) + ch - 1)
                / ch) as i32;
            let raw = Rect::new(
                area.x + left,
                area.y + top,
                (right - left).max(1),
                (bottom - top).max(1),
            );
            let mut sample = raw.clip(covered.source);

            if sample.is_empty() {
                let cs = covered.source;
                let sx = (area.x + left).clamp(cs.x, cs.x + cs.w - 1);
                let sy = (area.y + top).clamp(cs.y, cs.y + cs.h - 1);
                sample = Rect::new(sx, sy, 1, 1);
            }

            let color = mean(source.frame, source.stride, sample);
            scale::fill(target, stride, block.clip(part), color)?;
        }
    }

    Ok(())
}
