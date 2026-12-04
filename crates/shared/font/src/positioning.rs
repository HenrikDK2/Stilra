use crate::{BinaryFirst, Font, Read};

fn coverage(table: &[u8], glyph: u16) -> Option<usize> {
    let count = table.u16(2)? as usize;
    match table.u16(0)? {
        1 => {
            let index = (0..count).binary_first(|i| table.u16(4 + i * 2).unwrap_or(0) >= glyph);
            (index < count && table.u16(4 + index * 2)? == glyph).then_some(index)
        }
        2 => {
            let index = (0..count).binary_first(|i| table.u16(6 + i * 6).unwrap_or(0) >= glyph);
            if index == count {
                return None;
            }
            let record = table.get(4 + index * 6..)?;
            Some(record.u16(4)? as usize + glyph.checked_sub(record.u16(0)?)? as usize)
        }
        _ => None,
    }
}

fn class(table: &[u8], glyph: u16) -> Option<usize> {
    match table.u16(0)? {
        1 => {
            let index = glyph.checked_sub(table.u16(2)?)?;
            if index >= table.u16(4)? {
                return None;
            }
            Some(table.u16(6 + 2 * index as usize)? as usize)
        }
        2 => {
            let count = table.u16(2)? as usize;
            let index = (0..count).binary_first(|i| table.u16(6 + i * 6).unwrap_or(0) >= glyph);
            if index == count || glyph < table.u16(4 + 6 * index)? {
                return None;
            }
            Some(table.u16(8 + 6 * index)? as usize)
        }
        _ => None,
    }
}

fn pair(table: &[u8], left: u16, right: u16) -> Option<i16> {
    let index = coverage(table.offset(2)?, left)?;
    let first = table.u16(4)?;
    let second = table.u16(6)?;
    let size = (first.count_ones() + second.count_ones()) as usize * 2;
    let data = match table.u16(0)? {
        1 => {
            if index >= table.u16(8)? as usize {
                return None;
            }
            let set = table.offset(10 + 2 * index)?;
            let n = set.u16(0)? as usize;
            let index = (0..n).binary_first(|i| set.u16(2 + i * (size + 2)).unwrap_or(0) >= right);
            let at = 2 + index * (size + 2);
            if index == n || set.u16(at)? != right {
                return None;
            }
            set.get(at + 2..)?
        }
        2 => {
            let row = class(table.offset(8)?, left).unwrap_or(0);
            let col = class(table.offset(10)?, right).unwrap_or(0);
            let cols = table.u16(14)? as usize;
            if row >= table.u16(12)? as usize || col >= cols {
                return None;
            }
            table.get(16 + (row * cols + col) * size..)?
        }
        _ => return None,
    };
    if first & 4 == 0 {
        Some(0)
    } else {
        data.i16((first & 3).count_ones() as usize * 2)
    }
}

pub(crate) fn lookups<'a>(table: &'a [u8], tag: &[u8; 4]) -> Option<Vec<&'a [u8]>> {
    let features = table.offset(6)?;
    let list = table.offset(8)?;
    let mut ids = Vec::new();
    for index in 0..features.u16(0)? as usize {
        let at = 2 + index * 6;
        if features.get(at..at + 4)? != tag {
            continue;
        }
        let feature = features.offset(at + 4)?;
        for j in 0..feature.u16(2)? as usize {
            let id = feature.u16(4 + 2 * j)? as usize;
            if !ids.contains(&id) {
                ids.push(id)
            }
        }
    }
    ids.sort_unstable();
    ids.into_iter().map(|id| list.offset(2 + 2 * id)).collect()
}

fn subtables<T>(
    lookup: &[u8],
    kind: u16,
    extension: u16,
    mut apply: impl FnMut(&[u8]) -> Option<T>,
) -> Option<T> {
    for index in 0..lookup.u16(4)? as usize {
        let mut table = lookup.offset(6 + 2 * index)?;
        let mut actual = lookup.u16(0)?;
        if actual == extension {
            actual = table.u16(2)?;
            table = table.get(table.u32(4)? as usize..)?;
        }
        if actual == kind
            && let Some(result) = apply(table)
        {
            return Some(result);
        }
    }
    None
}

pub(crate) fn tabular(lookups: &[&[u8]], mut glyph: u16) -> u16 {
    for lookup in lookups {
        if let Some(replacement) = subtables(lookup, 1, 7, |table| {
            let index = coverage(table.offset(2)?, glyph)?;
            match table.u16(0)? {
                1 => Some(glyph.wrapping_add(table.u16(4)?)),
                2 => table.u16(6 + 2 * index),
                _ => None,
            }
        }) {
            glyph = replacement
        }
    }
    glyph
}

impl Font {
    pub(crate) fn kern(&self, lookups: &[&[u8]], left: u16, right: u16) -> f32 {
        if !lookups.is_empty() {
            return lookups
                .iter()
                .filter_map(|lookup| subtables(lookup, 2, 9, |table| pair(table, left, right)))
                .map(f32::from)
                .sum();
        }
        self.legacy_kern(left, right).unwrap_or(0) as f32
    }

    fn legacy_kern(&self, left: u16, right: u16) -> Option<i16> {
        let kern = self.table(b"kern")?;
        let key = ((left as u32) << 16) | right as u32;
        let mut table = kern.get(4..)?;
        let mut sum = 0i16;
        for _ in 0..kern.u16(2)? {
            let flags = table.u16(4)?;
            if flags & 0xfff7 == 1 {
                let n = table.u16(6)? as usize;
                let index = (0..n).binary_first(|i| table.u32(14 + i * 6).unwrap_or(0) >= key);
                if index < n && table.u32(14 + index * 6)? == key {
                    let value = table.i16(18 + index * 6)?;
                    sum = if flags & 8 != 0 {
                        value
                    } else {
                        sum.saturating_add(value)
                    };
                }
            }
            table = table.get(table.u16(2)? as usize..)?;
        }
        Some(sum)
    }
}
