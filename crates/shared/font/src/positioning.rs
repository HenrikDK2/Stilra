use crate::{BinaryFirst, Font, Read};

/// GSUB single substitution lookup type.
const GSUB_SINGLE: u16 = 1;

/// GSUB extension lookup type.
const GSUB_EXTENSION: u16 = 7;

/// GPOS pair adjustment lookup type.
const GPOS_PAIR: u16 = 2;

/// GPOS extension lookup type.
const GPOS_EXTENSION: u16 = 9;

/// Value record fields for horizontal and vertical placement.
const VALUE_PLACEMENT: u16 = 0x0003;

/// Value record field for horizontal advance.
const VALUE_X_ADVANCE: u16 = 0x0004;

/// Size of one range record in coverage and class definition tables.
const RANGE_RECORD_SIZE: usize = 6;

/// Size of one feature record: tag and offset.
const FEATURE_RECORD_SIZE: usize = 6;

/// Legacy `kern` coverage bits that must equal horizontal format 0.
const KERN_FORMAT_MASK: u16 = 0xfff7;

/// Legacy `kern` coverage value for a horizontal format 0 subtable.
const KERN_HORIZONTAL_FORMAT_0: u16 = 0x0001;

/// Legacy `kern` coverage flag: this subtable's value replaces the sum so far.
const KERN_OVERRIDE: u16 = 0x0008;

/// Size of one legacy `kern` pair: left, right and value.
const KERN_PAIR_SIZE: usize = 6;

/// Byte offset of the first pair in a legacy `kern` format 0 subtable.
const KERN_PAIRS_START: usize = 14;

/// Coverage index of a glyph, if the coverage table lists it.
fn coverage(table: &[u8], glyph: u16) -> Option<usize> {
    let count = table.u16(2)? as usize;

    match table.u16(0)? {
        // Sorted glyph array.
        1 => {
            let index = (0..count).binary_first(|i| table.u16(4 + i * 2).unwrap_or(0) >= glyph);
            (index < count && table.u16(4 + index * 2)? == glyph).then_some(index)
        }
        // Sorted ranges of start glyph, end glyph and start coverage index.
        2 => {
            let index = (0..count).binary_first(|i| {
                let end_glyph = table.u16(6 + i * RANGE_RECORD_SIZE).unwrap_or(0);
                end_glyph >= glyph
            });

            if index == count {
                return None;
            }

            let record = table.get(4 + index * RANGE_RECORD_SIZE..)?;
            let start_glyph = record.u16(0)?;
            let start_index = record.u16(4)? as usize;
            Some(start_index + glyph.checked_sub(start_glyph)? as usize)
        }
        _ => None,
    }
}

/// Class of a glyph in a class definition table, if it is assigned one.
fn class(table: &[u8], glyph: u16) -> Option<usize> {
    match table.u16(0)? {
        // Class array for a contiguous glyph range.
        1 => {
            let index = glyph.checked_sub(table.u16(2)?)?;

            if index >= table.u16(4)? {
                return None;
            }

            Some(table.u16(6 + 2 * index as usize)? as usize)
        }
        // Sorted ranges of start glyph, end glyph and class.
        2 => {
            let count = table.u16(2)? as usize;
            let index = (0..count).binary_first(|i| {
                let end_glyph = table.u16(6 + i * RANGE_RECORD_SIZE).unwrap_or(0);
                end_glyph >= glyph
            });

            if index == count || glyph < table.u16(4 + RANGE_RECORD_SIZE * index)? {
                return None;
            }

            Some(table.u16(8 + RANGE_RECORD_SIZE * index)? as usize)
        }
        _ => None,
    }
}

/// Horizontal advance adjustment of the first glyph in a pair adjustment subtable.
fn pair(table: &[u8], left: u16, right: u16) -> Option<i16> {
    let index = coverage(table.offset(2)?, left)?;
    let first_format = table.u16(4)?;
    let second_format = table.u16(6)?;
    let records_size = (first_format.count_ones() + second_format.count_ones()) as usize * 2;

    let first_record = match table.u16(0)? {
        1 => glyph_pair_record(table, index, right, records_size)?,
        2 => class_pair_record(table, left, right, records_size)?,
        _ => return None,
    };

    if first_format & VALUE_X_ADVANCE == 0 {
        Some(0)
    } else {
        let placement_size = (first_format & VALUE_PLACEMENT).count_ones() as usize * 2;
        first_record.i16(placement_size)
    }
}

