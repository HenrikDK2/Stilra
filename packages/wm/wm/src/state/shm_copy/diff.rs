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

use super::Rect;
use crate::handlers::Buffer;
use crate::state::Surface;
use crate::state::lazy::{DIFF_OFF, DIFF_RETRY};
use stilra_sys::memory::Mapping;

/// Unchanged rows between changed ones that still merge into one band.
const GAP: usize = 4;
/// A row whose content is not known to the table.
pub(crate) const UNKNOWN: u64 = 0;

/// What the copy thread needs to diff a commit: the full-image damage, where its
/// rows start in the pool, the surface's row table and the table's epoch.
pub(super) struct Request {
    pub(super) rect: Rect,
    pub(super) source: usize,
    pub(super) previous: Vec<u64>,
    pub(super) epoch: u32,
}

/// Outcome of diffing one commit against the surface's row table.
pub(crate) struct RowDiff {
    /// Hash of every row of the committed buffer.
    pub(crate) hashes: Vec<u64>,
    /// Changed row bands when at most half the rows changed; None when the diff did
    /// not pay and the whole damage is copied.
    pub(crate) bands: Option<Vec<Rect>>,
    /// The table held a hash for every row: the outcome says whether diffing pays.
    known: bool,
    /// `Surface::row_epoch` of the table the rows were compared with.
    epoch: u32,
}

impl Surface {
    /// Whether a commit with this damage is diffed by row hash: it damages the whole
    /// image, is large enough to leave the event loop and the diff has not been failing.
    pub(crate) fn diffs_rows(&self, damage: &[Rect], bounds: Rect) -> bool {
        let bytes = bounds.w.max(0) as usize * bounds.h.max(0) as usize * 4;

        damage == [bounds] && bytes >= super::THRESHOLD && self.diff_score > DIFF_OFF
    }

    /// Whether the diff has paid for this surface: its commits are hashed without
    /// reserving staging for a copy that is not expected.
    pub(crate) fn diff_proven(&self) -> bool {
        self.diff_score > 0
    }

    /// The table no longer describes the texture (another image, pixels read back).
    pub(crate) fn forget_row_hashes(&mut self) {
        self.row_hashes = Vec::new();
        self.row_epoch = self.row_epoch.wrapping_add(1);
    }

    /// A commit's damage went to the texture undiffed: its rows are unknown now.
    pub(crate) fn forget_rows(&mut self, damage: &[Rect]) {
        for rect in damage {
            let rows = rect.y.max(0) as usize..(rect.y + rect.h).max(0) as usize;

            if let Some(rows) = self.row_hashes.get_mut(rows) {
                rows.fill(UNKNOWN);
            }
        }
    }

    /// Makes `diff` the row table when it was taken against the current one, scores
    /// whether diffing pays and returns the changed bands to copy in place of the
    /// damage. None: the table is unknown and the whole damage must be copied.
    pub(crate) fn take_row_diff(&mut self, diff: Option<RowDiff>) -> Option<Vec<Rect>> {
        let Some(diff) = diff.filter(|diff| diff.epoch == self.row_epoch) else {
            self.row_hashes = Vec::new();

            return None;
        };

        if diff.known {
            // At least half the rows unchanged pays for the pass; a surface that fails
            // it backs off for `DIFF_RETRY` commits, a proven one decays.
            self.diff_score = match (diff.bands.is_some(), self.diff_score) {
                (true, score) => (score + 1).min(4),
                (false, score) if score > 1 => score - 1,
                (false, _) => DIFF_RETRY,
            };
        }

        self.row_hashes = diff.hashes;

        diff.bands
    }

    /// Row diff on the event loop, for a commit that did not go through the copy
    /// thread. `Err` when the pool is unreadable; otherwise as `take_row_diff`.
    pub(crate) fn diff_rows_inline(
        &mut self,
        buffer: &Buffer,
        damage: &[Rect],
        bounds: Rect,
    ) -> Result<Option<Vec<Rect>>, ()> {
        if !self.diffs_rows(damage, bounds) {
            self.forget_rows(damage);

            return Ok(None);
        }

        let (map, offset) = (&buffer.map, buffer.offset);
        let found = diff(
            map,
            offset,
            buffer.stride,
            bounds,
            &self.row_hashes,
            self.row_epoch,
        );

        Ok(self.take_row_diff(Some(found.ok_or(())?)))
    }
}

