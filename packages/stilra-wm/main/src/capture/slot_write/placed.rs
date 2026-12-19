//! Placed content writing, frost blur, and letterbox bar splitting for SDR slot writes.

use super::{BARS, BYTES_PER_PIXEL, Picture};
use crate::capture::{
    copy::{self, Source},
    scale,
    stream::Placement,
    target::Target,
};
use std::io;
use wm_core::layout::Rect;

pub(super) fn write_placed(
    target: &Target,
    rects: &[Rect],
    picture: &Picture,
    source: &Source<'_>,
    stride: usize,
) -> io::Result<()> {
    for rect in rects {
        let (Some(placement), None) = (picture.placement, picture.card) else {
            scale::fill(target, stride, *rect, picture.card.unwrap_or(BARS))?;
            continue;
        };

        for bar in outside(*rect, placement.content) {
            scale::fill(target, stride, bar, BARS)?;
        }

        let inside = rect.clip(placement.content);

        if inside.w <= 0 || inside.h <= 0 {
            continue;
        }

        if picture.blur {
            blur(&placement, inside, target, stride, source)?;
        } else {
            copy_content(&placement, inside, target, picture, source)?;
        }
    }

    Ok(())
}

/// Frost the tree into the destination, sampling source pixels before the cursor.
fn blur(
    placement: &Placement,
    inside: Rect,
    target: &Target,
    stride: usize,
    source: &Source<'_>,
) -> io::Result<()> {
    use crate::capture::overlay::{FROST_BLOCK, mean};

    let content = placement.content;
    let area = placement.source;
    let first_row = content.y + (inside.y - content.y) / FROST_BLOCK * FROST_BLOCK;
    let first_column = content.x + (inside.x - content.x) / FROST_BLOCK * FROST_BLOCK;
    let cw = i64::from(content.w.max(1));
    let ch = i64::from(content.h.max(1));

    for y in (first_row..inside.y + inside.h).step_by(FROST_BLOCK as usize) {
        for x in (first_column..inside.x + inside.w).step_by(FROST_BLOCK as usize) {
            let block = Rect::new(x, y, FROST_BLOCK, FROST_BLOCK).clip(content);
            let left = (i64::from(block.x - content.x) * i64::from(area.w) / cw) as i32;
            let top = (i64::from(block.y - content.y) * i64::from(area.h) / ch) as i32;
            let right = (i64::from(block.x + block.w - content.x) * i64::from(area.w) / cw) as i32;
            let bottom = (i64::from(block.y + block.h - content.y) * i64::from(area.h) / ch) as i32;
            let sample = Rect::new(
                area.x + left,
                area.y + top,
                (right - left).max(1),
                (bottom - top).max(1),
            );
            let color = mean(source.frame, source.stride, sample);
            scale::fill(target, stride, block.clip(inside), color)?;
        }
    }

    Ok(())
}

/// Copy or box-filter the content part `inside` (slot pixels) of a damaged rectangle.
fn copy_content(
    placement: &Placement,
    inside: Rect,
    target: &Target,
    picture: &Picture,
    source: &Source<'_>,
) -> io::Result<()> {
    let area = placement.source;
    let content = placement.content;
    let stride = picture.stride;

    // Content-local rectangle; the frame slice starts at the source origin and the
    // target offset at the content origin, so both sides index from (0, 0).
    let local = Rect::new(
        inside.x - content.x,
        inside.y - content.y,
        inside.w,
        inside.h,
    );
    let frame_start = area.y as usize * source.stride + area.x as usize * BYTES_PER_PIXEL;
    let frame = &source.frame[frame_start..];
    let offset = content.y as usize * stride + content.x as usize * BYTES_PER_PIXEL;

    if (area.w, area.h) == (content.w, content.h) {
        let shifted = Source {
            frame,
            stride: source.stride,
            pool: source.pool,
            lease: source.lease,
        };

        return copy::run(&shifted, &[local], target, offset);
    }

    let scaled = scale::Source {
        frame,
        stride: source.stride,
        pool: source.pool,
    };

    scale::run(&scaled, &picture.scaler, local, target, offset, stride)
}

/// Parts of `rect` outside `content`: up to four bars (above, below, left, right).
fn outside(rect: Rect, content: Rect) -> impl Iterator<Item = Rect> {
    let right = rect.x + rect.w;
    let bottom = rect.y + rect.h;
    let content_right = content.x + content.w;
    let content_bottom = content.y + content.h;
    let middle_top = rect.y.max(content.y);
    let middle_bottom = bottom.min(content_bottom);

    [
        Rect::new(rect.x, rect.y, rect.w, content.y.min(bottom) - rect.y),
        Rect::new(
            rect.x,
            content_bottom.max(rect.y),
            rect.w,
            bottom - content_bottom.max(rect.y),
        ),
        Rect::new(
            rect.x,
            middle_top,
            content.x.min(right) - rect.x,
            middle_bottom - middle_top,
        ),
        Rect::new(
            content_right.max(rect.x),
            middle_top,
            right - content_right.max(rect.x),
            middle_bottom - middle_top,
        ),
    ]
    .into_iter()
    .filter(|bar| bar.w > 0 && bar.h > 0)
}
