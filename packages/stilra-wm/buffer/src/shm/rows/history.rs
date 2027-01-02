//! A generation identifies the texture a worker compared against, even when
//! two commits have identical hashes. Only the owner advances it.
#[cfg(test)]
use super::diff;
use super::{Rect, Request, RowDiff, UNKNOWN};
use crate::shm::{Buffer, copies::THRESHOLD};
use std::{cell::Cell, sync::Arc};
use stilra_sys::memory::Mapping;
use wm_core_api::spare::Spare;

const DIFF_OFF: i8 = -3;
const DIFF_RETRY: i8 = -64;

/// The client's pool could not be read, or stopped being readable while it was hashed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable;

/// Work remaining after returning unused staging to the GPU.
pub enum PendingRows {
    Inline,
    Hashed(RowDiff),
    Copied,
}

#[derive(Default)]
pub struct RowHistory {
    hashes: Arc<Vec<u64>>,
    epoch: u32,
    score: i8,
    /// A `Cell` so `request` can lend it through the shared borrow commits hold.
    spare: Cell<Spare>,
}

impl RowHistory {
    pub fn hashes(&self) -> &[u64] {
        &self.hashes
    }

    pub fn shared_hashes(&self) -> Arc<Vec<u64>> {
        Arc::clone(&self.hashes)
    }

    /// The client may have switched from video to mostly static content.
    pub fn retry(&mut self) {
        if !self.enabled() {
            self.score += 1;
        }
    }

    pub fn enabled(&self) -> bool {
        self.score > DIFF_OFF
    }

    /// CPU-backed images compare pixels, without the texture's unknown rows.
    pub fn compared_pixels(&mut self, paid: bool) {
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
    pub fn proven(&self) -> bool {
        self.score > 0 && !self.hashes.is_empty() && !self.mostly_unknown()
    }

    fn eligible(&self, damage: &[Rect], bounds: Rect) -> bool {
        let bytes = bounds.w.max(0) as usize * bounds.h.max(0) as usize * 4;
        damage == [bounds] && bytes >= THRESHOLD && self.enabled()
    }

    /// Early-exit abort discards the baseline, so only allow it when a dense
    /// frame would enter `DIFF_RETRY` backoff anyway (`score <= 1`), never while
    /// `score > 1` keeps the baseline for the next commit.
    pub fn allow_abort(&self) -> bool {
        self.score <= 1 && !self.mostly_unknown()
    }

    pub(in crate::shm) fn request(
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
            spare: self.spare.take(),
        })
    }

    fn advance(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Forget every row: the texture no longer shows them.
    pub fn discard(&mut self) {
        match Arc::get_mut(&mut self.hashes) {
            Some(hashes) => hashes.clear(),
            None => self.hashes = Arc::default(),
        }
        self.advance();
    }

    /// Keep unaffected hashes, but invalidate every outstanding comparison.
    pub fn uploaded(&mut self, damage: &[Rect]) {
        for rect in damage {
            let rows = rect.y.max(0) as usize..(rect.y + rect.h).max(0) as usize;
            if rows.end <= self.hashes.len() && rows.start < rows.end {
                Arc::make_mut(&mut self.hashes)[rows].fill(UNKNOWN);
            }
        }
        self.advance();
    }

    /// A staged copy replaces the damage in full, with or without a baseline.
    pub fn copied(&mut self, result: Option<RowDiff>) {
        match result {
            Some(diff) if diff.epoch == self.epoch => {
                if let Some(bands) = self.install(diff) {
                    self.recycle(bands);
                }
            }
            stale => {
                if let Some(diff) = stale {
                    self.spare.get_mut().merge(diff.spare);
                }

                self.discard();
            }
        }
    }

    /// Use the worker's bands or compute them in the same mapping used by
    /// subsequent copies. A late hash-only result requires a full copy and
    /// seeds a fresh table. An unreadable pool never advances the generation.
    pub fn bands<'a>(
        &mut self,
        pending: PendingRows,
        damage: &[Rect],
        bounds: Rect,
        buffer: &Buffer,
        read: impl FnOnce() -> Option<&'a Mapping>,
    ) -> Result<Option<Vec<Rect>>, Unreadable> {
        let (previous, previous_arc) = match pending {
            PendingRows::Copied => return Ok(None),
            PendingRows::Hashed(diff) if diff.epoch == self.epoch => return Ok(self.install(diff)),
            PendingRows::Hashed(late) => {
                self.spare.get_mut().merge(late.spare);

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

        let allow_abort = self.allow_abort();
        let found = super::diff_with_abort(super::DiffParams {
            spare: self.spare.get_mut(),
            map: read().ok_or(Unreadable)?,
            source: buffer.offset,
            stride: buffer.stride,
            rect: bounds,
            previous,
            previous_arc,
            epoch: self.epoch,
            allow_abort,
        });
        Ok(self.install(found.ok_or(Unreadable)?))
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

        let old = std::mem::replace(&mut self.hashes, diff.hashes);
        let spare = self.spare.get_mut();
        spare.merge(diff.spare);
        spare.keep_table(old);
        self.advance();
        diff.bands
    }

    /// Takes back a band list from `bands`, for the next diff to fill.
    pub fn recycle(&mut self, bands: Vec<Rect>) {
        self.spare.get_mut().keep_bands(bands);
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn seed(&mut self, hashes: impl Into<Arc<Vec<u64>>>) {
        self.hashes = hashes.into();
        self.advance();
    }
}

#[cfg(test)]
mod tests;
