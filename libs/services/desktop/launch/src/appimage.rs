//! Read AppImage icons on artwork workers (ISO 9660, SquashFS and DwarFS payloads).

use std::{
    fs::File,
    os::unix::{
        fs::{FileExt, MetadataExt},
        io::AsRawFd,
    },
    sync::Mutex,
};

use crate::{
    appimage_icon::find_icon,
    appimage_squashfs::Squashfs,
    appimage_tar::{Format, TarSource},
};

/// Read `.DirIcon` or an installed application icon from an open regular AppImage,
/// up to `max_bytes`.
///
/// Run on a worker. Needs `unsquashfs` (SquashFS), `dwarfsextract` (DwarFS) or `bsdtar`
/// (type 1 ISO 9660) on PATH for the corresponding image format. The
/// archive is read through the open descriptor by a child bounded in output bytes and time;
/// nothing from the archive is written to disk and symlinks resolve only inside the
/// archive. A failure is logged once per file at Info with the precise reason. A file
/// without a type 1 or 2 ELF marker is no AppImage: one 64-byte read, logged at Debug.
///
/// ```no_run
/// use std::fs::File;
/// use stilra_desktop_launch::read_app_image_icon;
/// let file = File::open("Editor.AppImage")?;
/// let icon = read_app_image_icon(&file, 1_000_000);
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn read_app_image_icon(file: &File, max_bytes: u64) -> Option<Vec<u8>> {
    match icon(file, max_bytes) {
        Ok(bytes) => Some(bytes),
        Err(miss) => {
            log_once(file, miss);
            None
        }
    }
}

/// Why no icon came back: `Plain` is not an AppImage at all, `Failed` is a real one.
enum Miss {
    Plain(String),
    Failed(String),
}

fn icon(file: &File, max_bytes: u64) -> Result<Vec<u8>, Miss> {
    let found = match locate(file)? {
        Image::Squashfs(offset) => find_icon(&mut Squashfs::new(file, offset), max_bytes),
        Image::Tar(format) => find_icon(&mut TarSource::new(file, max_bytes, format), max_bytes),
    };

    found.map_err(Miss::Failed)
}

/// Files already reported, by device, inode, mtime and size.
static LOGGED: Mutex<Vec<(u64, u64, i64, u64)>> = Mutex::new(Vec::new());

fn log_once(file: &File, miss: Miss) {
    let Ok(meta) = file.metadata() else { return };
    let key = (meta.dev(), meta.ino(), meta.mtime_nsec(), meta.size());
    let Ok(mut logged) = LOGGED.lock() else {
        return;
    };

    if logged.contains(&key) {
        return;
    }

    if logged.len() >= 4096 {
        logged.clear();
    }

    logged.push(key);
    let path = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok();

    match miss {
        Miss::Plain(reason) => {
            stilra_log::debug!("appimage", path = path, "not an AppImage: {reason}");
        }
        Miss::Failed(reason) => stilra_log::info!("appimage", path = path, "no icon: {reason}"),
    }
}

enum Image {
    Squashfs(u64),
    Tar(Format),
}

fn locate(file: &File) -> Result<Image, Miss> {
    let mut header = [0; 64];
    file.read_exact_at(&mut header, 0)
        .map_err(|error| Miss::Plain(format!("header unreadable: {error}")))?;

    if &header[..4] != b"\x7fELF" {
        return Err(Miss::Plain("not an ELF file, no AppImage runtime".into()));
    }

    if &header[8..11] == b"AI\x01" {
        // A type 1 runtime occupies the ISO system area. Check the first
        // volume descriptor before starting a general-purpose archive tool.
        let mut descriptor = [0; 7];
        if file.read_exact_at(&mut descriptor, 16 * 2048).is_ok() && &descriptor == b"\x01CD001\x01"
        {
            return Ok(Image::Tar(Format::Iso));
        }
        return Err(Miss::Failed("invalid type 1 ISO 9660 descriptor".into()));
    }

    if &header[8..11] != b"AI\x02" {
        return Err(Miss::Plain(
            "no AppImage type 1 or 2 marker in the ELF header".into(),
        ));
    }

    // Data between the ELF and the image (signatures, update information) still leaves
    // an image after the runtime, found by the bounded scan.
    section_end(file, &mut header)
        .and_then(|offset| squashfs_at(file, offset))
        .map(Image::Squashfs)
        .or_else(|| scan(file))
        .ok_or_else(|| {
            Miss::Failed(format!(
                "no SquashFS or DwarFS image in the first {} MiB",
                SCAN_LIMIT >> 20
            ))
        })
}

