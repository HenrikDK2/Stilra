use crate::{Font, Read};

/// Value of 1.0 in F2Dot14 fixed point.
const F2DOT14_ONE: f32 = 16384.;

/// Value of 1.0 in 16.16 fixed point.
const FIXED_ONE: f32 = 65536.;

/// Size of one axis value map entry in `avar`: from and to coordinates.
const AVAR_MAPPING_SIZE: usize = 4;

/// Size of one region axis record: start, peak and end coordinates.
const REGION_AXIS_SIZE: usize = 6;

/// `DeltaSetIndexMap` flag bits holding the entry size minus one.
const MAP_ENTRY_SIZE_MASK: u8 = 0x30;

/// `DeltaSetIndexMap` flag bits holding the inner index bit count minus one.
const MAP_INNER_BITS_MASK: u8 = 0x0f;

/// Item variation data flag: deltas use 32-bit and 16-bit words.
const LONG_WORDS: u16 = 0x8000;

/// Item variation data mask for the count of wide delta columns.
const WORD_DELTA_COUNT_MASK: u16 = 0x7fff;

/// Scalar contribution of one axis to a variation region.
///
/// Invalid or axis-agnostic regions contribute 1; coordinates outside the
/// region contribute 0; others interpolate linearly toward the peak.
pub(crate) fn region(value: f32, start: f32, peak: f32, end: f32) -> f32 {
    if peak == 0. || value == peak || start > peak || peak > end || (start < 0. && end > 0.) {
        1.
    } else if value <= start || value >= end {
        0.
    } else if value < peak {
        (value - start) / (peak - start)
    } else {
        (end - value) / (end - peak)
    }
}

/// Read an F2Dot14 value.
pub(crate) fn fixed(data: &[u8], at: usize) -> Option<f32> {
    Some(data.i16(at)? as f32 / F2DOT14_ONE)
}

/// Outer and inner indices selecting one delta set in an item variation store.
struct DeltaSetIndex {
    outer: usize,
    inner: usize,
}

impl Font {
    /// Normalized coordinates for every `fvar` axis at the requested weight.
    ///
    /// Only the weight axis moves from its default; `avar` maps are applied to
    /// every axis. Fonts without `fvar` have no coordinates.
    pub(crate) fn coords(&self, weight: u16) -> Option<Vec<f32>> {
        let Some(fvar) = self.table(b"fvar") else {
            return Some(Vec::new());
        };

        let mut coords = Vec::new();
        let mut avar = self.table(b"avar").and_then(|table| table.get(8..));

        for index in 0..fvar.u16(8)? as usize {
            let axis = axis_record(fvar, index)?;
            let mut normalized = 0.;

            if axis.get(..4)? == b"wght" {
                normalized = normalize_weight(axis, weight)?;
            }

            // Segment maps follow each other, one per axis in `fvar` order.
            if let Some(map) = avar {
                normalized = apply_segment_map(map, normalized)?;
                let segments = map.u16(0)? as usize;
                avar = Some(map.get(2 + AVAR_MAPPING_SIZE * segments..)?);
            }

            coords.push(normalized);
        }

        Some(coords)
    }

    pub(crate) fn advance_units(&self, id: u16, coords: &[f32]) -> f32 {
        let base = self
            .table(b"hmtx")
            .and_then(|hmtx| hmtx.u16(4 * id.min(self.metrics - 1) as usize))
            .unwrap_or(0);
        base as f32 + self.hvar(id, coords).unwrap_or(0.)
    }

    /// Advance width delta from `HVAR` at the given coordinates.
    fn hvar(&self, id: u16, coords: &[f32]) -> Option<f32> {
        let hvar = self.table(b"HVAR")?;
        let index = delta_set_index(hvar, id)?;
        let store = hvar.get(hvar.u32(4)? as usize..)?;

        item_variation_delta(store, &index, coords)
    }
}

/// The `fvar` variation axis record at `index`.
fn axis_record(fvar: &[u8], index: usize) -> Option<&[u8]> {
    let axes_offset = fvar.u16(4)? as usize;
    let axis_size = fvar.u16(10)? as usize;

    fvar.get(axes_offset + index * axis_size..)
}

/// Normalize a weight to the axis range: -1 at minimum, 0 at default, 1 at maximum.
fn normalize_weight(axis: &[u8], weight: u16) -> Option<f32> {
    let design_value = |at| Some(axis.u32(at)? as i32 as f32 / FIXED_ONE);
    let min = design_value(4)?;
    let default = design_value(8)?;
    let max = design_value(12)?;

    let requested = (weight as f32).max(min).min(max);

    let normalized = if requested < default {
        (requested - default) / (default - min)
    } else if requested > default {
        (requested - default) / (max - default)
    } else {
        0.
    };

    Some(normalized)
}

