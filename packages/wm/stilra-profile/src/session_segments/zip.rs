//! Unpack a profile zip (`stilra report --profile` writes stored entries only, no zip64).

use crate::host::value_error;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

const END_SIGNATURE: u32 = 0x0605_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
const END_SIZE: usize = 22;

/// One central directory entry.
struct Entry {
    name: String,
    flags: u16,
    method: u16,
    crc: u32,
    size: u64,
    stored_size: u64,
    local_offset: u64,
}

fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

fn bad(text: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, text.into())
}

const CRC_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut index = 0;

    while index < 256 {
        let mut crc = index as u32;
        let mut bit = 0;

        while bit < 8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
            bit += 1;
        }

        table[index] = crc;
        index += 1;
    }

    table
};

/// CRC-32 (IEEE), as zip stores it, continued from `crc`.
fn crc32(crc: u32, data: &[u8]) -> u32 {
    !data.iter().fold(!crc, |crc, byte| {
        CRC_TABLE[((crc ^ u32::from(*byte)) & 0xff) as usize] ^ (crc >> 8)
    })
}

/// The central directory of `file`.
fn entries(file: &mut File) -> io::Result<Vec<Entry>> {
    let length = file.seek(SeekFrom::End(0))?;
    let tail = length.min((END_SIZE + 65_535) as u64);
    file.seek(SeekFrom::Start(length - tail))?;
    let mut buffer = vec![0; tail as usize];
    file.read_exact(&mut buffer)?;
    let end = (0..=buffer.len().saturating_sub(END_SIZE))
        .rev()
        .find(|at| buffer.len() >= END_SIZE && u32_at(&buffer, *at) == END_SIGNATURE)
        .ok_or_else(|| bad("File is not a zip file"))?;
    let record = &buffer[end..];
    let (count, directory_size, directory_offset) =
        (u16_at(record, 10), u32_at(record, 12), u32_at(record, 16));

    if count == u16::MAX || directory_size == u32::MAX || directory_offset == u32::MAX {
        return Err(bad("zip64 archives are not supported"));
    }

    let location = length - tail + end as u64;
    // Bytes prepended to the archive shift every offset (zipfile's `concat`).
    let shift = location
        .checked_sub(u64::from(directory_size) + u64::from(directory_offset))
        .ok_or_else(|| bad("Bad offset for central directory"))?;
    file.seek(SeekFrom::Start(u64::from(directory_offset) + shift))?;
    let mut directory = vec![0; directory_size as usize];
    file.read_exact(&mut directory)?;
    let mut found = Vec::new();
    let mut at = 0;

    while at + 46 <= directory.len() {
        if u32_at(&directory, at) != CENTRAL_SIGNATURE {
            return Err(bad("Bad magic number for central directory"));
        }

        let name_length = usize::from(u16_at(&directory, at + 28));
        let skip =
            usize::from(u16_at(&directory, at + 30)) + usize::from(u16_at(&directory, at + 32));
        let name = directory
            .get(at + 46..at + 46 + name_length)
            .ok_or_else(|| bad("Truncated central directory"))?;
        let name = String::from_utf8_lossy(name);
        found.push(Entry {
            name: name.split('\0').next().unwrap_or_default().to_owned(),
            flags: u16_at(&directory, at + 8),
            method: u16_at(&directory, at + 10),
            crc: u32_at(&directory, at + 16),
            stored_size: u64::from(u32_at(&directory, at + 20)),
            size: u64::from(u32_at(&directory, at + 24)),
            local_offset: u64::from(u32_at(&directory, at + 42)) + shift,
        });
        at += 46 + name_length + skip;
    }

    Ok(found)
}

/// zipfile's `_extract_member` path: empty, `.` and `..` components dropped.
fn member_path(target: &Path, name: &str) -> PathBuf {
    name.split('/')
        .filter(|part| !matches!(*part, "" | "." | ".."))
        .fold(target.to_path_buf(), |path, part| path.join(part))
}

