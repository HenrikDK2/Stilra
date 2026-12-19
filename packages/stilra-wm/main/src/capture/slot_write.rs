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
        Some(draw) => super::stream_cursor::draw_in_slot(target, picture.bounds, damage, draw),
        None => Ok(()),
    }
}

mod placed;
use placed::write_placed;
