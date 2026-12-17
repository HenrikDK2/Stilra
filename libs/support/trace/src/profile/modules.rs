//! Identity of the binaries a capture ran: the module table shared by every dump.
//!
//! Each module records its load base, the start of its executable mapping and the ELF
//! `NT_GNU_BUILD_ID`, so offline symbolization can pick the binary that really ran
//! instead of whatever file now sits at the same path.
use super::json_string;
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

const PT_NOTE: u32 = 4;
const NT_GNU_BUILD_ID: u32 = 3;
const MAX_HEADERS: usize = 256;
const MAX_NOTES: usize = 64 * 1024;

/// One mapping of a process, from `/proc/<pid>/maps` or `smaps`.
pub struct Mapping<'a> {
    pub start: u64,
    pub end: u64,
    pub offset: u64,
    pub executable: bool,
    pub path: &'a str,
}

fn le<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    le(bytes, at).map(u16::from_le_bytes)
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    le(bytes, at).map(u32::from_le_bytes)
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    le(bytes, at).map(u64::from_le_bytes)
}

/// The GNU build id inside the contents of one `PT_NOTE` segment.
fn build_id_in_notes(notes: &[u8]) -> Option<String> {
    let mut at = 0;

    while at + 12 <= notes.len() {
        let name_size = usize::try_from(u32_at(notes, at)?).ok()?;
        let desc_size = usize::try_from(u32_at(notes, at + 4)?).ok()?;
        let kind = u32_at(notes, at + 8)?;
        let name = at + 12;
        let desc = name.checked_add(name_size.next_multiple_of(4))?;
        let end = desc.checked_add(desc_size.next_multiple_of(4))?;

        if kind == NT_GNU_BUILD_ID && notes.get(name..name + name_size)? == b"GNU\0" {
            let id = notes.get(desc..desc.checked_add(desc_size)?)?;

            let mut text = String::with_capacity(id.len() * 2);

            for byte in id {
                let _ = write!(text, "{byte:02x}");
            }

            return Some(text);
        }

        at = end;
    }

    None
}

/// The ELF `NT_GNU_BUILD_ID` of a 64-bit little-endian file, read from its note segments.
pub fn elf_build_id(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut header = [0_u8; 64];
    file.read_exact(&mut header).ok()?;

    if header[..4] != *b"\x7fELF" || header[4] != 2 || header[5] != 1 {
        return None;
    }

    let table = u64_at(&header, 0x20)?;
    let size = usize::from(u16_at(&header, 0x36)?);
    let count = usize::from(u16_at(&header, 0x38)?).min(MAX_HEADERS);

    if size < 56 {
        return None;
    }

    let mut headers = vec![0_u8; size * count];
    file.seek(SeekFrom::Start(table)).ok()?;
    file.read_exact(&mut headers).ok()?;

    for entry in headers.chunks_exact(size) {
        let (kind, offset, length) = (u32_at(entry, 0)?, u64_at(entry, 8)?, u64_at(entry, 32)?);

        if kind != PT_NOTE || length > MAX_NOTES as u64 {
            continue;
        }

        let mut notes = vec![0_u8; usize::try_from(length).ok()?];
        file.seek(SeekFrom::Start(offset)).ok()?;
        file.read_exact(&mut notes).ok()?;

        if let Some(id) = build_id_in_notes(&notes) {
            return Some(id);
        }
    }

    None
}

