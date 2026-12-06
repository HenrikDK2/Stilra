use std::{cmp::Ordering, ops::Range};

/// Byte offset of the first table record in the OpenType table directory.
pub(crate) const TABLE_RECORDS_START: usize = 12;

/// Size of one table record: tag, checksum, offset, length.
const TABLE_RECORD_SIZE: usize = 16;

/// Bounds-checked big-endian reads used for all OpenType parsing.
///
/// Every read returns `None` when the requested bytes are out of range.
pub(crate) trait Read {
    fn u16(&self, at: usize) -> Option<u16>;
    fn i16(&self, at: usize) -> Option<i16>;
    fn u32(&self, at: usize) -> Option<u32>;

    /// The tail of `self` starting at the 16-bit offset stored at `at`.
    fn offset(&self, at: usize) -> Option<&[u8]>;
}

impl Read for [u8] {
    fn u16(&self, at: usize) -> Option<u16> {
        Some(u16::from_be_bytes(
            self.get(at..)?.get(..2)?.try_into().ok()?,
        ))
    }

    fn i16(&self, at: usize) -> Option<i16> {
        self.u16(at).map(|value| value as i16)
    }

    fn u32(&self, at: usize) -> Option<u32> {
        Some(u32::from_be_bytes(
            self.get(at..)?.get(..4)?.try_into().ok()?,
        ))
    }

    fn offset(&self, at: usize) -> Option<&[u8]> {
        self.get(self.u16(at)? as usize..)
    }
}

/// Find a table by tag with a binary search over the sorted table directory.
pub(crate) fn table<'a>(data: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    data.get(table_range(data, tag)?)
}

pub(crate) fn directory_size(data: &[u8]) -> Option<usize> {
    Some(TABLE_RECORDS_START + TABLE_RECORD_SIZE * data.u16(4)? as usize)
}

/// Finds a table's byte range from the header and directory alone.
pub(crate) fn table_range(data: &[u8], tag: &[u8; 4]) -> Option<Range<usize>> {
    let count = data.u16(4)? as usize;
    let records = data.get(TABLE_RECORDS_START..directory_size(data)?)?;

    let mut low = 0;
    let mut high = count;

    while low < high {
        let middle = (low + high) / 2;
        let record = &records[middle * TABLE_RECORD_SIZE..];

        match record[..4].cmp(tag) {
            Ordering::Less => low = middle + 1,
            Ordering::Greater => high = middle,
            Ordering::Equal => {
                let offset = record.u32(8)? as usize;
                let length = record.u32(12)? as usize;
                return Some(offset..offset.checked_add(length)?);
            }
        }
    }

    None
}
