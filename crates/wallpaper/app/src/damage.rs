//! Horizontal damage bounds for a frame.

/// Half-open column range `left..right` that differs from the previous frame.
///
/// An empty range is stored with `left >= right`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Damage {
    pub left: usize,
    pub right: usize,
}

impl Damage {
    /// Damage covering every column of a row.
    pub fn full(width: usize) -> Self {
        Self {
            left: 0,
            right: width,
        }
    }

    /// Damage covering no column, positioned so any difference widens it.
    pub fn none(width: usize) -> Self {
        Self {
            left: width,
            right: 0,
        }
    }

    pub fn is_full_row(self, width: usize) -> bool {
        self == Self::full(width)
    }

    pub fn is_empty(self) -> bool {
        self.left >= self.right
    }
}

/// One run of a pushed row: where it lands and its pixels before and after.
struct Segment<'a> {
    offset: usize,
    before: &'a [u32],
    after: &'a [u32],
}

/// Widen `damage` to the bounds of differences in one slide step of a row.
///
/// The row slides from `from` to `to` columns pushed. Its old pixels move left
/// and the first `to` pixels of the new row enter from the right.
pub fn slide_damage(old: &[u32], new: &[u32], from: usize, to: usize, damage: &mut Damage) {
    let width = old.len();
    let delta = to - from;
    let old_remaining_before = width - to;
    let new_start_before = width - from;
    let segments = [
        Segment {
            offset: 0,
            before: &old[from..from + old_remaining_before],
            after: &old[to..],
        },
        Segment {
            offset: old_remaining_before,
            before: &old[from + old_remaining_before..],
            after: &new[..delta],
        },
        Segment {
            offset: new_start_before,
            before: &new[..from],
            after: &new[delta..to],
        },
    ];

    for segment in segments {
        widen_for_segment(&segment, damage);
    }
}

/// Pull `damage.left` and push `damage.right` outward to the segment's differences.
fn widen_for_segment(segment: &Segment, damage: &mut Damage) {
    let Segment {
        offset,
        before,
        after,
    } = *segment;
    let length = before.len();

    let prefix = damage.left.saturating_sub(offset).min(length);

    if before[..prefix] != after[..prefix] {
        let first_difference = before[..prefix]
            .iter()
            .zip(after)
            .position(|(old_pixel, new_pixel)| old_pixel != new_pixel)
            .unwrap();
        damage.left = offset + first_difference;
    }

    let suffix_start = damage.right.saturating_sub(offset).min(length);

    if before[suffix_start..] != after[suffix_start..] {
        let last_difference = before[suffix_start..]
            .iter()
            .zip(&after[suffix_start..])
            .rposition(|(old_pixel, new_pixel)| old_pixel != new_pixel)
            .unwrap();
        damage.right = offset + suffix_start + last_difference + 1;
    }
}
