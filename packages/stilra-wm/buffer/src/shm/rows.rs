//! Row diff of a full-damage commit without a retained copy of the previous pixels.
//!
//! Clients such as Firefox, GTK and foot damage the whole surface for a few changed rows.
//! A textured-only surface keeps one 64-bit hash per image row (8 bytes per row instead
//! of the image). A commit that damages the whole image hashes its rows, here on the copy
//! thread or on the event loop, and only rows whose hash changed go to the texture.
//!
//! Two different rows with one hash would leave the older row on screen until it
//! changes again; with 64 bits that is one in 2^64 per row and commit, and it can only
//! affect the client's own window.

mod hash;
mod history;
pub use hash::hash;
use hash::hash_pair;
pub use history::{PendingRows, RowHistory, Unreadable};
use std::cell::RefCell;
use std::sync::Arc;
use stilra_sys::memory::Mapping;
use wm_core_api::layout::Rect;
use wm_core_api::spare::Spare;

/// Unchanged rows between changed ones that still merge into one band.
const GAP: usize = 4;
/// A row whose content is not known to the table.
pub const UNKNOWN: u64 = 0;

thread_local! {
    /// Reused per-thread batch scratch so unchanged frames allocate zero heap memory.
    static BATCH_SCRATCH: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

/// What the copy thread needs to diff a commit: the full-image damage, where its
/// rows start in the pool, the surface's row table and the table's epoch.
pub(super) struct Request {
    pub(super) rect: Rect,
    pub(super) source: usize,
    pub(super) previous: Arc<Vec<u64>>,
    pub(super) epoch: u32,
    pub(super) allow_abort: bool,
    /// The surface's spare storage, lent to the worker.
    pub(super) spare: Spare,
}

/// Outcome of diffing one commit against the surface's row table.
pub struct RowDiff {
    /// Hash of every row of the committed buffer.
    pub hashes: Arc<Vec<u64>>,
    /// Changed row bands when at most half the rows changed; None when the diff did
    /// not pay and the whole damage is copied.
    pub bands: Option<Vec<Rect>>,
    /// The table held a hash for every row: the outcome says whether diffing pays.
    known: bool,
    /// Generation of the table the rows were compared with.
    epoch: u32,
    /// Lent storage the worker did not use, on its way back to the surface.
    spare: Spare,
}

impl RowDiff {
    /// Returns the storage `Request::spare` lent and the diff left unused.
    pub(super) fn lend_back(&mut self, spare: Spare) {
        self.spare = spare;
    }
}

/// Rows hashed per incremental comparison batch when early-exit or steady-state
/// zero-alloc comparison is enabled. Multiple of 4 for 4-row VAES `interleave`.
const BATCH_ROWS: usize = 64;
/// Matches `stilra_sys_pixels::row_hash` wide interleaving threshold.
const INTERLEAVE_MIN_BYTES: usize = 16 * 1024 * 1024;

pub struct DiffParams<'a> {
    pub spare: &'a mut Spare,
    pub map: &'a Mapping,
    pub source: usize,
    pub stride: usize,
    pub rect: Rect,
    pub previous: &'a [u64],
    pub previous_arc: Option<&'a Arc<Vec<u64>>>,
    pub epoch: u32,
    pub allow_abort: bool,
}

/// Hashes the `rect.h` rows of `width` bytes at `source` (pitch `stride`) and compares
/// them with `previous` (one hash per row of `rect`, or any other length when unknown).
/// Aborts early once more than half of the known rows have changed.
/// None when the pool is unreadable.
#[cfg(any(test, feature = "testing"))]
pub fn diff(
    map: &Mapping,
    source: usize,
    stride: usize,
    rect: Rect,
    previous: &[u64],
    epoch: u32,
) -> Option<RowDiff> {
    diff_with_abort(DiffParams {
        spare: &mut Spare::default(),
        map,
        source,
        stride,
        rect,
        previous,
        previous_arc: None,
        epoch,
        allow_abort: true,
    })
}

/// Like `diff`, but only aborts early when `allow_abort` is true so callers keeping
/// their baseline across a single dense frame (`score > 1`) retain complete hashes.
pub fn diff_with_abort(params: DiffParams<'_>) -> Option<RowDiff> {
    diff_counted(params).0
}

fn hash_batch(
    image: &[u8],
    stride: usize,
    width: usize,
    batch_rows: usize,
    hashes: &mut Vec<u64>,
    prefer_interleave: bool,
) {
    if stilra_sys_pixels::row_hash::append_wide_batch(
        image,
        stride,
        width,
        hashes,
        prefer_interleave,
    ) {
        return;
    }

    let row = |index: usize| &image[index * stride..index * stride + width];
    let mut index = 0;

    while index + 1 < batch_rows {
        let (first, second) = hash_pair(row(index), row(index + 1));
        hashes.push(first);
        hashes.push(second);
        index += 2;
    }

    if index < batch_rows {
        hashes.push(hash(row(index)));
    }
}

