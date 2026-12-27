//! Pixels of one share ring slot write: content, letterbox bars or the state card.
//!
//! Runs on the capture worker; everything it reads is owned or leased.

pub mod covered;
mod placed;
mod pq;

use crate::{
    copy::{self, Source},
    cursor::Draw,
    damage::FrameDamage,
    placement::Placement,
    scale, stream_cursor,
    target::Target,
};
use covered::SlotCovered;
use placed::write_placed;

use stilra_protocols::server::share::wm_share_session_v1::State as Shown;

use std::{
    io,
    os::fd::{AsFd, OwnedFd},
    sync::Arc,
};

use stilra_sys::memory::PixelLease;
use stilra_sys_dmabuf::dmabuf;
use wm_core_api::layout::Rect;

const BYTES_PER_PIXEL: usize = 4;

/// Letterbox bars around fitted content.
const BARS: [u8; 4] = [0, 0, 0, 0xFF];

/// Placeholder cards until the designed cards land; BGRx.
const PAUSED_CARD: [u8; 4] = [0x40, 0x40, 0x40, 0xFF];
const PRIVATE_CARD: [u8; 4] = [0x20, 0x20, 0x20, 0xFF];
const CLOSED_CARD: [u8; 4] = [0x10, 0x10, 0x10, 0xFF];

/// What a slot shows, captured from the stream when the write starts.
pub struct Picture {
    pub placement: Option<Placement>,
    pub bounds: Rect,
    /// Card color instead of content; `None` while live.
    pub card: Option<[u8; 4]>,
    /// Solid fill color for `ExcludeMode::Mask` covered pieces (BGRx).
    pub mask: [u8; 4],
    pub blur: bool,
    /// Covered excluded pieces projected into slot coordinates, bottom to top.
    pub covered: Vec<SlotCovered>,
    pub scaler: Arc<scale::Scaler>,
    /// Row pitch of the slot.
    pub stride: usize,
    /// The embedded pointer sprite, drawn over the written pixels.
    pub cursor: Option<Draw>,
}

impl Picture {
    /// Only unscaled copies with bounded row overhead fit the compositor's budget.
    pub fn reserve_inline(&self, damage: &FrameDamage, budget: &mut usize) -> bool {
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

/// Owned source and destination for a portal slot write on the capture worker.
pub struct StreamWrite {
    /// The composed SDR frame; `None` writes `pq`.
    pub lease: Option<PixelLease>,
    /// The composed PQ frame; `None` without a lease writes black.
    pub pq: Option<Arc<Vec<u32>>>,
    pub target: Arc<Target>,
    pub damage: FrameDamage,
    pub picture: Picture,
    pub dmabuf: Option<Arc<OwnedFd>>,
    /// Row pitch and byte offset of the source in the frame.
    pub stride: usize,
    pub offset: usize,
    /// Runs to the end although the frame is reclaimed.
    pub protected: bool,
    /// Measure the write for the trace.
    pub trace: bool,
}

impl StreamWrite {
    /// Writes the slot; `Interrupted` means that the frame was reclaimed first.
    pub fn run(self) -> io::Result<()> {
        let Some(lease) = self.lease else {
            let frame = self.pq.as_deref().map(Vec::as_slice);
            return pq::write(
                &self.target,
                &self.damage,
                &self.picture,
                frame,
                self.stride / BYTES_PER_PIXEL,
            );
        };

        let source = Source {
            frame: &lease.bytes()[self.offset..],
            stride: self.stride,
            pool: None,
            lease: (!self.protected).then_some(&lease),
        };

        write_sdr(
            &self.target,
            &self.damage,
            &self.picture,
            &source,
            self.dmabuf.as_deref(),
        )
    }
}

/// The card a stream state shows instead of content.
pub fn card(shown: Shown) -> Option<[u8; 4]> {
    match shown {
        Shown::Live => None,
        Shown::Paused => Some(PAUSED_CARD),
        Shown::Private => Some(PRIVATE_CARD),
        _ => Some(CLOSED_CARD),
    }
}

/// Write into a slot after its busy check, bracketing dma-buf access.
pub fn write_sdr(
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
        let uncovered = covered::subtract(damage.rects(), &picture.covered);
        if direct {
            if !uncovered.is_empty() {
                copy::run(source, &uncovered, target, 0)?;
            }
        } else {
            write_placed(target, &uncovered, picture, source, stride)?;
        }

        covered::apply(target, damage.rects(), picture, source)?;
    } else if direct {
        copy::run(source, damage.rects(), target, 0)?;
    } else {
        write_placed(target, damage.rects(), picture, source, stride)?;
    }

    match &picture.cursor {
        Some(draw) => stream_cursor::draw_in_slot(target, picture.bounds, damage, draw),
        None => Ok(()),
    }
}