/// `{path: build id}` of every file-backed executable mapping, for sample stores that keep
/// their own map table.
pub fn write_build_ids<'a>(
    out: &mut impl Write,
    paths: impl Iterator<Item = &'a str>,
) -> io::Result<()> {
    let mut found: BTreeMap<&str, String> = BTreeMap::new();

    for path in paths {
        if !found.contains_key(path)
            && let Some(id) = elf_build_id(Path::new(path))
        {
            found.insert(path, id);
        }
    }

    for (position, (path, id)) in found.iter().enumerate() {
        if position != 0 {
            out.write_all(b",")?;
        }

        json_string(out, path)?;
        write!(out, r#":"{id}""#)?;
    }

    Ok(())
}

/// Comma-separated `{"path","base","end","exec_base","build_id"?}` rows, one per mapped file.
///
/// `base` is the offset-0 mapping (the load base); `exec_base` is the lowest executable
/// mapping, which a stripped or relocated copy must also match.
pub fn write_modules<'a>(
    out: &mut impl Write,
    mappings: impl Iterator<Item = Mapping<'a>>,
) -> io::Result<()> {
    let mut modules: BTreeMap<&str, (u64, u64, u64)> = BTreeMap::new();

    for map in mappings.filter(|map| map.path.starts_with('/')) {
        let entry = modules.entry(map.path).or_insert((u64::MAX, 0, u64::MAX));

        if map.offset == 0 {
            entry.0 = entry.0.min(map.start);
        }

        if map.executable {
            entry.2 = entry.2.min(map.start);
        }

        entry.1 = entry.1.max(map.end);
    }

    modules.retain(|_, (base, _, _)| *base != u64::MAX);

    for (position, (path, (base, end, exec))) in modules.iter().enumerate() {
        if position != 0 {
            out.write_all(b",")?;
        }

        out.write_all(br#"{"path":"#)?;
        json_string(out, path)?;
        write!(out, r#","base":"{base:#x}","end":"{end:#x}""#)?;

        if *exec != u64::MAX {
            write!(out, r#","exec_base":"{exec:#x}""#)?;
        }

        if let Some(id) = elf_build_id(Path::new(path)) {
            write!(out, r#","build_id":"{id}""#)?;
        }

        out.write_all(b"}")?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 64-bit little-endian ELF with one `PT_NOTE` holding a GNU build id.
    fn elf_with_build_id(id: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0_u8; 64];
        bytes[..4].copy_from_slice(b"\x7fELF");
        bytes[4] = 2;
        bytes[5] = 1;
        bytes[0x20..0x28].copy_from_slice(&64_u64.to_le_bytes());
        bytes[0x36..0x38].copy_from_slice(&56_u16.to_le_bytes());
        bytes[0x38..0x3a].copy_from_slice(&1_u16.to_le_bytes());
        let mut notes = Vec::new();
        notes.extend(4_u32.to_le_bytes());
        notes.extend((id.len() as u32).to_le_bytes());
        notes.extend(NT_GNU_BUILD_ID.to_le_bytes());
        notes.extend(b"GNU\0");
        notes.extend(id);
        let mut header = vec![0_u8; 56];
        header[..4].copy_from_slice(&PT_NOTE.to_le_bytes());
        header[8..16].copy_from_slice(&120_u64.to_le_bytes());
        header[32..40].copy_from_slice(&(notes.len() as u64).to_le_bytes());
        bytes.extend(header);
        bytes.extend(notes);
        bytes
    }

    #[test]
    fn modules_record_the_build_id_and_executable_base_of_each_binary() {
        let dir = std::env::temp_dir().join(format!("stilra-modules-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let binary = dir.join("stilra-wm");
        std::fs::write(&binary, elf_with_build_id(&[0xde, 0xad, 0xbe, 0xef])).unwrap();
        assert_eq!(elf_build_id(&binary).as_deref(), Some("deadbeef"));
        std::fs::write(dir.join("plain"), b"not an elf at all").unwrap();
        assert_eq!(elf_build_id(&dir.join("plain")), None);

        let path = binary.to_str().unwrap();
        let map = |start, end, offset, executable| Mapping {
            start,
            end,
            offset,
            executable,
            path,
        };
        let mut out = Vec::new();
        let rows = [
            map(0x1000, 0x2000, 0, false),
            map(0x2000, 0x5000, 0x1000, true),
        ];
        write_modules(&mut out, rows.into_iter()).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains(r#""base":"0x1000","end":"0x5000","exec_base":"0x2000""#));
        assert!(text.contains(r#""build_id":"deadbeef""#));

        let mut ids = Vec::new();
        write_build_ids(&mut ids, [path, path].into_iter()).unwrap();
        assert!(String::from_utf8(ids).unwrap().ends_with(r#":"deadbeef""#));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
