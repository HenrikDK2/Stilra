pub(crate) trait Read {
    fn u16(&self, at: usize) -> Option<u16>;
    fn i16(&self, at: usize) -> Option<i16>;
    fn u32(&self, at: usize) -> Option<u32>;
    fn offset(&self, at: usize) -> Option<&[u8]>;
}

impl Read for [u8] {
    fn u16(&self, at: usize) -> Option<u16> {
        Some(u16::from_be_bytes(
            self.get(at..)?.get(..2)?.try_into().ok()?,
        ))
    }

    fn i16(&self, at: usize) -> Option<i16> {
        self.u16(at).map(|v| v as i16)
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

pub(crate) fn table<'a>(data: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    let count = data.u16(4)? as usize;
    let entries = data.get(12..12 + 16 * count)?;
    let mut lo = 0;
    let mut hi = count;
    while lo < hi {
        let mid = (lo + hi) / 2;
        let record = &entries[mid * 16..];
        match record[..4].cmp(tag) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
            std::cmp::Ordering::Equal => {
                return data
                    .get(record.u32(8)? as usize..)?
                    .get(..record.u32(12)? as usize);
            }
        }
    }
    None
}
