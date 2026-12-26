//! Read a single bounded window of the ELF's read-only data, never its code or overlays.

use super::{Limits, Tile};
use std::{fs::File, os::unix::fs::FileExt, path::Path};
use stilra_image_encode::Png;

const WINDOW: usize = 512 << 10;
const ICON_BYTES: usize = 256 << 10;
const TABLE_BYTES: usize = 64 << 10;

pub(super) struct Elf {
    wide: bool,
    little: bool,
}

impl Elf {
    pub(super) fn parse(header: &[u8]) -> Option<Self> {
        if header.get(..4)? != b"\x7fELF" || header.get(6) != Some(&1) {
            return None;
        }
        let elf = Self {
            wide: match header[4] {
                1 => false,
                2 => true,
                _ => return None,
            },
            little: match header[5] {
                1 => true,
                2 => false,
                _ => return None,
            },
        };
        // Most modern applications are PIE (ET_DYN). Reject ordinary shared
        // libraries, relocatables, core dumps, and incomplete headers.
        let kind = elf.word(header, 16)?;
        let size = if elf.wide { 64 } else { 52 };
        (header.len() >= size
            && matches!(kind, 2 | 3)
            && elf.number(header.get(20..24)?) == 1
            && elf.address(header, 24)? != 0
            && elf.word(header, size - 12)? == size)
            .then_some(elf)
    }

    fn number(&self, bytes: &[u8]) -> u64 {
        let shift = |n: u64, b: &u8| (n << 8) | u64::from(*b);
        if self.little {
            bytes.iter().rev().fold(0, shift)
        } else {
            bytes.iter().fold(0, shift)
        }
    }

    fn word(&self, bytes: &[u8], at: usize) -> Option<usize> {
        Some(self.number(bytes.get(at..at + 2)?) as usize)
    }

    fn address(&self, bytes: &[u8], at: usize) -> Option<u64> {
        Some(self.number(bytes.get(at..at + if self.wide { 8 } else { 4 })?))
    }

    fn section(&self, record: &[u8]) -> Option<(u64, u64)> {
        let (offset, length) = if self.wide { (24, 32) } else { (16, 20) };
        Some((self.address(record, offset)?, self.address(record, length)?))
    }

    fn rodata(&self, header: &[u8], reader: &mut Reader<'_>) -> Option<Vec<u8>> {
        let (table, size, fields) = if self.wide {
            (40, 64, 58)
        } else {
            (32, 40, 46)
        };
        if self.word(header, fields)? != size {
            return None;
        }
        let count = self.word(header, fields + 2)?;
        let strings = self.word(header, fields + 4)?;
        let length = count * size;
        if strings == 0 || strings >= count || length > TABLE_BYTES {
            return None;
        }
        let sections = reader.read(self.address(header, table)?, length)?;
        let names = &sections[strings * size..][..size];
        if self.number(&names[4..8]) != 3 {
            return None;
        }
        let (offset, length) = self.section(names)?;
        if length > TABLE_BYTES as u64 {
            return None;
        }
        let names = reader.read(offset, length as usize)?;
        for section in sections.chunks_exact(size) {
            let name = self.number(&section[..4]) as usize;
            if self.number(&section[4..8]) != 1
                || self.address(section, 8)? & 7 != 2
                || !names
                    .get(name..)
                    .is_some_and(|s| s.starts_with(b".rodata\0"))
            {
                continue;
            }
            let (offset, length) = self.section(section)?;
            if offset.checked_add(length)? > reader.length {
                return None;
            }
            return reader.read(offset, length.min(WINDOW as u64) as usize);
        }
        None
    }

    pub(super) fn icon(
        &self,
        header: &[u8],
        path: &Path,
        mut reader: Reader<'_>,
        size: (usize, usize),
        limits: Limits,
    ) -> Option<Tile> {
        let data = self.rodata(header, &mut reader)?;
        let bytes = candidate(&data, path.file_name()?.as_encoded_bytes())?;
        if (reader.cancelled)() {
            return None;
        }
        let tile = Tile::decode_icon_resource(bytes, size, limits.pixels).ok()?;
        tile.pixels
            .iter()
            .any(|pixel| *pixel >> 24 != 0)
            .then_some(tile)
    }
}

pub(super) struct Reader<'a> {
    pub file: &'a File,
    pub length: u64,
    pub budget: u64,
    pub cancelled: &'a dyn Fn() -> bool,
}

impl Reader<'_> {
    fn read(&mut self, offset: u64, len: usize) -> Option<Vec<u8>> {
        self.budget = self.budget.checked_sub(len as u64)?;
        if offset.checked_add(len as u64)? > self.length {
            return None;
        }
        let mut bytes = vec![0; len];
        let mut pos = offset;
        for chunk in bytes.chunks_mut(128 << 10) {
            if (self.cancelled)() {
                return None;
            }
            self.file.read_exact_at(chunk, pos).ok()?;
            pos += chunk.len() as u64;
        }
        Some(bytes)
    }
}

// Some toolkits store the window title and its PNG consecutively. Match the
// complete filename, allowing words separated by spaces, dashes or underscores.
fn title(prefix: &[u8], name: &[u8]) -> bool {
    if name.len() < 4 || !name.is_ascii() || prefix.len() < name.len() {
        return false;
    }
    let (before, label) = prefix.split_at(prefix.len() - name.len());
    let normalize = |b: u8| {
        if matches!(b, b'-' | b'_') {
            b' '
        } else {
            b.to_ascii_lowercase()
        }
    };
    !before.last().is_some_and(u8::is_ascii_alphanumeric)
        && label
            .iter()
            .copied()
            .map(normalize)
            .eq(name.iter().copied().map(normalize))
}

fn candidate<'a>(data: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    let mut matched = None;
    let mut offset = 0;
    let mut seen = 0;
    while let Some(index) = data[offset..].iter().position(|&b| b == 0x89) {
        let start = offset + index;
        offset = start + 1;
        let bytes = &data[start..];
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
            continue;
        }
        seen += 1;
        if seen > 16 {
            return None;
        }
        let side = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
        if !matches!(side, 32 | 48 | 64 | 96 | 128 | 256)
            || bytes.get(16..20)? != bytes.get(20..24)?
            || !title(&data[..start], name)
        {
            continue;
        }
        let png = Png::checked_prefix(&bytes[..bytes.len().min(ICON_BYTES)])?;
        if matched.replace(png).is_some() {
            return None;
        }
        offset = start + png.len();
    }
    matched
}
