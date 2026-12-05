//! Pixels of one share ring slot write: content, letterbox bars or the state card.
//!
//! Runs on the capture worker; everything it reads is owned or leased.

use super::{
    copy::{self, Source},
    damage::FrameDamage,
    scale,
    stream::Placement,
    target::Target,
};

use crate::handlers::share::protocol::wm_share_session_v1::State as Shown;

use std::{
    io,
    os::fd::{AsFd, OwnedFd},
    sync::Arc,
};

use stilra_sys::dmabuf;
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
    /// Card color instead of content; `None` while live.
    pub(super) card: Option<[u8; 4]>,
    pub(super) scaler: Arc<scale::Scaler>,
    /// Row pitch of the slot.
    pub(super) stride: usize,
    /// The embedded pointer sprite, drawn over the written pixels.
    pub(super) cursor: Option<super::cursor::Draw>,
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

    for rect in damage.rects() {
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

        copy_content(&placement, inside, target, picture, source)?;
    }

    match &picture.cursor {
        Some(draw) => super::stream_cursor::draw_in_slot(target, damage, draw),
        None => Ok(()),
    }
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
