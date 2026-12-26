//! One cached raster or known miss, with the source file it was decoded from.
//!
//! Layout, little endian: magic, key length (u16), source path length (u16), side (u32),
//! source size (u64), mtime seconds (i64), mtime nanoseconds (u32), inode and device (u64),
//! ctime seconds (i64), ctime nanoseconds (u32), key,
//! source path, then `side * side` premultiplied pixels. Side 0 records a miss with Unix seconds in the size field.

use crate::load::Raster;
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::Path,
};

pub(super) const O_NOFOLLOW: i32 = 0o400000;
const O_NONBLOCK: i32 = 0o4000;
const O_NOCTTY: i32 = 0o400;

const MAGIC: &[u8; 4] = b"SIC2";
const HEADER: usize = 60;
/// Largest cached side; bigger rasters are not cached.
pub const MAX_SIDE: u32 = 512;
const MAX_KEY: usize = 1024;
const MAX_PATH: usize = 4096;

pub enum Cached {
    Hit(Raster),
    /// The theme chain has no icon for this key.
    Missing,
    /// Not cached, stale or unreadable: look it up.
    Unknown,
}

pub fn encode(key: &str, found: Option<(&Path, &Raster, &fs::Metadata)>) -> Option<Vec<u8>> {
    let (path, side, pixels, source) = match found {
        Some((path, raster, source)) => {
            let path = path.as_os_str().as_bytes();
            (path, raster.side, raster.pixels.as_slice(), Some(source))
        }
        None => (&[][..], 0, &[][..], None),
    };

    if key.len() > MAX_KEY || path.len() > MAX_PATH || side > MAX_SIDE {
        return None;
    }

    let mut bytes = Vec::with_capacity(HEADER + key.len() + path.len() + pixels.len() * 4);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&(key.len() as u16).to_le_bytes());
    bytes.extend_from_slice(&(path.len() as u16).to_le_bytes());
    bytes.extend_from_slice(&side.to_le_bytes());
    let (mut length, seconds, nanoseconds, inode, device, changed, fraction) = identity(source);
    if source.is_none() {
        length = now()?;
    }
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&seconds.to_le_bytes());
    bytes.extend_from_slice(&nanoseconds.to_le_bytes());
    bytes.extend_from_slice(&inode.to_le_bytes());
    bytes.extend_from_slice(&device.to_le_bytes());
    bytes.extend_from_slice(&changed.to_le_bytes());
    bytes.extend_from_slice(&fraction.to_le_bytes());
    bytes.extend_from_slice(key.as_bytes());
    bytes.extend_from_slice(path);
    pixels
        .iter()
        .for_each(|pixel| bytes.extend_from_slice(&pixel.to_le_bytes()));

    Some(bytes)
}

/// Checks one entry read for `key`; `None` when malformed, for another key or stale.
pub fn decode(bytes: &[u8], key: &str) -> Option<Cached> {
    let header = bytes.get(..HEADER)?;

    if &header[..4] != MAGIC {
        return None;
    }

    let key_length = usize::from(u16::from_le_bytes(header[4..6].try_into().ok()?));
    let path_length = usize::from(u16::from_le_bytes(header[6..8].try_into().ok()?));
    let side = u32::from_le_bytes(header[8..12].try_into().ok()?);
    let length = u64::from_le_bytes(header[12..20].try_into().ok()?);
    let seconds = i64::from_le_bytes(header[20..28].try_into().ok()?);
    let nanoseconds = u32::from_le_bytes(header[28..32].try_into().ok()?);
    let inode = u64::from_le_bytes(header[32..40].try_into().ok()?);
    let device = u64::from_le_bytes(header[40..48].try_into().ok()?);
    let changed = i64::from_le_bytes(header[48..56].try_into().ok()?);
    let fraction = u32::from_le_bytes(header[56..60].try_into().ok()?);
    let pixel_count = (side as usize).checked_mul(side as usize)?;

    if side > MAX_SIDE
        || bytes.len() != HEADER + key_length + path_length + pixel_count * 4
        || &bytes[HEADER..HEADER + key_length] != key.as_bytes()
    {
        return None;
    }

    if side == 0 {
        let age = now()?.checked_sub(length)?;
        return (path_length == 0 && age < crate::MISS_TTL.as_secs()).then_some(Cached::Missing);
    }

    let source = Path::new(std::ffi::OsStr::from_bytes(
        &bytes[HEADER + key_length..HEADER + key_length + path_length],
    ));
    let current = fs::metadata(source).ok()?;

    if identity(Some(&current))
        != (
            length,
            seconds,
            nanoseconds,
            inode,
            device,
            changed,
            fraction,
        )
    {
        return None;
    }

    let pixels = bytes[HEADER + key_length + path_length..]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| u32::from_le_bytes(*pixel))
        .collect();

    Some(Cached::Hit(Raster { side, pixels }))
}

fn now() -> Option<u64> {
    Some(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs(),
    )
}

fn identity(source: Option<&fs::Metadata>) -> (u64, i64, u32, u64, u64, i64, u32) {
    source.map_or((0, 0, 0, 0, 0, 0, 0), |info| {
        (
            info.size(),
            info.mtime(),
            info.mtime_nsec() as u32,
            info.ino(),
            info.dev(),
            info.ctime(),
            info.ctime_nsec() as u32,
        )
    })
}

/// Opens a regular file without following a final link, only if this user owns it, no
/// one else may access it and it is at most `limit` bytes.
///
/// The directory is the user's own and private, so a special file can only be planted by
/// the user; non-blocking open keeps even a FIFO from stalling before the type check.
pub fn open_private(path: &Path, limit: u64) -> Option<(File, u64)> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW | O_NONBLOCK | O_NOCTTY)
        .open(path)
        .ok()?;
    let info = file.metadata().ok()?;
    let private = info.is_file()
        && info.uid() == stilra_sys::peercred::effective_uid()
        && info.mode() & 0o077 == 0;

    (private && info.len() <= limit).then_some((file, info.len()))
}

/// Reads the `length` bytes of an opened file, at most `limit`, in one call when it can.
pub fn read_all((mut file, length): (File, u64), limit: u64) -> Option<Vec<u8>> {
    if length > limit {
        return None;
    }

    let mut bytes = vec![0; usize::try_from(length).ok()?];
    file.read_exact(&mut bytes).ok()?;

    Some(bytes)
}

#[test]
fn restored_mtime_does_not_authorize_an_old_raster() {
    let dir =
        stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".icon-stamp-").unwrap();
    let path = dir.path().join("source");
    fs::write(&path, b"red").unwrap();
    let before = fs::metadata(&path).unwrap();
    let raster = Raster {
        side: 1,
        pixels: vec![0xffff0000],
    };
    let bytes = encode("key", Some((&path, &raster, &before))).unwrap();
    assert!(matches!(decode(&bytes, "key"), Some(Cached::Hit(_))));
    fs::write(&path, b"tan").unwrap();
    let file = File::open(&path).unwrap();
    file.set_modified(before.modified().unwrap()).unwrap();
    // Metadata-only changes can fall in the same filesystem tick. Force a
    // different recorded ctime in that case, without depending on sleep.
    let mut stale = bytes;
    if identity(Some(&before)) == identity(Some(&file.metadata().unwrap())) {
        stale[48] ^= 1;
    }

    assert!(decode(&stale, "key").is_none());
}
