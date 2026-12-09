//! Embedded program icons of Windows PE files (`.exe`, `.dll`).
//!
//! Threat model: the file is hostile. Parsing is a fixed-depth walk of the
//! resource tree (type, name, language) with no recursion, so cyclic or
//! self-referencing directories cannot loop. Every offset is bounds-checked
//! against the file and its section, entry counts are capped, and all reads go
//! through one byte budget, so a huge or lying header cannot make the parse
//! read, allocate or iterate without limit. The output is a one-entry ICO that
//! the normal image decoder (PNG or DIB with AND mask) validates; the whole
//! file is never loaded.

use std::{fs::File, os::unix::fs::FileExt, path::Path};

const BUDGET: u64 = 4 << 20;
const MAX_SECTIONS: usize = 96;
const MAX_DIR_ENTRIES: usize = 256;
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
}

impl Reader<'_> {
    fn read(&mut self, offset: u64, count: usize) -> Option<Vec<u8>> {
        let end = offset.checked_add(count as u64)?;
        let cost = count as u64;

        if end > self.length || cost > self.budget {
            return None;
        }

        self.budget -= cost;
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
}

impl Resources {
    fn locate(reader: &mut Reader<'_>) -> Option<Self> {
        let dos = reader.read(0, 64)?;

        if !dos.starts_with(b"MZ") {
            return None;
        }

        let pe = u64::from(u32_at(&dos, 60)?);
        let header = reader.read(pe, 24)?;

        if !header.starts_with(b"PE\0\0") {
            return None;
        }

        let sections = usize::from(u16_at(&header, 6)?);
        let optional_size = usize::from(u16_at(&header, 20)?);

        if sections == 0 || sections > MAX_SECTIONS || optional_size > 4096 {
            return None;
        }

        let optional = reader.read(pe + 24, optional_size)?;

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
                    span: u32_at(row, 8)?.max(u32_at(row, 16)?),
                    virtual_address: u32_at(row, 12)?,
                    raw_pointer: u32_at(row, 20)?,
                })
            })
            .collect();
        let mut found = Self {
            offset: 0,
            length: u64::from(size).min(MAX_RESOURCE_BYTES),
            sections,
        };

        found.offset = found.file_offset(rva, 1)?;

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
    /// (id, offset); named entries are skipped.
    fn directory(&self, reader: &mut Reader<'_>, at: u32) -> Option<Vec<(u32, u32)>> {
        let start = u64::from(at);

        if start + 16 > self.length {
            return None;
        }

        let head = reader.read(self.offset.checked_add(start)?, 16)?;
        let named = usize::from(u16_at(&head, 12)?);
        let ids = usize::from(u16_at(&head, 14)?);
        let total = named + ids;

        if total > MAX_DIR_ENTRIES || start + 16 + total as u64 * 8 > self.length {
            return None;
        }

        let rows = reader.read(self.offset + start + 16, total * 8)?;

        Some(
            rows.as_chunks::<8>()
                .0
                .iter()
                .skip(named)
                .filter_map(|row| Some((u32_at(row, 0)?, u32_at(row, 4)?)))
                .collect(),
        )
    }

    /// First leaf data of a resource: type id, then the lowest name id (or the
    /// given one), then the first language.
    fn leaf(
        &self,
        reader: &mut Reader<'_>,
        kind: u32,
        name: Option<u32>,
    ) -> Option<(u32, Vec<u8>)> {
        let sub = |offset: u32| (offset & 0x8000_0000 != 0).then_some(offset & 0x7fff_ffff);
        let types = self.directory(reader, 0)?;
        let by_type = sub(types.iter().find(|(id, _)| *id == kind)?.1)?;
        let names = self.directory(reader, by_type)?;
        let (id, by_name) = names
            .iter()
            .filter(|(id, _)| name.is_none_or(|wanted| wanted == *id))
            .min_by_key(|(id, _)| *id)
            .copied()?;
        let languages = self.directory(reader, sub(by_name)?)?;
        let data_at = u64::from(languages.first()?.1);

        if data_at & 0x8000_0000 != 0 || data_at + 16 > self.length {
            return None;
        }

        let entry = reader.read(self.offset + data_at, 16)?;
        let size = u32_at(&entry, 4)?;

        if size == 0 || size as usize > MAX_ICON_BYTES {
            return None;
        }

        let file_at = self.file_offset(u32_at(&entry, 0)?, size)?;

        Some((id, reader.read(file_at, size as usize)?))
    }
}

struct Candidate {
    id: u16,
    side: usize,
    depth: u16,
    head: [u8; 8],
}

/// Prefers the smallest side that is at least `wanted`, else the largest, then
/// the deepest colour.
fn best(group: &[u8], wanted: usize) -> Option<Candidate> {
    if u16_at(group, 0)? != 0 || u16_at(group, 2)? != 1 {
        return None;
    }

    let count = usize::from(u16_at(group, 4)?).min(MAX_GROUP_ENTRIES);

    group
        .get(6..)?
        .as_chunks::<14>()
        .0
        .iter()
        .take(count)
        .filter_map(|row| {
            let side = |byte: u8| if byte == 0 { 256 } else { usize::from(byte) };
            Some(Candidate {
                id: u16_at(row, 12)?,
                side: side(row[0]).max(side(row[1])),
                depth: u16_at(row, 6)?,
                head: row[..8].try_into().ok()?,
            })
        })
        .min_by_key(|candidate| {
            (
                candidate.side < wanted,
                if candidate.side >= wanted {
                    candidate.side
                } else {
                    usize::MAX - candidate.side
                },
                std::cmp::Reverse(candidate.depth),
            )
        })
}

/// A single-image ICO built from the file's best embedded icon for `wanted`
/// pixels, or `None` when there is no usable one.
pub fn read_icon(file: &File, wanted: usize) -> Option<Vec<u8>> {
    let mut reader = Reader {
        file,
        length: file.metadata().ok()?.len(),
        budget: BUDGET,
    };

    let resources = Resources::locate(&mut reader)?;
    let (_, group) = resources.leaf(&mut reader, RT_GROUP_ICON, None)?;
    let candidate = best(&group, wanted)?;
    let (_, image) = resources.leaf(&mut reader, RT_ICON, Some(u32::from(candidate.id)))?;
    let mut ico = Vec::with_capacity(22 + image.len());

    ico.extend_from_slice(&[0, 0, 1, 0, 1, 0]);
    ico.extend_from_slice(&candidate.head);
    ico.extend_from_slice(&(image.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(&image);

    Some(ico)
}
