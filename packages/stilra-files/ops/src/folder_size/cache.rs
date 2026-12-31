//! Bounded, symlink-safe binary persistence for cached folder sizes.

use std::{
    collections::HashMap,
    ffi::OsString,
    io::{self, Read},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

use stilra_os_api::AtomicWrite;

type FolderSizesMap = HashMap<OsString, (u64, Option<i64>)>;

/// Persisted mapping from folder path to direct subfolder `(bytes, modified)` estimates.
pub type CachedFolders = Vec<(PathBuf, FolderSizesMap)>;

const MAGIC: &[u8; 8] = b"STFSIZ01";
const MAX_CACHE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_FOLDERS: usize = 128;
const MAX_ENTRIES_PER_FOLDER: usize = 16_384;
const MAX_PATH_BYTES: usize = 4_096;
const MAX_NAME_BYTES: usize = 1_024;

/// Loads cached folder sizes from `path`, rejecting symlinks, special files, oversized
/// payloads (> 2 MiB), and any corrupt or trailing bytes.
pub fn load_cache(path: &Path) -> Option<CachedFolders> {
    let file = stilra_sys::fs::open_regular(path).ok()?;
    if file.metadata().ok()?.len() > MAX_CACHE_BYTES {
        return None;
    }

    let mut data = Vec::new();
    file.take(MAX_CACHE_BYTES + 1).read_to_end(&mut data).ok()?;

    if data.len() as u64 > MAX_CACHE_BYTES {
        return None;
    }

    decode(&data)
}

/// Atomically writes cached folder sizes to `path` with owner-only (`0o600`) permissions.
pub fn save_cache(path: &Path, folders: &CachedFolders) -> io::Result<()> {
    let bytes = encode(folders);
    AtomicWrite::private(path).without_sync().write(&bytes)
}

fn encode(folders: &CachedFolders) -> Vec<u8> {
    let limit = MAX_CACHE_BYTES as usize;
    let mut out = Vec::with_capacity(4096);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&0u32.to_le_bytes());

    let mut written_folders = 0u32;

    for (folder, sizes) in folders.iter().take(MAX_FOLDERS) {
        let path_bytes = folder.as_os_str().as_bytes();
        if !valid_folder_path(path_bytes) {
            continue;
        }

        let folder_start = out.len();
        let header_len = 4 + path_bytes.len() + 4;

        if folder_start + header_len > limit {
            break;
        }

        out.extend_from_slice(&(path_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(path_bytes);
        let count_offset = out.len();
        out.extend_from_slice(&0u32.to_le_bytes());

        let written_entries = encode_entries(&mut out, sizes, limit);

        if written_entries == 0 {
            out.truncate(folder_start);
            continue;
        }

        out[count_offset..count_offset + 4].copy_from_slice(&written_entries.to_le_bytes());
        written_folders += 1;
    }

    out[8..12].copy_from_slice(&written_folders.to_le_bytes());
    out
}

fn encode_entries(out: &mut Vec<u8>, sizes: &FolderSizesMap, limit: usize) -> u32 {
    let mut written_entries = 0u32;

    for (name, &(bytes, modified)) in sizes.iter().take(MAX_ENTRIES_PER_FOLDER) {
        let name_bytes = name.as_bytes();
        if !valid_child_name(name_bytes) {
            continue;
        }

        let entry_len = 4 + name_bytes.len() + 8 + 1 + 8;
        if out.len() + entry_len > limit {
            break;
        }

        out.extend_from_slice(&(name_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&bytes.to_le_bytes());

        let (has_mtime, mtime) = match modified {
            Some(value) => (1u8, value),
            None => (0u8, 0i64),
        };

        out.push(has_mtime);
        out.extend_from_slice(&mtime.to_le_bytes());
        written_entries += 1;
    }

    written_entries
}

fn decode(data: &[u8]) -> Option<CachedFolders> {
    let mut reader = Reader::new(data);
    if reader.take(8)? != MAGIC {
        return None;
    }

    let folder_count = usize::try_from(reader.u32()?).ok()?;
    if folder_count > MAX_FOLDERS {
        return None;
    }

    let mut folders = Vec::with_capacity(folder_count);

    for _ in 0..folder_count {
        folders.push(decode_folder(&mut reader)?);
    }

    reader.is_empty().then_some(folders)
}

fn decode_folder(reader: &mut Reader<'_>) -> Option<(PathBuf, FolderSizesMap)> {
    let path_len = usize::try_from(reader.u32()?).ok()?;
    if path_len == 0 || path_len > MAX_PATH_BYTES {
        return None;
    }

    let path_bytes = reader.take(path_len)?;
    if !valid_folder_path(path_bytes) {
        return None;
    }

    let folder = PathBuf::from(OsString::from_vec(path_bytes.to_vec()));
    let entry_count = usize::try_from(reader.u32()?).ok()?;

    if entry_count > MAX_ENTRIES_PER_FOLDER {
        return None;
    }

    let mut sizes = HashMap::with_capacity(entry_count.min(256));

    for _ in 0..entry_count {
        let name_len = usize::try_from(reader.u32()?).ok()?;
        if name_len == 0 || name_len > MAX_NAME_BYTES {
            return None;
        }

        let name_bytes = reader.take(name_len)?;
        if !valid_child_name(name_bytes) {
            return None;
        }

        let bytes = reader.u64()?;
        let has_mtime = reader.u8()?;
        let mtime = reader.i64()?;
        let modified = match has_mtime {
            0 => None,
            1 => Some(mtime),
            _ => return None,
        };

        sizes.insert(OsString::from_vec(name_bytes.to_vec()), (bytes, modified));
    }

    Some((folder, sizes))
}

fn valid_folder_path(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && bytes.len() <= MAX_PATH_BYTES
        && bytes.starts_with(b"/")
        && !bytes.contains(&0)
}

fn valid_child_name(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && bytes.len() <= MAX_NAME_BYTES
        && bytes != b"."
        && bytes != b".."
        && !bytes.contains(&b'/')
        && !bytes.contains(&0)
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.bytes.split_at_checked(len)?;
        self.bytes = tail;
        Some(head)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
}

#[cfg(test)]
mod tests;
