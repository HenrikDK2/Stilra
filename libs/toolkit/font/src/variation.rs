use crate::{Font, Read};

/// Value of 1.0 in F2Dot14 fixed point.
const F2DOT14_ONE: f32 = 16384.;

/// Value of 1.0 in 16.16 fixed point.
const FIXED_ONE: f32 = 65536.;

/// Size of one axis value map entry in `avar`: from and to coordinates.
const AVAR_MAPPING_SIZE: usize = 4;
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