/// Hashes the `rect.h` rows of `width` bytes at `source` (pitch `stride`) and compares
/// them with `previous` (one hash per row of `rect`, or any other length when unknown).
/// None when the pool is unreadable.
pub(crate) fn diff(
    map: &Mapping,
    source: usize,
    stride: usize,
    rect: Rect,
    previous: &[u64],
    epoch: u32,
) -> Option<RowDiff> {
    let (width, rows) = (rect.w as usize * 4, rect.h as usize);
    let mut hashes = Vec::with_capacity(rows);

    // One pass over the pool pages in place: no kernel copy into scratch first.
    let read = map.read_image(source, stride, width, rows, |image| {
        let row = |index: usize| &image[index * stride..index * stride + width];
        let mut index = 0;

        while index + 1 < rows {
            let (first, second) = hash_pair(row(index), row(index + 1));
            hashes.push(first);
            hashes.push(second);
            index += 2;
        }

        if index < rows {
            hashes.push(hash(row(index)));
        }
    });

    if !read || hashes.len() != rows {
        return None;
    }

    let known = previous.len() == rows;
    let changed = |row: usize| !known || previous[row] == UNKNOWN || previous[row] != hashes[row];
    let mut bands = Vec::new();
    let mut open: Option<(usize, usize)> = None;
    let mut count = 0;

    for row in (0..rows).filter(|row| changed(*row)) {
        count += 1;
        open = match open {
            Some((start, end)) if row <= end + GAP => Some((start, row)),
            Some((start, end)) => {
                bands.push(band(rect, start, end));
                Some((row, row))
            }
            None => Some((row, row)),
        };
    }

    bands.extend(open.map(|(start, end)| band(rect, start, end)));

    Some(RowDiff {
        hashes,
        bands: (known && count * 2 <= rows).then_some(bands),
        known,
        epoch,
    })
}

fn band(rect: Rect, start: usize, end: usize) -> Rect {
    Rect::new(
        rect.x,
        rect.y + start as i32,
        rect.w,
        (end - start + 1) as i32,
    )
}

const PRIME_1: u64 = 0x9E37_79B1_85EB_CA87;
const PRIME_2: u64 = 0xC2B2_AE3D_27D4_EB4F;
const PRIME_3: u64 = 0x1656_67B1_9E37_79F9;

/// 64-bit hash of one row, four independent lanes of 8 bytes per step (the XXH64 round),
/// so the multiplies overlap and the pass runs at memory speed. Never `UNKNOWN`.
pub(crate) fn hash(row: &[u8]) -> u64 {
    let mut lanes = LANES;
    let (blocks, _) = row.as_chunks::<32>();

    for block in blocks {
        absorb(&mut lanes, block);
    }

    finish(lanes, row)
}

/// [`hash`] of two rows of one length at once: twice the independent multiply chains
/// keep the core busy while the next lines load (about 25% faster from memory).
pub(crate) fn hash_pair(first: &[u8], second: &[u8]) -> (u64, u64) {
    let (mut one, mut two) = (LANES, LANES);
    let (blocks_one, _) = first.as_chunks::<32>();
    let (blocks_two, _) = second.as_chunks::<32>();

    for (a, b) in blocks_one.iter().zip(blocks_two) {
        absorb(&mut one, a);
        absorb(&mut two, b);
    }

    (finish(one, first), finish(two, second))
}

const LANES: [u64; 4] = [
    PRIME_1.wrapping_add(PRIME_2),
    PRIME_2,
    0,
    PRIME_1.wrapping_neg(),
];

#[inline(always)]
fn absorb(lanes: &mut [u64; 4], block: &[u8; 32]) {
    let (words, _) = block.as_chunks::<8>();

    for (lane, word) in lanes.iter_mut().zip(words) {
        *lane = lane
            .wrapping_add(u64::from_le_bytes(*word).wrapping_mul(PRIME_2))
            .rotate_left(31)
            .wrapping_mul(PRIME_1);
    }
}

