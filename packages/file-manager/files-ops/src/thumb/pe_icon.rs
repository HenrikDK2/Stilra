//! Embedded program icons of Windows PE files (`.exe`, `.dll`).
//!
//! Threat model: the file is hostile. Parsing is a fixed-depth walk of the
//! resource tree (type, name, language) with no recursion, so cyclic or
//! self-referencing directories cannot loop. Every offset is bounds-checked
//! against the file and its section, entry counts are capped, and all reads go
//! through one byte budget, so a huge or lying header cannot make the parse
//! read, allocate or iterate without limit. The ICO decoder validates each PNG or DIB
//! frame directly, without loading the program.

use std::{fs::File, os::unix::fs::FileExt, path::Path};

mod selection;
#[cfg(test)]
mod tests;

pub(super) use selection::read_icon;

const BUDGET: u64 = 4 << 20;
const MAX_SECTIONS: usize = 96;
const MAX_DIR_ENTRIES: usize = 4096;
const MAX_GROUP_ENTRIES: usize = 64;
const MAX_ICON_BYTES: usize = 1 << 20;
const MAX_RESOURCE_BYTES: u64 = 256 << 20;
const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;

/// Names that may carry an embedded program icon.
pub fn is_pe_name(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        ["exe", "dll"].iter().any(|name| {
            extension
                .as_encoded_bytes()
                .eq_ignore_ascii_case(name.as_bytes())
        })
    })
}

struct Reader<'a> {
    file: &'a File,
    length: u64,
    budget: u64,
    cancelled: &'a dyn Fn() -> bool,
}

