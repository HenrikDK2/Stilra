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
    let png = bytes.starts_with(PNG_SIGNATURE);
    let dimension = |byte: u8| if byte == 0 { 256 } else { usize::from(byte) };
    let size = (dimension(record[0]), dimension(record[1]));

    let depth = if let Some(chunks) = bytes.strip_prefix(PNG_SIGNATURE) {
        if preview::png_size(bytes).ok()? != size {
            return None;
        }

        png::icon_depth(chunks).ok()?
    } else {
        let dib = Dib::parse(bytes, true).ok()?;

        if (dib.width, dib.height) != size {
            return None;
        }

        dib.depth
    };

    Some(Entry {
        bytes,
        size,
        depth,
        png,
    })
}

fn best(bytes: &[u8]) -> Result<Entry<'_>, Error> {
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
    let entry = best(bytes)?;

    if let Some(chunks) = entry.bytes.strip_prefix(PNG_SIGNATURE) {
        png::decode(chunks)
    } else {
        Dib::parse(entry.bytes, true)?.decode(entry.bytes, None)
    }
}