/// Value records for a specific glyph pair, from format 1 pair sets.
fn glyph_pair_record(
    table: &[u8],
    coverage_index: usize,
    right: u16,
    records_size: usize,
) -> Option<&[u8]> {
    if coverage_index >= table.u16(8)? as usize {
        return None;
    }

    // Each pair value record holds the second glyph and both value records.
    let set = table.offset(10 + 2 * coverage_index)?;
    let pair_count = set.u16(0)? as usize;
    let pair_record_size = records_size + 2;
    let index = (0..pair_count).binary_first(|i| {
        let second_glyph = set.u16(2 + i * pair_record_size).unwrap_or(0);
        second_glyph >= right
    });
    let at = 2 + index * pair_record_size;

    if index == pair_count || set.u16(at)? != right {
        return None;
    }

    set.get(at + 2..)
}

/// Value records for a pair of glyph classes, from a format 2 class matrix.
fn class_pair_record(table: &[u8], left: u16, right: u16, records_size: usize) -> Option<&[u8]> {
    let row = class(table.offset(8)?, left).unwrap_or(0);
    let column = class(table.offset(10)?, right).unwrap_or(0);
    let columns = table.u16(14)? as usize;

    if row >= table.u16(12)? as usize || column >= columns {
        return None;
    }

    table.get(16 + (row * columns + column) * records_size..)
}

/// Sorted, deduplicated lookups of every feature with `tag` in a GSUB or GPOS table.
pub(crate) fn lookups<'a>(table: &'a [u8], tag: &[u8; 4]) -> Option<Vec<&'a [u8]>> {
    let features = table.offset(6)?;
    let list = table.offset(8)?;

    let mut ids = Vec::new();

    for index in 0..features.u16(0)? as usize {
        let at = 2 + index * FEATURE_RECORD_SIZE;

        if features.get(at..at + 4)? != tag {
            continue;
        }

        let feature = features.offset(at + 4)?;

        for lookup in 0..feature.u16(2)? as usize {
            let id = feature.u16(4 + 2 * lookup)? as usize;

            if !ids.contains(&id) {
                ids.push(id)
            }
        }
    }

    ids.sort_unstable();

    ids.into_iter().map(|id| list.offset(2 + 2 * id)).collect()
}

/// First result of `apply` over the lookup's subtables of type `kind`,
/// following extension subtables.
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

/// Apply single substitutions, used for tabular digit forms.
pub(crate) fn tabular(lookups: &[&[u8]], mut glyph: u16) -> u16 {
    for lookup in lookups {
        let substitution = subtables(lookup, GSUB_SINGLE, GSUB_EXTENSION, |table| {
            let index = coverage(table.offset(2)?, glyph)?;

            match table.u16(0)? {
                // Constant glyph id delta.
                1 => Some(glyph.wrapping_add(table.u16(4)?)),
                // Substitute glyph array indexed by coverage.
                2 => table.u16(6 + 2 * index),
                _ => None,
            }
        });

        if let Some(replacement) = substitution {
            glyph = replacement
        }
    }

    glyph
}

impl Font {
    /// Kerning between two glyphs in font units, from GPOS lookups when the
    /// font has any, else from the legacy `kern` table.
    pub(crate) fn kern(&self, lookups: &[&[u8]], left: u16, right: u16) -> f32 {
        if !lookups.is_empty() {
            return lookups
                .iter()
                .filter_map(|lookup| {
                    subtables(lookup, GPOS_PAIR, GPOS_EXTENSION, |table| {
                        pair(table, left, right)
                    })
                })
                .map(f32::from)
                .sum();
        }

        self.legacy_kern(left, right).unwrap_or(0) as f32
    }

    fn legacy_kern(&self, left: u16, right: u16) -> Option<i16> {
        let kern = self.table(b"kern")?;
        let key = ((left as u32) << 16) | right as u32;
        let mut subtable = kern.get(4..)?;
        let mut sum = 0i16;

        for _ in 0..kern.u16(2)? {
            let coverage = subtable.u16(4)?;

            if coverage & KERN_FORMAT_MASK == KERN_HORIZONTAL_FORMAT_0
                && let Some(value) = legacy_pair_value(subtable, key)?
            {
                sum = if coverage & KERN_OVERRIDE != 0 {
                    value
                } else {
                    sum.saturating_add(value)
                };
            }

            subtable = subtable.get(subtable.u16(2)? as usize..)?;
        }

        Some(sum)
    }
}

/// Value of a pair in a legacy format 0 subtable.
///
/// The outer `None` reports a malformed subtable; the inner one an absent pair.
fn legacy_pair_value(subtable: &[u8], key: u32) -> Option<Option<i16>> {
    let pair_count = subtable.u16(6)? as usize;
    let pair_at = |index: usize| KERN_PAIRS_START + index * KERN_PAIR_SIZE;

    // Pairs are sorted by the left and right glyph combined into one key.
    let index = (0..pair_count).binary_first(|i| subtable.u32(pair_at(i)).unwrap_or(0) >= key);

    if index < pair_count && subtable.u32(pair_at(index))? == key {
        return Some(Some(subtable.i16(pair_at(index) + 4)?));
    }

    Some(None)
}
