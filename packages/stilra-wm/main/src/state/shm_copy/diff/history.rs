//! A generation identifies the texture a worker compared against, even when
//! two commits have identical hashes. Only the owner advances it.
#[cfg(feature = "unit-tests")]
use super::diff;
use super::{Rect, Request, RowDiff, UNKNOWN};
use crate::handlers::Buffer;
use std::sync::Arc;
use stilra_sys::memory::Mapping;

const DIFF_OFF: i8 = -3;
const DIFF_RETRY: i8 = -64;

/// Work remaining after returning unused staging to the GPU.
pub(crate) enum PendingRows {
    Inline,
    Hashed(RowDiff),
    Copied,
}

#[derive(Default)]
pub(crate) struct RowHistory {
    hashes: Arc<Vec<u64>>,
    epoch: u32,
    score: i8,
}

impl RowHistory {
    pub(crate) fn hashes(&self) -> &[u64] {
        &self.hashes
    }

    pub(crate) fn complete(&self) -> bool {
        !self.hashes.is_empty() && !self.hashes.contains(&UNKNOWN)
    }

    /// The client may have switched from video to mostly static content.
    pub(crate) fn retry(&mut self) {
        if !self.enabled() {
            self.score += 1;
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.score > DIFF_OFF
    }

    /// CPU-backed images compare pixels, without the texture's unknown rows.
    pub(crate) fn compared_pixels(&mut self, paid: bool) {
        self.score = match (paid, self.score) {
            (true, score) => (score + 1).min(4),
            (false, score) if score > 1 => score - 1,
            (false, _) => DIFF_RETRY,
        };
    }

    fn mostly_unknown(&self) -> bool {
        self.hashes.iter().filter(|&&hash| hash == UNKNOWN).count() > self.hashes.len() / 2
    }

    /// Without a usable baseline reserve staging for the expected full copy.
    pub(crate) fn proven(&self) -> bool {
        self.score > 0 && !self.hashes.is_empty() && !self.mostly_unknown()
    }

    fn eligible(&self, damage: &[Rect], bounds: Rect) -> bool {
        let bytes = bounds.w.max(0) as usize * bounds.h.max(0) as usize * 4;
        damage == [bounds] && bytes >= super::super::THRESHOLD && self.enabled()
    }

    /// Early-exit abort discards the baseline, so only allow it when a dense
    /// frame would enter `DIFF_RETRY` backoff anyway (`score <= 1`), never while
    /// `score > 1` keeps the baseline for the next commit.
    pub(crate) fn allow_abort(&self) -> bool {
        self.score <= 1 && !self.mostly_unknown()
    }

    pub(in crate::state::shm_copy) fn request(
        &self,
        damage: &[Rect],
        bounds: Rect,
        source: usize,
    ) -> Option<Request> {
        self.eligible(damage, bounds).then(|| Request {
            rect: bounds,
            source,
            previous: Arc::clone(&self.hashes),
            epoch: self.epoch,
            allow_abort: self.allow_abort(),
        })
    }

    fn advance(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    pub(super) fn discard(&mut self) {
        self.hashes = Arc::default();
        self.advance();
    }

    /// Keep unaffected hashes, but invalidate every outstanding comparison.
    pub(crate) fn uploaded(&mut self, damage: &[Rect]) {
        for rect in damage {
            let rows = rect.y.max(0) as usize..(rect.y + rect.h).max(0) as usize;
            if rows.end <= self.hashes.len() && rows.start < rows.end {
                Arc::make_mut(&mut self.hashes)[rows].fill(UNKNOWN);
            }
        }
        self.advance();
    }

    /// A staged copy replaces the damage in full, with or without a baseline.
    pub(crate) fn copied(&mut self, result: Option<RowDiff>) {
        if let Some(diff) = result.filter(|diff| diff.epoch == self.epoch) {
            self.install(diff);
        } else {
            self.discard();
        }
    }

    /// Use the worker's bands or compute them in the same mapping used by
    /// subsequent copies. A late hash-only result requires a full copy and
    /// seeds a fresh table. An unreadable pool never advances the generation.
    pub(crate) fn bands<'a>(
        &mut self,
        pending: PendingRows,
        damage: &[Rect],
        bounds: Rect,
        buffer: &Buffer,
        read: impl FnOnce() -> Option<&'a Mapping>,
    ) -> Result<Option<Vec<Rect>>, ()> {
        let (previous, previous_arc) = match pending {
            PendingRows::Copied => return Ok(None),
            PendingRows::Hashed(diff) if diff.epoch == self.epoch => return Ok(self.install(diff)),
            PendingRows::Hashed(_) => {
                if !self.eligible(damage, bounds) {
                    self.discard();
                    return Ok(None);
                }
                (&[][..], None)
            }
            PendingRows::Inline if self.eligible(damage, bounds) => {
                (self.hashes.as_slice(), Some(&self.hashes))
            }
            PendingRows::Inline => {
                self.uploaded(damage);
                return Ok(None);
            }
        };
        let found = super::diff_with_abort(super::DiffParams {
            map: read().ok_or(())?,
            source: buffer.offset,
            stride: buffer.stride,
            rect: bounds,
            previous,
            previous_arc,
            epoch: self.epoch,
            allow_abort: self.allow_abort(),
        });
        Ok(self.install(found.ok_or(())?))
    }

    fn install(&mut self, diff: RowDiff) -> Option<Vec<Rect>> {
        debug_assert_eq!(diff.epoch, self.epoch);
        if diff.known {
            // A thin update can invalidate most rows. Give a reseeded
            // baseline one more try before the regular dense-copy backoff.
            if diff.bands.is_none() && matches!(self.score, 0 | 1) && self.mostly_unknown() {
                self.score = -1;
            } else {
                self.compared_pixels(diff.bands.is_some());
            }
        }
        self.hashes = diff.hashes;
        self.advance();
        diff.bands
    }

    #[cfg(feature = "unit-tests")]
    pub(crate) fn epoch(&self) -> u32 {
        self.epoch
    }

    #[cfg(feature = "unit-tests")]
    pub(crate) fn seed(&mut self, hashes: impl Into<Arc<Vec<u64>>>) {
        self.hashes = hashes.into();
        self.advance();
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