fn finish(lanes: [u64; 4], row: &[u8]) -> u64 {
    let (_, tail) = row.as_chunks::<32>();
    let mut hash = lanes[0]
        .rotate_left(1)
        .wrapping_add(lanes[1].rotate_left(7))
        .wrapping_add(lanes[2].rotate_left(12))
        .wrapping_add(lanes[3].rotate_left(18))
        .wrapping_add(row.len() as u64);

    for byte in tail {
        hash = (hash ^ u64::from(*byte).wrapping_mul(PRIME_3))
            .rotate_left(11)
            .wrapping_mul(PRIME_1);
    }

    hash ^= hash >> 33;
    hash = hash.wrapping_mul(PRIME_2);
    hash ^= hash >> 29;
    hash = hash.wrapping_mul(PRIME_3);
    hash ^= hash >> 32;

    hash.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_rows_hash_as_single_rows() {
        let first: Vec<u8> = (0..4372 * 4 + 3).map(|i| (i * 7 % 251) as u8).collect();
        let second: Vec<u8> = first.iter().rev().copied().collect();

        assert_eq!(hash_pair(&first, &second), (hash(&first), hash(&second)));
        assert_eq!(hash_pair(&[], &[]), (hash(&[]), hash(&[])));
    }

    #[test]
    fn diff_reads_unsealed_pools_in_place() {
        use std::os::unix::fs::FileExt;

        let (stride, rows) = (64usize, 6usize);
        let file = stilra_sys::memory::anonymous_file().unwrap();
        file.set_len((stride * rows) as u64).unwrap();
        file.write_all_at(&vec![9; stride * rows], 0).unwrap();
        let map = Mapping::new(&file, stride * rows).unwrap();
        let rect = Rect::new(0, 0, 8, rows as i32);
        let first = diff(&map, 0, stride, rect, &[], 0).unwrap();
        assert_eq!(first.hashes.len(), rows);

        file.write_all_at(&[1], (3 * stride) as u64).unwrap();
        let second = diff(&map, 0, stride, rect, &first.hashes, 0).unwrap();
        assert_eq!(second.bands, Some(vec![Rect::new(0, 3, 8, 1)]));
    }

    /// `cargo test --release -p wm --lib diff_speed -- --ignored --nocapture`: the
    /// in-place diff against the former kernel copy into scratch, on a 42 MiB pool.
    #[test]
    #[ignore = "timing, run by hand"]
    fn diff_speed() {
        use std::os::unix::fs::FileExt;

        let (width, height) = (5888usize, 1856usize);
        let stride = width * 4;
        let file = stilra_sys::memory::anonymous_file().unwrap();
        let bytes: Vec<u8> = (0..stride * height).map(|i| (i * 7 % 251) as u8).collect();
        file.write_all_at(&bytes, 0).unwrap();
        let map = Mapping::new(&file, bytes.len()).unwrap();
        let rect = Rect::new(0, 0, width as i32, height as i32);
        let mut scratch = vec![0_u8; stride * 16];
        let (mut in_place, mut copied) = (Vec::new(), Vec::new());

        // Alternating rounds share the box's noise; the median and best are compared.
        for _ in 0..60 {
            let start = stilra_sys::time::monotonic_ns();
            std::hint::black_box(diff(&map, 0, stride, rect, &[], 0));
            in_place.push((stilra_sys::time::monotonic_ns() - start) as f64 / 1e6);

            let start = stilra_sys::time::monotonic_ns();
            let mut hashes = Vec::with_capacity(height);

            for first in (0..height).step_by(16) {
                let count = 16.min(height - first);
                let block = &mut scratch[..count * stride];
                assert!(map.copy_rows(first * stride, stride, block, stride, stride, count));
                hashes.extend(block.chunks_exact(stride).map(hash));
            }

            std::hint::black_box(hashes);
            copied.push((stilra_sys::time::monotonic_ns() - start) as f64 / 1e6);
        }

        for (name, times) in [
            ("in place", &mut in_place),
            ("kernel copy + hash", &mut copied),
        ] {
            times.sort_by(f64::total_cmp);
            eprintln!(
                "42 MiB diff {name}: median {:.2} ms, best {:.2} ms",
                times[times.len() / 2],
                times[0]
            );
        }
    }

    #[test]
    fn a_changed_byte_changes_the_row_hash_wherever_it_is() {
        let row: Vec<u8> = (0..4372 * 4).map(|i| (i * 7 % 251) as u8).collect();
        let base = hash(&row);
        assert_ne!(base, UNKNOWN);
        assert_eq!(base, hash(&row.clone()));

        for at in [0, 1, 7, 8, 31, 32, 33, 8743, row.len() - 5, row.len() - 1] {
            let mut other = row.clone();
            other[at] ^= 1;
            assert_ne!(base, hash(&other), "byte {at}");
        }

        assert_ne!(hash(&[0; 64]), hash(&[0; 68]));
    }
}
