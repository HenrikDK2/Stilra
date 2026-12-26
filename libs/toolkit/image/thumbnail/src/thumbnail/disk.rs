use std::{
    collections::HashMap,
    fs::{self, DirBuilder, File, Metadata, OpenOptions},
    io::{self, IoSliceMut, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

use stilra_os_api::AtomicWrite;
use stilra_sys::{
    fs::{open_regular, read_regular_limited},
    memory::{pixel_bytes, pixel_bytes_mut},
};

use super::Tile;

mod index;
mod reader;
use index::{parse_index, parse_key};
use reader::read_tile;
pub use reader::{ReadTile, TileRead};

/// Identifies the tile format and how its pixels were made; a new value drops every old tile.
const MAGIC: [u8; 4] = *b"ST02";
const HEADER_BYTES: u64 = 16;
/// Enough metadata for hundreds of thousands of tiles; larger indexes are rebuilt.
const MAX_INDEX_BYTES: u64 = 16 << 20;

/// Disk identity of one source revision at one physical thumbnail size.
///
/// ```no_run
/// # fn main() -> std::io::Result<()> {
/// use stilra_image_thumbnail::thumbnail::Key;
/// let key = Key::new(&std::fs::metadata("photo.png")?, (144, 108));
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub struct Key(u64);

impl Key {
    pub fn new(source: &Metadata, (width, height): (usize, usize)) -> Self {
        let modified = (source.mtime() as u64)
            .wrapping_mul(1_000_000_000)
            .wrapping_add(source.mtime_nsec() as u64);
        let fields = [
            source.dev(),
            source.ino(),
            modified,
            source.len(),
            width as u64,
            height as u64,
        ];
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;

        for byte in MAGIC
            .into_iter()
            .chain(fields.into_iter().flat_map(u64::to_le_bytes))
        {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }

        Self(hash)
    }

    /// Partition a source key by the decoder or a setting that changes its output.
    ///
    /// ```no_run
    /// # fn main() -> std::io::Result<()> {
    /// use stilra_image_thumbnail::thumbnail::Key;
    /// let key = Key::new(&std::fs::metadata("bundle")?, (144, 108)).with_variant(1024);
    /// # Ok(())
    /// # }
    /// ```
    pub fn with_variant(self, variant: u64) -> Self {
        Self(
            variant
                .to_le_bytes()
                .into_iter()
                .fold(self.0, |hash, byte| {
                    (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
                }),
        )
    }

    fn path(self, root: &Path) -> PathBuf {
        root.join(format!("{:02x}", self.0 >> 56))
            .join(format!("{:016x}", self.0))
    }
}

struct Record {
    version: u64,
    bytes: u64,
    used: u64,
}

/// Bounded, single-writer thumbnail store. Open and use on a worker thread.
/// Other processes may read tiles while the writer holds the index lock.
///
/// ```no_run
/// use stilra_image_thumbnail::thumbnail::{DiskCache, Key, Tile};
/// let mut cache = DiskCache::open("/home/me/.cache/my-app/tiles".into())?;
/// let size = (96, 72);
/// let key = Key::new(&std::fs::metadata("photo.png")?, size);
/// let tile = cache.get(key, size);
/// cache.flush()?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct DiskCache {
    root: PathBuf,
    owner: std::sync::Arc<()>,
    writer: Option<File>,
    index: HashMap<Key, Record>,
    bytes: u64,
    tick: u64,
    dirty: bool,
    invalidated: bool,
}

impl DiskCache {
    pub fn open(root: PathBuf) -> io::Result<Self> {
        private_dir(&root)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .mode(0o600)
            .read(true)
            .write(true)
            .open(root.join("lock"))?;
        let writer = lock.try_lock().is_ok().then_some(lock);
        let mut cache = Self {
            root,
            owner: std::sync::Arc::new(()),
            writer,
            index: HashMap::new(),
            bytes: 0,
            tick: 0,
            dirty: false,
            invalidated: false,
        };

        if cache.writer.is_some() {
            cache.load_index();
        }

        Ok(cache)
    }

    pub fn get(&mut self, key: Key, size: (usize, usize)) -> Option<Tile> {
        let tile = read_tile(&mut open_regular(&key.path(&self.root)).ok()?, size).ok()?;
        self.touch(key);
        Some(tile)
    }

    fn touch(&mut self, key: Key) {
        if let Some(record) = self.index.get_mut(&key) {
            self.tick += 1;
            record.used = self.tick;
            self.dirty = true;
        }
    }

    pub fn insert(&mut self, key: Key, tile: &Tile, limit: u64) -> io::Result<()> {
        let bytes = tile.bytes() as u64 + HEADER_BYTES;

        if self.writer.is_none() || bytes > limit {
            return self.trim(limit);
        }

        self.invalidate_index()?;
        let path = key.path(&self.root);
        private_dir(path.parent().expect("a tile lies in a shard"))?;
        AtomicWrite::private(path)
            .without_sync()
            .write_with(|file| {
                file.write_all(&header(tile.size, tile.source_pixels))?;
                file.write_all(pixel_bytes(&tile.pixels))
            })?;
        self.add(key, bytes);

        self.trim(limit)
    }

    pub fn trim(&mut self, limit: u64) -> io::Result<()> {
        if self.bytes <= limit {
            return Ok(());
        }

        self.invalidate_index()?;
        let mut oldest: Vec<_> = self
            .index
            .iter()
            .map(|(&key, record)| (record.used, key))
            .collect();
        oldest.sort_unstable_by_key(|&(used, _)| used);
        let target = limit - limit.div_ceil(10);

        for (_, key) in oldest {
            if self.bytes <= target {
                break;
            }

            match fs::remove_file(key.path(&self.root)) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }

            self.bytes -= self
                .index
                .remove(&key)
                .expect("the key came from the index")
                .bytes;
        }

        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        if !self.dirty {
            return Ok(());
        }

        AtomicWrite::private(self.root.join("index"))
            .without_sync()
            .write_with(|file| {
                let mut writer = io::BufWriter::new(file);
                writeln!(writer, "ST01 {}", self.index.len())?;

                for (key, record) in &self.index {
                    writeln!(writer, "{:016x} {} {}", key.0, record.bytes, record.used)?;
                }

                writer.flush()
            })?;
        self.dirty = false;
        self.invalidated = false;

        Ok(())
    }

    fn invalidate_index(&mut self) -> io::Result<()> {
        if !self.invalidated {
            match fs::remove_file(self.root.join("index")) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }

            self.invalidated = true;
        }

        self.dirty = true;

        Ok(())
    }

    fn add(&mut self, key: Key, bytes: u64) {
        self.tick += 1;
        self.bytes += bytes;

        if let Some(old) = self.index.insert(
            key,
            Record {
                version: self.tick,
                bytes,
                used: self.tick,
            },
        ) {
            self.bytes -= old.bytes;
        }
    }

    fn load_index(&mut self) {
        if let Some(index) = read_regular_limited(&self.root.join("index"), MAX_INDEX_BYTES)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .as_deref()
            .and_then(parse_index)
        {
            self.bytes = index.values().map(|record| record.bytes).sum();
            self.tick = index.values().map(|record| record.used).max().unwrap_or(0);
            self.index = index;
            return;
        }

        let Ok(shards) = fs::read_dir(&self.root) else {
            return;
        };

        for shard in shards.flatten() {
            let Ok(entries) = fs::read_dir(shard.path()) else {
                continue;
            };

            for entry in entries.flatten() {
                if let Some(key) = parse_key(&entry.file_name().to_string_lossy())
                    && entry.path() == key.path(&self.root)
                    && let Ok(metadata) = entry.metadata()
                    && metadata.is_file()
                    && metadata.len() >= HEADER_BYTES
                {
                    self.add(key, metadata.len());
                }
            }
        }

        self.dirty = true;
    }
}

fn private_dir(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    let metadata = fs::symlink_metadata(path)?;

    if !metadata.is_dir() {
        return Err(io::Error::other("thumbnail cache path is not a directory"));
    }

    if metadata.mode() & 0o777 != 0o700 {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }

    Ok(())
}

fn header((width, height): (usize, usize), source_pixels: usize) -> [u8; HEADER_BYTES as usize] {
    let mut bytes = [0; HEADER_BYTES as usize];
    bytes[..4].copy_from_slice(&MAGIC);
    bytes[4..8].copy_from_slice(&(width as u32).to_le_bytes());
    bytes[8..12].copy_from_slice(&(height as u32).to_le_bytes());
    bytes[12..].copy_from_slice(&(source_pixels as u32).to_le_bytes());

    bytes
}

#[cfg(test)]
mod tests;
