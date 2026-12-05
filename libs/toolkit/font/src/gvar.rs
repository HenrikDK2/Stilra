mod packed;

use crate::{
    Font, Read,
    outline::{Axis, Point},
    variation::{fixed, region},
};

use packed::{deltas, indices, take, word};

/// Trailing phantom points that carry metrics and have no contour edges.
const PHANTOM_POINTS: usize = 4;

/// `gvar` flag: glyph data offsets are 32-bit instead of halved 16-bit.
const LONG_OFFSETS: u16 = 0x0001;

// Tuple variation count flags.
const SHARED_POINT_NUMBERS: u16 = 0x8000;
const TUPLE_COUNT_MASK: u16 = 0x0fff;

// Tuple index flags.
const EMBEDDED_PEAK_TUPLE: u16 = 0x8000;
const INTERMEDIATE_REGION: u16 = 0x4000;
const PRIVATE_POINT_NUMBERS: u16 = 0x2000;
const TUPLE_INDEX_MASK: u16 = 0x0fff;

/// Inclusive point index range of one closed contour.
struct Contour {
    start: usize,
    end: usize,
}

impl Contour {
    /// The point after `index`, wrapping from the last point to the first.
    #[inline]
    fn next(&self, index: usize) -> usize {
        if index == self.end {
            self.start
        } else {
            index + 1
        }
    }
}

/// Infer missing deltas on each closed contour from adjacent explicitly varied points.
///
/// Missing deltas are NaN on input.
fn interpolate(points: &[Point], delta: &mut [f32], ends: &[usize], axis: Axis) {
    let mut start = 0;

    for &end in ends {
        interpolate_contour(points, delta, &Contour { start, end }, axis);
        start = end + 1;
    }
}

fn interpolate_contour(points: &[Point], delta: &mut [f32], contour: &Contour, axis: Axis) {
    let start = contour.start;
    let Some(first) = (start..=contour.end).find(|&index| delta[index].is_finite()) else {
        return;
    };

    // Walk once around the contour from the first varied point, filling the
    // gap before each following varied point.
    let length = contour.end - start + 1;
    let mut previous = first;

    for step in 1..=length {
        let next = start + (first - start + step) % length;

        if !delta[next].is_finite() {
            continue;
        }

        interpolate_gap(points, delta, contour, previous, next, axis);
        previous = next;
    }
}

/// Fill the points strictly between the varied points `from` and `to`.
///
/// Points outside the two reference coordinates take the nearer delta; points
/// between them interpolate linearly.
#[inline]
fn interpolate_gap(
    points: &[Point],
    delta: &mut [f32],
    contour: &Contour,
    from: usize,
    to: usize,
    axis: Axis,
) {
    let coord = |index: usize| axis.coordinate(&points[index]);
    let (mut low, mut high) = (from, to);

    if coord(low) > coord(high) {
        std::mem::swap(&mut low, &mut high)
    }

    let mut index = contour.next(from);

    while index != to {
        delta[index] = if coord(low) == coord(high) && delta[low] != delta[high] {
            0.
        } else if coord(index) <= coord(low) {
            delta[low]
        } else if coord(index) >= coord(high) {
            delta[high]
        } else {
            delta[low]
                + (coord(index) - coord(low)) / (coord(high) - coord(low))
                    * (delta[high] - delta[low])
        };
        index = contour.next(index);
    }
}

/// Header of one tuple variation within a glyph's variation data.
struct TupleHeader<'a> {
    /// Size of the tuple's serialized point numbers and deltas.
    data_size: usize,
    flags: u16,
    /// Peak coordinates, one F2Dot14 per axis.
    peak: &'a [u8],
    /// Start coordinates then end coordinates, when the region is intermediate.
    intermediate: Option<&'a [u8]>,
}

/// The glyph's points before variation and the point numbering its tuples share.
struct GlyphContext<'a> {
    original: &'a [Point],
    ends: &'a [usize],
    /// Shared point numbers; empty means all points.
    shared: &'a [usize],
    /// Point count including phantom points.
    total: usize,
}

