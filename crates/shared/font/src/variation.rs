use crate::{Font, Read};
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

pub(crate) fn fixed(t: &[u8], at: usize) -> Option<f32> {
    Some(t.i16(at)? as f32 / 16384.)
}

impl Font {
    pub(crate) fn coords(&self, weight: u16) -> Option<Vec<f32>> {
        let Some(fvar) = self.table(b"fvar") else {
            return Some(Vec::new());
        };
        let mut coords = Vec::new();
        let mut avar = self.table(b"avar").and_then(|a| a.get(8..));
        for i in 0..fvar.u16(8)? as usize {
            let axis = fvar.get(fvar.u16(4)? as usize + i * fvar.u16(10)? as usize..)?;
            let mut normalized = 0.;
            if axis.get(..4)? == b"wght" {
                let design_value = |p| Some(axis.u32(p)? as i32 as f32 / 65536.);
                let (min, default, max) = (design_value(4)?, design_value(8)?, design_value(12)?);
                let requested = (weight as f32).max(min).min(max);
                if requested < default {
                    normalized = (requested - default) / (default - min)
                } else if requested > default {
                    normalized = (requested - default) / (max - default)
                }
            }
            if let Some(map) = avar {
                let segments = map.u16(0)? as usize;
                for j in 1..segments {
                    let lower = fixed(map, 2 + 4 * (j - 1))?;
                    let upper = fixed(map, 2 + 4 * j)?;
                    if normalized >= lower && normalized <= upper && upper > lower {
                        let from = fixed(map, 4 + 4 * (j - 1))?;
                        let to = fixed(map, 4 + 4 * j)?;
                        normalized = from + (normalized - lower) * (to - from) / (upper - lower);
                        break;
                    }
                }
                avar = Some(map.get(2 + 4 * segments..)?);
            }
            coords.push(normalized);
        }
        Some(coords)
    }

    pub(crate) fn advance_units(&self, id: u16, coords: &[f32]) -> f32 {
        let base = self
            .table(b"hmtx")
            .and_then(|t| t.u16(4 * id.min(self.metrics - 1) as usize))
            .unwrap_or(0);
        base as f32 + self.hvar(id, coords).unwrap_or(0.)
    }

    fn hvar(&self, id: u16, coords: &[f32]) -> Option<f32> {
        let hvar = self.table(b"HVAR")?;
        let offset = hvar.u32(8)? as usize;
        let (outer, inner) = if offset == 0 {
            (0, id as usize)
        } else {
            let map = hvar.get(offset..)?;
            let format = *map.first()?;
            let flags = *map.get(1)?;
            let (region_count, start) = if format == 0 {
                (map.u16(2)? as usize, 4)
            } else {
                (map.u32(2)? as usize, 6)
            };
            let size = ((flags >> 4) & 3) as usize + 1;
            let at = start + (id as usize).min(region_count.checked_sub(1)?) * size;
            let mut entry = 0usize;
            for b in map.get(at..at + size)? {
                entry = (entry << 8) | *b as usize
            }
            let bits = (flags & 15) + 1;
            (entry >> bits, entry & ((1 << bits) - 1))
        };
        let store = hvar.get(hvar.u32(4)? as usize..)?;
        if outer >= store.u16(6)? as usize {
            return None;
        }
        let data = store.get(store.u32(8 + 4 * outer)? as usize..)?;
        let regions = store.get(store.u32(2)? as usize..)?;
        let axes = regions.u16(0)? as usize;
        if axes != coords.len() || inner >= data.u16(0)? as usize {
            return None;
        }
        let flags = data.u16(2)?;
        let long_words = flags >> 15;
        let wide_count = (flags & 0x7fff) as usize;
        let region_count = data.u16(4)? as usize;
        if wide_count > region_count {
            return None;
        }
        let mut at = 6 + 2 * region_count + inner * ((region_count + wide_count) << long_words);
        let mut sum = 0.;
        for j in 0..region_count {
            let region_index = data.u16(6 + j * 2)? as usize;
            let size = (1usize << long_words) * if j < wide_count { 2 } else { 1 };
            let delta = match size {
                4 => data.u32(at)? as i32,
                2 => data.i16(at)? as i32,
                _ => *data.get(at)? as i8 as i32,
            };
            at += size;
            let mut scalar = 1.;
            for (axis, &value) in coords.iter().enumerate() {
                let p = 4 + 6 * (region_index * axes + axis);
                scalar *= region(
                    value,
                    fixed(regions, p)?,
                    fixed(regions, p + 2)?,
                    fixed(regions, p + 4)?,
                );
            }
            sum += scalar * delta as f32;
        }
        Some(sum)
    }
}
