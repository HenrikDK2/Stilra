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
use super::Rect;
use crate::state::Surface;
pub(crate) use hash::{hash, hash_pair};
pub(crate) use history::{PendingRows, RowHistory};
use std::cell::RefCell;
use std::sync::Arc;
use stilra_sys::memory::Mapping;

/// Unchanged rows between changed ones that still merge into one band.
const GAP: usize = 4;
/// A row whose content is not known to the table.
pub(crate) const UNKNOWN: u64 = 0;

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
}

/// Outcome of diffing one commit against the surface's row table.
pub(crate) struct RowDiff {
    /// Hash of every row of the committed buffer.
    pub(crate) hashes: Arc<Vec<u64>>,
    /// Changed row bands when at most half the rows changed; None when the diff did
    /// not pay and the whole damage is copied.
    pub(crate) bands: Option<Vec<Rect>>,
    /// The table held a hash for every row: the outcome says whether diffing pays.
    known: bool,
    /// Generation of the table the rows were compared with.
    epoch: u32,
}

impl Surface {
    /// A different image or a readback invalidates the retained recovery source too.
    pub(crate) fn forget_row_hashes(&mut self) {
        self.release_hashed_source();
        self.rows.discard();
    }
}

/// Rows hashed per incremental comparison batch when early-exit or steady-state
/// zero-alloc comparison is enabled. Multiple of 4 for 4-row VAES `interleave`.
const BATCH_ROWS: usize = 64;
/// Matches `stilra_sys_pixels::row_hash` wide interleaving threshold.
const INTERLEAVE_MIN_BYTES: usize = 16 * 1024 * 1024;

pub(crate) struct DiffParams<'a> {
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
#[cfg(any(test, feature = "unit-tests"))]
pub(crate) fn diff(
    map: &Mapping,
    source: usize,
    stride: usize,
    rect: Rect,
    previous: &[u64],
    epoch: u32,
) -> Option<RowDiff> {
    diff_with_abort(DiffParams {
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
pub(crate) fn diff_with_abort(params: DiffParams<'_>) -> Option<RowDiff> {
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
    let DiffParams {
        map,
        source,
        stride,
        rect,
        previous,
        previous_arc,
        epoch,
        allow_abort,
    } = params;
    let (width, rows) = (rect.w as usize * 4, rect.h as usize);
    let mut sample = crate::profile::pixels::Rows::begin(map, width, stride, rows, 1);
    let known = previous.len() == rows;
    let known_rows = if known {
        previous.iter().filter(|&&h| h != UNKNOWN).count()
    } else {
        0
    };
    let complete_known = known && known_rows == rows;
    // Only abort early when caller allows discarding the baseline and enough rows
    // have real hashes to exceed rows / 2 (unknown baselines always hash in full).
    let can_abort = allow_abort && known_rows * 2 > rows;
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
    let mut hashes = if complete_known {
        Vec::new()
    } else {
        Vec::with_capacity(rows)
    };
    let mut bands = Vec::new();
    let mut open: Option<(usize, usize)> = None;
    let mut count = 0usize;
    let mut known_changed = 0usize;
    let mut hashed_rows = 0usize;
    let mut aborted = false;

    // One pass over the pool pages in place: no kernel copy into scratch first.
    let read = map.read_image(source, stride, width, rows, |image| {
        BATCH_SCRATCH.with_borrow_mut(|batch| {
            for start in (0..rows).step_by(step) {
                let end = (start + step).min(rows);
                let batch_rows = end - start;
                let slice_start = start * stride;
                let slice_len = (batch_rows - 1) * stride + width;
                if complete_known && hashes.is_empty() {
                    batch.clear();
                    hash_batch(
                        &image[slice_start..slice_start + slice_len],
                        stride,
                        width,
                        batch_rows,
                        batch,
                        prefer_interleave,
                    );
                    hashed_rows += batch.len();
                    if batch.as_slice() == &previous[start..end] {
                        continue;
                    }
                    hashes = Vec::with_capacity(rows);
                    hashes.extend_from_slice(&previous[..start]);
                    hashes.extend_from_slice(batch);
                } else {
                    hash_batch(
                        &image[slice_start..slice_start + slice_len],
                        stride,
                        width,
                        batch_rows,
                        &mut hashes,
                        prefer_interleave,
                    );
                    hashed_rows = hashes.len();
                }

                for row in start..end {
                    let is_unknown = !known || previous[row] == UNKNOWN;
                    if is_unknown || previous[row] != hashes[row] {
                        count += 1;
                        if !is_unknown {
                            known_changed += 1;
                        }
                        open = match open {
                            Some((band_start, band_end)) if row <= band_end + GAP => {
                                Some((band_start, row))
                            }
                            Some((band_start, band_end)) => {
                                bands.push(band(rect, band_start, band_end));
                                Some((row, row))
                            }
                            None => Some((row, row)),
                        };
                    }
                }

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

    // Leave `sample.changed` unset (0 = unknown) on abort instead of reporting a truncated count.
    if !aborted
        && let Some(sample) = &mut sample
        && known
    {
        sample.changed(count);
    }

    if aborted {
        return (
            Some(RowDiff {
                hashes: Arc::default(),
                bands: None,
                known,
                epoch,
            }),
            hashed_rows,
        );
    }

    let hashes = if complete_known && hashes.is_empty() {
        previous_arc.map_or_else(|| Arc::new(previous.to_vec()), Arc::clone)
    } else {
        Arc::new(hashes)
    };
    bands.extend(open.map(|(start, end)| band(rect, start, end)));

    (
        Some(RowDiff {
            hashes,
            bands: (known && count * 2 <= rows).then_some(bands),
            known,
            epoch,
        }),
        hashed_rows,
    )
}

fn band(rect: Rect, start: usize, end: usize) -> Rect {
    Rect::new(
        rect.x,
        rect.y + start as i32,
        rect.w,
        (end - start + 1) as i32,
    )
}

#[cfg(feature = "unit-tests")]
mod tests;
