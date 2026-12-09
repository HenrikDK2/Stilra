//! Type 2 AppImage icon extraction for artwork workers.

use std::{
    fs::File,
    io::Read,
    os::unix::fs::FileExt,
    process::{Command, Stdio},
};

/// Read `.DirIcon` or an installed application icon from an open regular AppImage,
/// up to `max_bytes`.
///
/// Run on a worker. Requires `unsquashfs` on PATH. It reads the archive through
/// the open descriptor and resolves relative symlinks inside the archive.
///
/// ```no_run
/// use std::fs::File;
/// use stilra_desktop::read_app_image_icon;
/// let file = File::open("Editor.AppImage")?;
/// let icon = read_app_image_icon(&file, 1_000_000);
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn read_app_image_icon(file: &File, max_bytes: u64) -> Option<Vec<u8>> {
    let offset = squashfs_offset(file)?;

    if let Some(bytes) = squashfs(file, offset, "-cat", ".DirIcon", max_bytes) {
        return Some(bytes);
    }

    let listing = squashfs(file, offset, "-ls", "usr/share/icons", 1 << 20)?;
    let path = std::str::from_utf8(&listing)
        .ok()?
        .lines()
        .filter_map(|line| line.strip_prefix("squashfs-root/usr/share/icons/"))
        .filter(|path| path.ends_with(".png") || path.ends_with(".svg"))
        .min_by_key(|path| (!path.contains("/apps/"), !path.contains("/64x64/"), *path))?;

    squashfs(
        file,
        offset,
        "-cat",
        &format!("usr/share/icons/{path}"),
        max_bytes,
    )
}

fn squashfs(file: &File, offset: u64, mode: &str, path: &str, max_bytes: u64) -> Option<Vec<u8>> {
    let mut child = Command::new("unsquashfs")
        .args([
            "-processors",
            "1",
            "-mem",
            "16M",
            "-no-wildcards",
            "-offset",
        ])
        .arg(offset.to_string())
        .args([mode, "/proc/self/fd/0", path])
        .stdin(file.try_clone().ok()?)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut bytes = Vec::new();
    let result = child
        .stdout
        .take()
        .unwrap()
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes);
    let complete = result.is_ok() && bytes.len() as u64 <= max_bytes;

    if !complete {
        let _ = child.kill();
    }

    (child.wait().ok()?.success() && complete && !bytes.is_empty()).then_some(bytes)
}

fn squashfs_offset(file: &File) -> Option<u64> {
    let mut header = [0; 64];
    file.read_exact_at(&mut header, 0).ok()?;

    if &header[..4] != b"\x7fELF" {
        return None;
    }

    // Runtimes without the type 2 marker, or with data between the ELF and the image
    // (signatures, update information), still carry a squashfs after the runtime.
    if &header[8..11] != b"AI\x02" {
        return scan_superblock(file);
    }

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
    let offset = section_start.checked_add(section_size.checked_mul(count)?)?;
    let mut magic = [0; 4];
    file.read_exact_at(&mut magic, offset).ok()?;

    if count != 0 && &magic == b"hsqs" {
        Some(offset)
    } else {
        scan_superblock(file)
    }
}

/// Bytes searched for a squashfs superblock after the start of the runtime.
const SCAN_LIMIT: u64 = 32 << 20;

/// First squashfs 4.0 superblock in the runtime part of the file.
fn scan_superblock(file: &File) -> Option<u64> {
    let mut chunk = vec![0; 1 << 16];
    let mut start = 0;

    while start < SCAN_LIMIT {
        let read = file.read_at(&mut chunk, start).ok()?;

        if read < 96 {
            return None;
        }

        for at in memchr_all(&chunk[..read - 32]) {
            if superblock(&chunk[at..at + 32]) {
                return Some(start + at as u64);
            }
        }

        // Overlap so a superblock across the chunk boundary is still seen.
        start += (read - 32) as u64;
    }

    None
}

fn memchr_all(bytes: &[u8]) -> impl Iterator<Item = usize> + '_ {
    bytes
        .windows(4)
        .enumerate()
        .filter(|(_, window)| *window == b"hsqs")
        .map(|(at, _)| at)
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