/// End of the ELF section table, where a plain runtime ends.
fn section_end(file: &File, header: &mut [u8; 64]) -> Option<u64> {
    let little_endian = match header[5] {
        1 => true,
        2 => false,
        _ => return None,
    };

    let read = |bytes: &[u8]| number(bytes, little_endian);

    // ELF32 and ELF64 place the section table fields at different offsets.
    let (header_size, section_start, section_size, count, extended_count) = match header[4] {
        1 => (52, read(&header[32..36]), 40, read(&header[48..50]), 20..24),
        2 => (64, read(&header[40..48]), 64, read(&header[60..62]), 32..40),
        _ => return None,
    };

    let size_field = if header_size == 52 { 46 } else { 58 };

    if section_start < header_size || read(&header[size_field..size_field + 2]) != section_size {
        return None;
    }

    let count = if count == 0 {
        let section = &mut header[..section_size as usize];
        file.read_exact_at(section, section_start).ok()?;
        read(&section[extended_count])
    } else {
        count
    };

    if count == 0 {
        return None;
    }

    section_start.checked_add(section_size.checked_mul(count)?)
}

fn squashfs_at(file: &File, offset: u64) -> Option<u64> {
    let mut magic = [0; 4];
    file.read_exact_at(&mut magic, offset).ok()?;

    (&magic == b"hsqs").then_some(offset)
}

/// Bytes searched for an image after the start of the runtime.
const SCAN_LIMIT: u64 = 32 << 20;

/// Earliest SquashFS 4.0 superblock or DwarFS header in the runtime part of the file.
fn scan(file: &File) -> Option<Image> {
    let mut chunk = vec![0; 1 << 16];
    let mut start = 0;

    while start < SCAN_LIMIT {
        let read = file.read_at(&mut chunk, start).ok()?;

        if read < 96 {
            return None;
        }

        for at in 0..read - 32 {
            if chunk[at..].starts_with(b"hsqs") && superblock(&chunk[at..at + 32]) {
                return Some(Image::Squashfs(start + at as u64));
            }

            if chunk[at..].starts_with(b"DWARFS\x02") {
                return Some(Image::Tar(Format::Dwarfs));
            }
        }

        // Overlap so a header across the chunk boundary is still seen.
        start += (read - 32) as u64;
    }

    None
}

/// A plausible squashfs 4.0 superblock head: version, and a block size that matches its log.
fn superblock(head: &[u8]) -> bool {
    let u16_at = |at: usize| u16::from_le_bytes([head[at], head[at + 1]]);
    let block_size = u32::from_le_bytes([head[12], head[13], head[14], head[15]]);
    let block_log = u32::from(u16_at(22));

    u16_at(28) == 4
        && u16_at(30) == 0
        && (12..=20).contains(&block_log)
        && block_size == 1 << block_log
}

fn number(bytes: &[u8], little_endian: bool) -> u64 {
    let mut padded = [0; 8];

    if little_endian {
        padded[..bytes.len()].copy_from_slice(bytes);
        u64::from_le_bytes(padded)
    } else {
        padded[8 - bytes.len()..].copy_from_slice(bytes);
        u64::from_be_bytes(padded)
    }
}