fn extract(file: &mut File, entry: &Entry, target: &Path) -> io::Result<()> {
    let path = member_path(target, &entry.name);

    if entry.name.ends_with('/') {
        return fs::create_dir_all(&path);
    }

    if entry.flags & 1 != 0 {
        return Err(bad(format!(
            "File {} is encrypted, password required for extraction",
            crate::py::repr_str(&entry.name)
        )));
    }

    if entry.method != 0 || entry.stored_size != entry.size {
        return Err(bad(format!(
            "{}: compression method {} is not supported (profile zips are stored)",
            entry.name, entry.method
        )));
    }

    file.seek(SeekFrom::Start(entry.local_offset))?;
    let mut header = [0; 30];
    file.read_exact(&mut header)?;

    if u32_at(&header, 0) != LOCAL_SIGNATURE {
        return Err(bad("Bad magic number for file header"));
    }

    let skip = i64::from(u16_at(&header, 26)) + i64::from(u16_at(&header, 28));
    file.seek(SeekFrom::Current(skip))?;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut output = File::create(&path)?;
    let mut remaining = entry.size;
    let mut crc = 0;
    let mut buffer = vec![0; 1 << 16];

    while remaining > 0 {
        let chunk = remaining.min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..chunk])?;
        crc = crc32(crc, &buffer[..chunk]);
        output.write_all(&buffer[..chunk])?;
        remaining -= chunk as u64;
    }

    if crc != entry.crc {
        return Err(bad(format!(
            "Bad CRC-32 for file {}",
            crate::py::repr_str(&entry.name)
        )));
    }

    Ok(())
}

/// Unpack a profile zip beside it (`NAME.zip` → `NAME/`); return the capture directory inside.
pub fn unpack(archive: &Path) -> io::Result<PathBuf> {
    let mut file = File::open(archive).map_err(|error| crate::host::os_error(error, archive))?;
    let found = entries(&mut file)?;
    let target = archive.with_extension("");
    let captures: Vec<&str> = found
        .iter()
        .map(|entry| entry.name.as_str())
        .filter(|name| name.ends_with("/capture.json"))
        .collect();
    let Some(capture) = captures
        .iter()
        .copied()
        .reduce(|best, name| if name.len() < best.len() { name } else { best })
    else {
        return Err(value_error(format!(
            "{} holds no capture.json",
            archive.display()
        )));
    };

    crate::host::remove_tree(&target);
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&target)
        .map_err(|error| crate::host::os_error(error, &target))?;

    for entry in &found {
        extract(&mut file, entry, &target)?;
    }

    Ok(target.join(Path::new(capture).parent().unwrap_or(Path::new(""))))
}

#[cfg(test)]
pub fn write_stored(path: &Path, files: &[(&str, &[u8])]) {
    let mut out = Vec::new();
    let mut central = Vec::new();

    for (name, data) in files {
        let offset = out.len() as u32;
        let crc = crc32(0, data);
        let mut head = Vec::new();
        head.extend(LOCAL_SIGNATURE.to_le_bytes());
        head.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        head.extend(crc.to_le_bytes());
        head.extend((data.len() as u32).to_le_bytes());
        head.extend((data.len() as u32).to_le_bytes());
        head.extend((name.len() as u16).to_le_bytes());
        head.extend([0, 0]);
        out.extend(&head);
        out.extend(name.as_bytes());
        out.extend(*data);
        central.extend(CENTRAL_SIGNATURE.to_le_bytes());
        central.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        central.extend(crc.to_le_bytes());
        central.extend((data.len() as u32).to_le_bytes());
        central.extend((data.len() as u32).to_le_bytes());
        central.extend((name.len() as u16).to_le_bytes());
        central.extend([0; 12]);
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }

    let directory_offset = out.len() as u32;
    out.extend(&central);
    out.extend(END_SIGNATURE.to_le_bytes());
    out.extend([0, 0, 0, 0]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(directory_offset.to_le_bytes());
    out.extend([0, 0]);
    fs::write(path, out).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_zlib() {
        assert_eq!(crc32(0, b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(crc32(0, b"1234"), b"56789"), 0xcbf4_3926);
    }
}