impl Font {
    /// Apply `gvar` deltas for the given coordinates to a glyph's points.
    ///
    /// Composite glyphs pass component offsets as points and no contour ends.
    pub(crate) fn vary(
        &self,
        id: u16,
        coords: &[f32],
        points: &mut [Point],
        ends: &[usize],
    ) -> Option<()> {
        if coords.iter().all(|value| *value == 0.) {
            return Some(());
        }

        let Some(gvar) = self.table(b"gvar") else {
            return Some(());
        };

        let axes = gvar.u16(4)? as usize;

        if axes != coords.len() {
            return None;
        }

        let glyph_data = glyph_variation_data(gvar, id)?;

        if glyph_data.is_empty() {
            return Some(());
        }

        let tuple_count = glyph_data.u16(0)?;
        let mut serialized = glyph_data.offset(2)?;
        let mut headers = glyph_data.get(4..)?;
        let total = points.len() + PHANTOM_POINTS;

        let shared = if tuple_count & SHARED_POINT_NUMBERS != 0 {
            indices(&mut serialized, total)?
        } else {
            Vec::new()
        };

        let original = points.to_vec();
        let context = GlyphContext {
            original: &original,
            ends,
            shared: &shared,
            total,
        };

        for _ in 0..(tuple_count & TUPLE_COUNT_MASK) {
            let header = read_tuple_header(&mut headers, gvar, axes)?;
            let payload = take(&mut serialized, header.data_size)?;
            let gain = tuple_scalar(&header, coords)?;

            if gain == 0. {
                continue;
            }

            apply_tuple(&context, payload, header.flags, gain, points)?;
        }

        Some(())
    }
}

/// The serialized variation data of one glyph.
fn glyph_variation_data(gvar: &[u8], id: u16) -> Option<&[u8]> {
    let long_offsets = gvar.u16(14)? & LONG_OFFSETS != 0;
    let glyph_offset = |index: usize| {
        if long_offsets {
            Some(gvar.u32(20 + 4 * index)? as usize)
        } else {
            Some(gvar.u16(20 + 2 * index)? as usize * 2)
        }
    };

    let start = glyph_offset(id as usize)?;
    let end = glyph_offset(id as usize + 1)?;

    gvar.get(gvar.u32(16)? as usize..)?.get(start..end)
}

fn read_tuple_header<'a>(
    headers: &mut &'a [u8],
    gvar: &'a [u8],
    axes: usize,
) -> Option<TupleHeader<'a>> {
    let data_size = word(headers)? as usize;
    let flags = word(headers)?;

    let peak = if flags & EMBEDDED_PEAK_TUPLE != 0 {
        take(headers, 2 * axes)?
    } else {
        let shared_tuples = gvar.u32(8)? as usize;
        let tuple_index = (flags & TUPLE_INDEX_MASK) as usize;
        gvar.get(shared_tuples + 2 * axes * tuple_index..)?
    };

    let intermediate = if flags & INTERMEDIATE_REGION != 0 {
        Some(take(headers, 4 * axes)?)
    } else {
        None
    };

    Some(TupleHeader {
        data_size,
        flags,
        peak,
        intermediate,
    })
}

/// How strongly a tuple applies at the given coordinates, from 0 to 1.
fn tuple_scalar(header: &TupleHeader, coords: &[f32]) -> Option<f32> {
    let axes = coords.len();
    let mut gain = 1.;

    for (axis, &value) in coords.iter().enumerate() {
        let peak = fixed(header.peak, 2 * axis)?;
        gain *= if let Some(ranges) = header.intermediate {
            let start = fixed(ranges, 2 * axis)?;
            let end = fixed(ranges, 2 * (axes + axis))?;
            region(value, start, peak, end)
        } else if peak == 0. {
            1.
        } else if value * peak <= 0. || value.abs() > peak.abs() {
            0.
        } else {
            value / peak
        };
    }

    Some(gain)
}

/// Add one tuple's scaled deltas to `points`, inferring deltas for points
/// the tuple does not list.
fn apply_tuple(
    context: &GlyphContext,
    mut payload: &[u8],
    flags: u16,
    gain: f32,
    points: &mut [Point],
) -> Option<()> {
    let private;

    let list = if flags & PRIVATE_POINT_NUMBERS != 0 {
        private = indices(&mut payload, context.total)?;
        &private
    } else {
        context.shared
    };

    let count = if list.is_empty() {
        context.total
    } else {
        list.len()
    };

    for axis in [Axis::X, Axis::Y] {
        let packed = deltas(&mut payload, count)?;

        let changes = if list.is_empty() {
            packed
        } else {
            expand_deltas(context, list, packed, axis)
        };

        for (point, delta) in points.iter_mut().zip(changes) {
            if delta.is_finite() {
                *axis.coordinate_mut(point) += gain * delta
            }
        }
    }

    Some(())
}

/// Spread deltas for listed points over every point, inferring the rest.
fn expand_deltas(context: &GlyphContext, list: &[usize], packed: Vec<f32>, axis: Axis) -> Vec<f32> {
    let mut full = vec![f32::NAN; context.original.len()];

    for (&index, delta) in list.iter().zip(packed) {
        if let Some(slot) = full.get_mut(index) {
            *slot = delta
        }
    }

    interpolate(context.original, &mut full, context.ends, axis);

    full
}