fn diff_counted(params: DiffParams<'_>) -> (Option<RowDiff>, usize) {
    let (width, rows) = (params.rect.w as usize * 4, params.rect.h as usize);
    let mut sample = crate::trace::Rows::begin(params.map, width, params.stride, rows, 1);
    let known = params.previous.len() == rows;
    let known_rows = if known {
        params.previous.iter().filter(|&&h| h != UNKNOWN).count()
    } else {
        0
    };
    let complete_known = known && known_rows == rows;
    let can_abort = params.allow_abort && known_rows * 2 > rows;
    let step = if can_abort || complete_known {
        BATCH_ROWS
    } else {
        rows.max(1)
    };
    let prefer_interleave = width.saturating_mul(rows) >= INTERLEAVE_MIN_BYTES;

    // PERF: P-row-hash-zero-alloc — on steady-state frames with a complete baseline,
    // hash into thread-local `BATCH_SCRATCH` and compare against `previous[start..end]`;
    // allocate `hashes` only on the first changed batch and reuse `previous_arc` when
    // zero rows change; see `unchanged_diff_reuses_baseline_arc_without_reallocating`.
    let mut taken = params.spare.take(if complete_known { 0 } else { rows });
    let mut open = None;
    let (mut count, mut known_changed, mut hashed_rows, mut aborted) = (0, 0, 0, false);

    // One pass over the pool pages in place: no kernel copy into scratch first.
    let read = params
        .map
        .read_image(params.source, params.stride, width, rows, |image| {
            BATCH_SCRATCH.with_borrow_mut(|scratch| {
                let mut cursor = HashCursor {
                    stride: params.stride,
                    width,
                    previous: params.previous,
                    complete_known,
                    prefer_interleave,
                    scratch,
                    hashes: &mut taken.hashes,
                    hashed_rows: &mut hashed_rows,
                };
                for start in (0..rows).step_by(step) {
                    let end = (start + step).min(rows);
                    let slice_start = start * params.stride;
                    let slice_len = (end - start - 1) * params.stride + width;
                    if cursor.step(&image[slice_start..slice_start + slice_len], start..end) {
                        continue;
                    }
                    let mut state = BandState {
                        rect: params.rect,
                        count: &mut count,
                        known_changed: &mut known_changed,
                        open: &mut open,
                        bands: &mut taken.bands,
                    };
                    record_batch_diffs(
                        &mut state,
                        start..end,
                        params.previous,
                        cursor.hashes,
                        known,
                    );
                    if can_abort && known_changed * 2 > rows {
                        aborted = true;
                        break;
                    }
                }
            });
        });

    if !read || (!aborted && hashed_rows != rows) {
        return (None, hashed_rows);
    }
    if !aborted
        && let Some(sample) = &mut sample
        && known
    {
        sample.changed(count);
    }

    let (hashes, bands) = if aborted {
        (taken.aborted(params.spare), None)
    } else {
        let last = open.map(|(start, end)| band(params.rect, start, end));
        taken.bands.extend(last);

        let (hashes, bands) = if complete_known && taken.hashes.is_empty() {
            let previous = params
                .previous_arc
                .map_or_else(|| Arc::new(params.previous.to_vec()), Arc::clone);
            (previous, taken.unused(params.spare))
        } else {
            taken.written()
        };

        if known && count * 2 <= rows {
            (hashes, Some(bands))
        } else {
            params.spare.keep_bands(bands);
            (hashes, None)
        }
    };

    let diff = RowDiff {
        hashes,
        bands,
        known,
        epoch: params.epoch,
        spare: Spare::default(),
    };
    (Some(diff), hashed_rows)
}

struct HashCursor<'a> {
    stride: usize,
    width: usize,
    previous: &'a [u64],
    complete_known: bool,
    prefer_interleave: bool,
    scratch: &'a mut Vec<u64>,
    hashes: &'a mut Vec<u64>,
    hashed_rows: &'a mut usize,
}

impl HashCursor<'_> {
    /// Hashes one batch, returning `true` when it matched the complete baseline with zero alloc.
    fn step(&mut self, slice: &[u8], rows: std::ops::Range<usize>) -> bool {
        let batch_rows = rows.end - rows.start;
        if self.complete_known && self.hashes.is_empty() {
            self.scratch.clear();
            hash_batch(
                slice,
                self.stride,
                self.width,
                batch_rows,
                self.scratch,
                self.prefer_interleave,
            );
            *self.hashed_rows += self.scratch.len();
            if self.scratch.as_slice() == &self.previous[rows.start..rows.end] {
                return true;
            }

            self.hashes.reserve(self.previous.len());
            self.hashes.extend_from_slice(&self.previous[..rows.start]);
            self.hashes.extend_from_slice(self.scratch);
            return false;
        }
        hash_batch(
            slice,
            self.stride,
            self.width,
            batch_rows,
            self.hashes,
            self.prefer_interleave,
        );
        *self.hashed_rows = self.hashes.len();
        false
    }
}

struct BandState<'a> {
    rect: Rect,
    count: &'a mut usize,
    known_changed: &'a mut usize,
    open: &'a mut Option<(usize, usize)>,
    bands: &'a mut Vec<Rect>,
}

fn record_batch_diffs(
    state: &mut BandState<'_>,
    rows: std::ops::Range<usize>,
    previous: &[u64],
    hashes: &[u64],
    known: bool,
) {
    for row in rows {
        let is_unknown = !known || previous[row] == UNKNOWN;
        if !is_unknown && previous[row] == hashes[row] {
            continue;
        }
        *state.count += 1;
        if !is_unknown {
            *state.known_changed += 1;
        }
        *state.open = match *state.open {
            Some((band_start, band_end)) if row <= band_end + GAP => Some((band_start, row)),
            Some((band_start, band_end)) => {
                state.bands.push(band(state.rect, band_start, band_end));
                Some((row, row))
            }
            None => Some((row, row)),
        };
    }
}

fn band(rect: Rect, start: usize, end: usize) -> Rect {
    Rect::new(
        rect.x,
        rect.y + start as i32,
        rect.w,
        (end - start + 1) as i32,
    )
}

#[cfg(test)]
mod tests;
