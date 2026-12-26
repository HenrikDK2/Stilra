use crate::{
    Error, Image, PNG_SIGNATURE,
    bmp::{Dib, dword, word},
    png, preview,
};

pub(super) const SIGNATURE: &[u8] = b"\0\0\x01\0";

struct Entry<'a> {
    bytes: &'a [u8],
    size: (usize, usize),
    depth: u16,
    png: bool,
}

fn inspect<'a>(file: &'a [u8], record: &[u8], directory_end: usize) -> Option<Entry<'a>> {
    let length = dword(record, 8).ok()? as usize;
    let start = dword(record, 12).ok()? as usize;
    let end = start.checked_add(length)?;
    let bytes = file.get(start..end).filter(|_| start >= directory_end)?;
    let dimension = |byte: u8| if byte == 0 { 256 } else { usize::from(byte) };
    let size = (dimension(record[0]), dimension(record[1]));
    resource(bytes).filter(|entry| entry.size == size)
}

fn resource(bytes: &[u8]) -> Option<Entry<'_>> {
    let png = bytes.starts_with(PNG_SIGNATURE);
    let (size, depth) = if png {
        (preview::png_size(bytes).ok()?, png::icon_depth(bytes).ok()?)
    } else {
        let dib = Dib::parse(bytes, true).ok()?;
        ((dib.width, dib.height), dib.depth)
    };
    if size.0 > 256 || size.1 > 256 {
        return None;
    }
    Some(Entry {
        bytes,
        size,
        depth,
        png,
    })
}

fn best(bytes: &[u8]) -> Result<Entry<'_>, Error> {
    #[cfg(test)]
    PARSES.with(|n| n.set(n.get() + 1));
    let count = usize::from(word(bytes, 4)?);
    let directory_end = 6 + count * 16;
    let directory = bytes
        .get(6..directory_end)
        .ok_or("truncated ICO directory")?;

    directory
        .as_chunks::<16>()
        .0
        .iter()
        .rev()
        .filter_map(|record| inspect(bytes, record, directory_end))
        .max_by_key(|entry| (entry.size.0 * entry.size.1, entry.depth, entry.png))
        .ok_or("missing supported ICO entry")
}

pub(super) fn size(bytes: &[u8]) -> Result<(usize, usize), Error> {
    Ok(best(bytes)?.size)
}

pub(super) fn decode(bytes: &[u8]) -> Result<Image, Error> {
    decode_entry(best(bytes)?)
}

/// A Windows RT_ICON is one ICO frame with no directory.
pub fn decode_resource(bytes: &[u8], limit: usize) -> Result<Image, Error> {
    let entry = resource(bytes).ok_or("unsupported icon resource")?;
    if crate::dimensions(entry.size.0, entry.size.1)? > limit {
        return Err("icon exceeds pixel limit");
    }
    decode_entry(entry)
}

fn decode_entry(entry: Entry<'_>) -> Result<Image, Error> {
    if entry.png {
        png::decode(entry.bytes)
    } else {
        Dib::parse(entry.bytes, true)?.decode(entry.bytes, None)
    }
}

pub(super) fn decode_within(bytes: &[u8], limit: usize) -> Result<Image, Error> {
    let entry = best(bytes)?;
    crate::check_limit(entry.size, limit)?;
    decode_entry(entry)
}

#[cfg(test)]
thread_local! {pub(super) static PARSES:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}
