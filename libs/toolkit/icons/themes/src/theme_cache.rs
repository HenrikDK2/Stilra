//! Reader for GTK `icon-theme.cache` files: icon name to the directories that hold it.
//!
//! A hit or a miss costs a few small reads at known offsets, so a missing icon needs no
//! directory probing and the whole file (megabytes for large themes) is never loaded.

use std::{collections::HashMap, fs::File, os::unix::fs::FileExt, path::Path};

const CACHE_FILE: &str = "icon-theme.cache";
const MAJOR_VERSION: u16 = 1;
/// End of a hash chain.
const NO_OFFSET: u32 = u32::MAX;
/// Corrupt files must not loop or allocate without bound.
const MAX_CHAIN: usize = 64;
const MAX_FORMATS: u32 = 4096;
const MAX_STRING: usize = 512;

const FLAG_SVG: u16 = 2;
const FLAG_PNG: u16 = 4;

/// Image formats of one icon in one directory that this crate can decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Formats {
    pub png: bool,
    pub svg: bool,
}

impl Formats {
    pub const ALL: Self = Self {
        png: true,
        svg: true,
    };

    fn from_flags(flags: u16) -> Self {
        Self {
            png: flags & FLAG_PNG != 0,
            svg: flags & FLAG_SVG != 0,
        }
    }

    /// Whether a decodable file exists; XPM-only entries do not count.
    pub fn any(self) -> bool {
        self.png || self.svg
    }
}

/// One cache entry: the icon exists in the directory at this index of the cache's list.
pub struct Holding {
    pub directory: u32,
    pub formats: Formats,
}

pub struct ThemeCache {
    file: File,
    modified: std::time::SystemTime,
    hash_offset: u32,
    bucket_count: u32,
    directory_list_offset: u32,
    directory_count: u32,
    /// Directory paths read so far, by index in the cache's list.
    directory_names: HashMap<u32, Option<String>>,
}

impl ThemeCache {
    /// Opens `<root>/icon-theme.cache` unless it is missing, malformed or older than the
    /// theme directory (the cache is stale after a theme update that did not rebuild it).
    pub fn stale_for(&self, path: &Path) -> bool {
        match path.metadata().and_then(|m| m.modified()) {
            Ok(modified) => modified > self.modified,
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
        }
    }

    pub fn open(root: &Path) -> Option<Self> {
        let file = stilra_sys::fs::open_regular_follow_links(&root.join(CACHE_FILE)).ok()?;
        let cache_time = file.metadata().ok()?.modified().ok()?;
        let root_time = root.metadata().ok()?.modified().ok()?;

        if cache_time < root_time {
            return None;
        }

        let mut cache = Self {
            file,
            modified: cache_time,
            hash_offset: 0,
            bucket_count: 0,
            directory_list_offset: 0,
            directory_count: 0,
            directory_names: HashMap::new(),
        };

        let mut header = [0; 12];
        cache.read(0, &mut header)?;

        if u16::from_be_bytes([header[0], header[1]]) != MAJOR_VERSION {
            return None;
        }

        cache.hash_offset = be32(&header[4..8]);
        cache.directory_list_offset = be32(&header[8..12]);
        cache.bucket_count = cache.read_u32(cache.hash_offset)?;
        cache.directory_count = cache.read_u32(cache.directory_list_offset)?;

        (cache.bucket_count > 0).then_some(cache)
    }

    /// Where `name` (without extension) is stored; empty when the theme lacks it, `None`
    /// when the cache cannot be read and the caller must look at the directories.
    pub fn find(&mut self, name: &str) -> Option<Vec<Holding>> {
        let bucket = icon_name_hash(name) % self.bucket_count;
        let mut chain = self.read_u32(list_entry_offset(self.hash_offset, bucket)?)?;

        for _ in 0..MAX_CHAIN {
            if chain == NO_OFFSET {
                return Some(Vec::new());
            }

            let mut entry = [0; 12];
            self.read(chain, &mut entry)?;

            if self.name_matches(be32(&entry[4..8]), name)? {
                return self.holdings(be32(&entry[8..12]));
            }

            chain = be32(&entry[0..4]);
        }

        None
    }

    /// Path of directory `index` relative to the theme root, such as `48x48/apps`.
    pub fn directory_name(&mut self, index: u32) -> Option<&str> {
        if index >= self.directory_count {
            return None;
        }

        if !self.directory_names.contains_key(&index) {
            let name = list_entry_offset(self.directory_list_offset, index)
                .and_then(|offset| self.read_u32(offset))
                .and_then(|offset| self.read_string(offset));

            self.directory_names.insert(index, name);
        }

        self.directory_names[&index].as_deref()
    }

    fn name_matches(&self, offset: u32, name: &str) -> Option<bool> {
        let mut buffer = [0; MAX_STRING];
        let length = name.len() + 1;

        if length > MAX_STRING {
            return Some(false);
        }

        let read = self
            .file
            .read_at(&mut buffer[..length], offset.into())
            .ok()?;

        Some(read == length && &buffer[..name.len()] == name.as_bytes() && buffer[name.len()] == 0)
    }

    fn holdings(&self, offset: u32) -> Option<Vec<Holding>> {
        let count = self.read_u32(offset)?;

        if count > MAX_FORMATS {
            return None;
        }

        let mut raw = vec![0; count as usize * 8];
        self.read(offset.checked_add(4)?, &mut raw)?;

        Some(
            raw.as_chunks::<8>()
                .0
                .iter()
                .map(|record| Holding {
                    directory: u32::from(u16::from_be_bytes([record[0], record[1]])),
                    formats: Formats::from_flags(u16::from_be_bytes([record[2], record[3]])),
                })
                .filter(|holding| holding.formats.any())
                .collect(),
        )
    }

    fn read_string(&self, offset: u32) -> Option<String> {
        let mut buffer = [0; MAX_STRING];
        let read = self.file.read_at(&mut buffer, offset.into()).ok()?;
        let end = buffer[..read].iter().position(|&byte| byte == 0)?;

        String::from_utf8(buffer[..end].to_vec()).ok()
    }

    fn read(&self, offset: u32, buffer: &mut [u8]) -> Option<()> {
        self.file.read_exact_at(buffer, offset.into()).ok()
    }

    fn read_u32(&self, offset: u32) -> Option<u32> {
        let mut bytes = [0; 4];
        self.read(offset, &mut bytes)?;

        Some(u32::from_be_bytes(bytes))
    }
}

fn list_entry_offset(list: u32, index: u32) -> Option<u32> {
    list.checked_add(4)?.checked_add(index.checked_mul(4)?)
}

fn be32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

/// GTK's string hash: signed characters, `h = h * 31 + c`.
fn icon_name_hash(name: &str) -> u32 {
    let mut bytes = name.bytes().map(|byte| byte as i8 as i32 as u32);
    let Some(first) = bytes.next() else {
        return 0;
    };

    bytes.fold(first, |hash, byte| {
        (hash << 5).wrapping_sub(hash).wrapping_add(byte)
    })
}

#[cfg(test)]
mod tests;
