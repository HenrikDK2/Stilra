//! Every entry of one stamp in a single file, so a launch opens one file for all its icons.
//!
//! Layout, little endian: magic, entry count (u32), then per entry its key hash (u64),
//! offset (u64) and length (u32), sorted by hash; then the entries themselves.

use super::entry::{self, Cached};
use std::{collections::BTreeMap, fs::File, os::unix::fs::FileExt, path::Path};

const MAGIC: &[u8; 4] = b"SIP1";
const HEADER: usize = 8;
const SLOT: usize = 20;
/// Entries one pack holds at most; later icons are looked up as usual.
pub const MAX_ENTRIES: usize = 2048;
/// Largest pack read or written.
const MAX_PACK: u64 = 32 << 20;

/// An opened pack and its index, read once.
pub struct Pack {
    file: File,
    index: Vec<(u64, u64, u32)>,
}

impl Pack {
    /// `None` when the pack is missing, not private or malformed.
    pub fn open(path: &Path) -> Option<Self> {
        let (file, length) = entry::open_private(path, MAX_PACK)?;
        let mut header = [0; HEADER];
        file.read_exact_at(&mut header, 0).ok()?;

        if &header[..4] != MAGIC {
            return None;
        }

        let count = u32::from_le_bytes(header[4..8].try_into().ok()?) as usize;

        if count > MAX_ENTRIES {
            return None;
        }

        let mut slots = vec![0; count * SLOT];
        file.read_exact_at(&mut slots, HEADER as u64).ok()?;
        let start = (HEADER + count * SLOT) as u64;
        let mut index: Vec<(u64, u64, u32)> = Vec::with_capacity(count);

        for slot in slots.as_chunks::<SLOT>().0 {
            let hash = u64::from_le_bytes(slot[..8].try_into().ok()?);
            let offset = u64::from_le_bytes(slot[8..16].try_into().ok()?);
            let size = u32::from_le_bytes(slot[16..20].try_into().ok()?);
            let end = offset.checked_add(u64::from(size))?;

            if offset < start
                || end > length
                || index.last().is_some_and(|&(last, ..)| last >= hash)
            {
                return None;
            }

            if let Some(&(_, previous, len)) = index.last()
                && offset < previous + u64::from(len)
            {
                return None;
            }

            index.push((hash, offset, size));
        }

        Some(Self { file, index })
    }

    pub fn get(&self, hash: u64, key: &str) -> Cached {
        let Ok(found) = self.index.binary_search_by_key(&hash, |&(hash, ..)| hash) else {
            return Cached::Unknown;
        };
        let (_, offset, size) = self.index[found];
        let mut bytes = vec![0; size as usize];

        if self.file.read_exact_at(&mut bytes, offset).is_err() {
            return Cached::Unknown;
        }

        entry::decode(&bytes, key).unwrap_or(Cached::Unknown)
    }

    /// Every entry, for merging into a new pack.
    pub fn entries(&self) -> std::io::Result<BTreeMap<u64, Vec<u8>>> {
        self.index
            .iter()
            .map(|&(hash, offset, size)| {
                let mut bytes = vec![0; size as usize];
                self.file.read_exact_at(&mut bytes, offset)?;
                Ok((hash, bytes))
            })
            .collect()
    }
}

/// Serializes `entries`, or `None` when they would not fit a pack.
pub fn encode(entries: &BTreeMap<u64, Vec<u8>>) -> Option<Vec<u8>> {
    let start = HEADER + entries.len() * SLOT;
    let total = start + entries.values().map(Vec::len).sum::<usize>();

    if entries.len() > MAX_ENTRIES || total as u64 > MAX_PACK {
        return None;
    }

    let mut bytes = Vec::with_capacity(total);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&u32::try_from(entries.len()).ok()?.to_le_bytes());
    let mut offset = start as u64;

    for (hash, entry) in entries {
        bytes.extend_from_slice(&hash.to_le_bytes());
        bytes.extend_from_slice(&offset.to_le_bytes());
        bytes.extend_from_slice(&u32::try_from(entry.len()).ok()?.to_le_bytes());
        offset += entry.len() as u64;
    }

    entries
        .values()
        .for_each(|entry| bytes.extend_from_slice(entry));

    Some(bytes)
}

#[test]
fn overlapping_pack_entries_are_rejected() {
    let dir = stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".pack-").unwrap();
    let root = dir.path();
    let mut pack = encode(&[(1, vec![1; 8]), (2, vec![2; 8])].into()).unwrap();
    let path = root.join(super::PACK_FILE);
    super::write_private(root, super::PACK_FILE, &pack).unwrap();
    assert!(Pack::open(&path).is_some());
    // Header (8) then two 20-byte slots with offsets after their 8-byte hashes.
    pack.copy_within(16..24, 36);
    super::write_private(root, super::PACK_FILE, &pack).unwrap();
    assert!(Pack::open(&path).is_none());
}
