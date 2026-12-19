//! Pixels of one share ring slot write: content, letterbox bars or the state card.
//!
//! Runs on the capture worker; everything it reads is owned or leased.

use super::{
    copy::{self, Source},
    damage::FrameDamage,
    scale,
    slot_covered::{self, SlotCovered},
    stream::Placement,
    target::Target,
};

use crate::handlers::share::protocol::wm_share_session_v1::State as Shown;

use std::{
    io,
    os::fd::{AsFd, OwnedFd},
    sync::Arc,
};

use stilra_sys_dmabuf::dmabuf;
use wm_core::layout::Rect;

const BYTES_PER_PIXEL: usize = 4;

/// Letterbox bars around fitted content.
const BARS: [u8; 4] = [0, 0, 0, 0xFF];

/// Placeholder cards until the designed cards land; BGRx.
const PAUSED_CARD: [u8; 4] = [0x40, 0x40, 0x40, 0xFF];
const PRIVATE_CARD: [u8; 4] = [0x20, 0x20, 0x20, 0xFF];
const CLOSED_CARD: [u8; 4] = [0x10, 0x10, 0x10, 0xFF];

/// What a slot shows, captured from the stream when the write starts.
pub(super) struct Picture {
    pub(super) placement: Option<Placement>,
    pub(super) bounds: Rect,
    /// Card color instead of content; `None` while live.
    pub(super) card: Option<[u8; 4]>,
    /// Solid fill color for `ExcludeMode::Mask` covered pieces (BGRx).
    pub(super) mask: [u8; 4],
    pub(super) blur: bool,
    /// Covered excluded pieces projected into slot coordinates, bottom to top.
    pub(super) covered: Vec<SlotCovered>,
    pub(super) scaler: Arc<scale::Scaler>,
    /// Row pitch of the slot.
    pub(super) stride: usize,
    /// The embedded pointer sprite, drawn over the written pixels.
    pub(super) cursor: Option<super::cursor::Draw>,
}

impl Picture {
    #[expect(
        clippy::too_many_arguments,
        reason = "captures the stream snapshot needed for one slot write"
    )]
    pub(super) fn build(
        stream: &super::stream::Stream,
        bounds: Rect,
        stride: usize,
        locked: bool,
        mask: [u8; 4],
        exclusion: Option<wm_core::config::ExcludeMode>,
        covered: &[super::overlay::Covered],
        cursor: Option<super::cursor::Draw>,
    ) -> Self {
        let card = if locked {
            Some([0, 0, 0, 255])
        } else {
            card(stream.shown)
                .or_else(|| (exclusion == Some(wm_core::config::ExcludeMode::Mask)).then_some(mask))
        };
        let blur = exclusion == Some(wm_core::config::ExcludeMode::Blur);
        let covered = if card.is_none() && !blur {
            slot_covered::project(stream, stream.placement, Some(bounds), covered)
        } else {
            Vec::new()
        };

        Self {
            placement: stream.placement,
            bounds,
            card,
            mask,
            blur,
            covered,
            scaler: stream.scaler.clone(),
            stride,
            cursor,
        }
    }

    /// Only unscaled copies with bounded row overhead fit the compositor's budget.
    pub(super) fn reserve_inline(&self, damage: &FrameDamage, budget: &mut usize) -> bool {
        const ROW_COST: usize = 32;

        if self.card.is_some() || self.blur || !self.covered.is_empty() || self.cursor.is_some() {
            return false;
        }

        let Some(placement) = self.placement else {
            return false;
        };

        if (placement.source.w, placement.source.h) != (placement.content.w, placement.content.h) {
            return false;
        }

        let bytes = damage
            .rects()
            .iter()
            .map(|rect| (rect.w as usize * BYTES_PER_PIXEL + ROW_COST) * rect.h as usize)
            .sum::<usize>();

        let Some(remaining) = budget.checked_sub(bytes) else {
            return false;
        };

        *budget = remaining;

        true
    }
}

/// The card a stream state shows instead of content.
pub(super) fn card(shown: Shown) -> Option<[u8; 4]> {
    match shown {
        Shown::Live => None,
        Shown::Paused => Some(PAUSED_CARD),
        Shown::Private => Some(PRIVATE_CARD),
        _ => Some(CLOSED_CARD),
    }
}

/// Write into a slot after its busy check, bracketing dma-buf access.
pub(super) fn write_sdr(
    target: &Target,
    damage: &FrameDamage,
    picture: &Picture,
    source: &Source<'_>,
    fd: Option<&OwnedFd>,
) -> io::Result<()> {
    let Some(fd) = fd else {
        return write(target, damage, picture, source);
    };

    dmabuf::sync_start(fd.as_fd(), dmabuf::Access::Write)?;
    let written = write(target, damage, picture, source);
    let ended = dmabuf::sync_end(fd.as_fd(), dmabuf::Access::Write);

    written.and(ended)
}

/// Write every damaged rectangle (slot pixels) of `target` from the frame `source`.
fn write(
    target: &Target,
    damage: &FrameDamage,
    picture: &Picture,
    source: &Source<'_>,
) -> io::Result<()> {
    let stride = picture.stride;
    let redact_covered = picture.card.is_none() && !picture.blur && !picture.covered.is_empty();

    let direct = picture.card.is_none()
        && !picture.blur
        && picture.placement.is_some_and(|placement| {
            placement.content == picture.bounds && placement.source == picture.bounds
        });

    if redact_covered {
        // Subtract covered pieces before raw copying/scaling so unredacted secret
        // pixels never touch the shared slot buffer, even transiently.
        let uncovered = slot_covered::subtract(damage.rects(), &picture.covered);
        if direct {
            if !uncovered.is_empty() {
                copy::run(source, &uncovered, target, 0)?;
            }
        } else {
            write_placed(target, &uncovered, picture, source, stride)?;
        }

        slot_covered::apply(target, damage.rects(), picture, source)?;
    } else if direct {
        copy::run(source, damage.rects(), target, 0)?;
    } else {
        write_placed(target, damage.rects(), picture, source, stride)?;
    }

    match &picture.cursor {
        Some(draw) => super::stream_cursor::draw_in_slot(target, damage, draw),
        None => Ok(()),
    }
}

fn write_placed(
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
    use super::overlay::{FROST_BLOCK, mean};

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