impl Reader<'_> {
    fn charge(&mut self, offset: u64, count: usize) -> Option<()> {
        let cost = count as u64;
        if offset.checked_add(cost)? > self.length || cost > self.budget || (self.cancelled)() {
            return None;
        }
        self.budget -= cost;
        Some(())
    }

    fn header<const N: usize>(&mut self, offset: u64) -> Option<[u8; N]> {
        self.charge(offset, N)?;
        let mut bytes = [0; N];
        self.file.read_exact_at(&mut bytes, offset).ok()?;
        Some(bytes)
    }

    fn read(&mut self, offset: u64, count: usize) -> Option<Vec<u8>> {
        self.charge(offset, count)?;
        let mut bytes = vec![0; count];
        self.file.read_exact_at(&mut bytes, offset).ok()?;
        Some(bytes)
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

struct Section {
    virtual_address: u32,
    span: u32,
    raw_pointer: u32,
}

/// Resource tree location: its file offset and byte length.
struct Resources {
    offset: u64,
    length: u64,
    sections: Vec<Section>,
    prefix: Vec<u8>,
}

impl Resources {
    fn locate(reader: &mut Reader<'_>) -> Option<Self> {
        let dos = reader.header::<64>(0)?;

        if !dos.starts_with(b"MZ") {
            return None;
        }

        let pe = u64::from(u32_at(&dos, 60)?);
        let header = reader.header::<24>(pe)?;

        if !header.starts_with(b"PE\0\0") {
            return None;
        }

        let sections = usize::from(u16_at(&header, 6)?);
        let optional_size = usize::from(u16_at(&header, 20)?);

        if sections == 0 || sections > MAX_SECTIONS || optional_size > 4096 {
            return None;
        }

        let optional = reader.read(pe + 24, optional_size.min(136))?;

        let directories = match u16_at(&optional, 0)? {
            0x10b => 96,
            0x20b => 112,
            _ => return None,
        };

        let count = u32_at(&optional, directories - 4)?;

        if count < 3 || directories + 3 * 8 > optional.len() {
            return None;
        }

        let rva = u32_at(&optional, directories + 16)?;
        let size = u32_at(&optional, directories + 20)?;

        if rva == 0 || size < 16 {
            return None;
        }

        let table = reader.read(pe + 24 + optional_size as u64, sections * 40)?;
        let sections: Vec<Section> = table
            .as_chunks::<40>()
            .0
            .iter()
            .filter_map(|row| {
                Some(Section {
                    span: u32_at(row, 16)?,
                    virtual_address: u32_at(row, 12)?,
                    raw_pointer: u32_at(row, 20)?,
                })
            })
            .collect();
        let mut found = Self {
            offset: 0,
            length: u64::from(size).min(MAX_RESOURCE_BYTES),
            sections,
            prefix: Vec::new(),
        };

        let section = found.sections.iter().find(|section| {
            rva.checked_sub(section.virtual_address)
                .is_some_and(|delta| delta < section.span)
        })?;
        let delta = rva - section.virtual_address;
        found.offset = u64::from(section.raw_pointer) + u64::from(delta);
        found.length = found.length.min(u64::from(section.span - delta));

        // The root and the first few name directories are adjacent in most
        // programs. Keep one small, budgeted prefix for this lookup only.
        let n = found
            .length
            .min(reader.length.checked_sub(found.offset)?)
            .min(192);
        found.prefix = reader.read(found.offset, n as usize)?;
        Some(found)
    }

    /// File offset of `rva`, if `size` bytes from it stay inside one section.
    fn file_offset(&self, rva: u32, size: u32) -> Option<u64> {
        let end = rva.checked_add(size)?;

        self.sections.iter().find_map(|section| {
            let section_end = section.virtual_address.checked_add(section.span)?;

            (rva >= section.virtual_address && end <= section_end)
                .then(|| u64::from(section.raw_pointer) + u64::from(rva - section.virtual_address))
        })
    }

    /// Entries of the directory at `at` (relative to the resource base) as
    /// (name or numeric ID, offset). Named groups need no string decoding.
    fn directory(&self, reader: &mut Reader<'_>, at: u32) -> Option<Vec<(u32, u32)>> {
        let start = u64::from(at);

        // A nonempty directory starts with a 16-byte header and one row.
        // Language and single-icon directories need just this one read.
        if start + 24 > self.length {
            return None;
        }
        let offset = self.offset.checked_add(start)?;
        let header;
        let head = if let Some(bytes) = self.prefix.get(at as usize..at as usize + 24) {
            bytes
        } else {
            header = reader.header::<24>(offset)?;
            &header
        };
        let named = usize::from(u16_at(head, 12)?);
        let ids = usize::from(u16_at(head, 14)?);
        let total = named + ids;
        if total == 0 || total > MAX_DIR_ENTRIES || start + 16 + total as u64 * 8 > self.length {
            return None;
        }

        let mut rows = Vec::with_capacity(total);
        rows.push((u32_at(head, 16)?, u32_at(head, 20)?));
        if total > 1 {
            let temp;
            let pos = at as usize + 24;
            let count = (total - 1) * 8;
            let tail = if let Some(bytes) = self.prefix.get(pos..pos + count) {
                bytes
            } else {
                temp = reader.read(offset + 24, count)?;
                &temp
            };
            for row in tail.as_chunks::<8>().0 {
                rows.push((u32_at(row, 0)?, u32_at(row, 4)?));
            }
        }
        Some(rows)
    }

    fn children(&self, reader: &mut Reader<'_>, offset: u32) -> Option<Vec<(u32, u32)>> {
        (offset & 0x8000_0000 != 0).then_some(())?;
        self.directory(reader, offset & 0x7fff_ffff)
    }

    fn leaf(&self, reader: &mut Reader<'_>, offset: u32, kind: u32, limit: u64) -> Option<Vec<u8>> {
        let data_at = u64::from(offset);
        if data_at & 0x8000_0000 != 0 || data_at + 16 > self.length {
            return None;
        }

        let entry = reader.header::<16>(self.offset + data_at)?;
        let size = u32_at(&entry, 4)?;

        if size == 0 || size as usize > MAX_ICON_BYTES {
            return None;
        }

        let file_at = self.file_offset(u32_at(&entry, 0)?, size)?;

        if file_at.checked_add(u64::from(size))? > reader.length {
            return None;
        }
        let count = if kind == RT_GROUP_ICON {
            (size as usize).min(6 + MAX_GROUP_ENTRIES * 14)
        } else if u64::from(size) <= limit {
            size as usize
        } else {
            return None;
        };
        reader.read(file_at, count)
    }
}