/// Remap a normalized coordinate through one `avar` segment map.
fn apply_segment_map(map: &[u8], normalized: f32) -> Option<f32> {
    let segments = map.u16(0)? as usize;

    for segment in 1..segments {
        let previous = 2 + AVAR_MAPPING_SIZE * (segment - 1);
        let current = 2 + AVAR_MAPPING_SIZE * segment;
        let lower = fixed(map, previous)?;
        let upper = fixed(map, current)?;

        if normalized >= lower && normalized <= upper && upper > lower {
            let from = fixed(map, previous + 2)?;
            let to = fixed(map, current + 2)?;
            return Some(from + (normalized - lower) * (to - from) / (upper - lower));
        }
    }

    Some(normalized)
}

/// Delta set for a glyph: mapped through the advance index map when present,
/// otherwise the glyph id in the first item variation data table.
#[inline]
fn delta_set_index(hvar: &[u8], id: u16) -> Option<DeltaSetIndex> {
    let map_offset = hvar.u32(8)? as usize;

    if map_offset == 0 {
        return Some(DeltaSetIndex {
            outer: 0,
            inner: id as usize,
        });
    }

    let map = hvar.get(map_offset..)?;
    let format = *map.first()?;
    let flags = *map.get(1)?;

    let (entry_count, entries_start) = if format == 0 {
        (map.u16(2)? as usize, 4)
    } else {
        (map.u32(2)? as usize, 6)
    };

    // Glyphs past the end reuse the last entry.
    let entry_size = ((flags & MAP_ENTRY_SIZE_MASK) >> 4) as usize + 1;
    let at = entries_start + (id as usize).min(entry_count.checked_sub(1)?) * entry_size;
    let mut entry = 0usize;

    for &byte in map.get(at..at + entry_size)? {
        entry = (entry << 8) | byte as usize
    }

    let inner_bits = (flags & MAP_INNER_BITS_MASK) + 1;

    Some(DeltaSetIndex {
        outer: entry >> inner_bits,
        inner: entry & ((1 << inner_bits) - 1),
    })
}

/// Sum of the selected delta set's deltas, each scaled by its region.
#[inline]
fn item_variation_delta(store: &[u8], index: &DeltaSetIndex, coords: &[f32]) -> Option<f32> {
    if index.outer >= store.u16(6)? as usize {
        return None;
    }

    let data = store.get(store.u32(8 + 4 * index.outer)? as usize..)?;
    let regions = store.get(store.u32(2)? as usize..)?;
    let axes = regions.u16(0)? as usize;

    if axes != coords.len() || index.inner >= data.u16(0)? as usize {
        return None;
    }

    let flags = data.u16(2)?;
    let long_words = usize::from(flags & LONG_WORDS != 0);
    let wide_count = (flags & WORD_DELTA_COUNT_MASK) as usize;
    let region_count = data.u16(4)? as usize;

    if wide_count > region_count {
        return None;
    }

    // Rows follow the region index list; wide columns come first in each row.
    let row_size = (region_count + wide_count) << long_words;
    let mut at = 6 + 2 * region_count + index.inner * row_size;
    let mut sum = 0.;

    for column in 0..region_count {
        let region_index = data.u16(6 + column * 2)? as usize;
        let size = (1usize << long_words) * if column < wide_count { 2 } else { 1 };
        let delta = read_delta(data, at, size)?;
        at += size;

        let scalar = region_scalar(regions, region_index, coords)?;
        sum += scalar * delta as f32;
    }

    Some(sum)
}

/// Read a signed delta of 1, 2 or 4 bytes.
#[inline]
fn read_delta(data: &[u8], at: usize, size: usize) -> Option<i32> {
    let delta = match size {
        4 => data.u32(at)? as i32,
        2 => data.i16(at)? as i32,
        _ => *data.get(at)? as i8 as i32,
    };

    Some(delta)
}

/// Product of every axis contribution to a region in the region list.
#[inline]
fn region_scalar(regions: &[u8], region_index: usize, coords: &[f32]) -> Option<f32> {
    let axes = coords.len();
    let mut scalar = 1.;

    for (axis, &value) in coords.iter().enumerate() {
        let at = 4 + REGION_AXIS_SIZE * (region_index * axes + axis);
        scalar *= region(
            value,
            fixed(regions, at)?,
            fixed(regions, at + 2)?,
            fixed(regions, at + 4)?,
        );
    }

    Some(scalar)
}
