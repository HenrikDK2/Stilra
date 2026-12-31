//! Unpack a profile zip (stored or DEFLATE, no ZIP64).

use crate::host::value_error;
use flate2::{CrcWriter, Decompress, FlushDecompress, Status};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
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

/// The central directory of `file`.
fn entries(file: &mut File) -> io::Result<(Vec<Entry>, u64)> {
    let length = file.seek(SeekFrom::End(0))?;
    if length > u64::from(u32::MAX) {
        return Err(bad("Archive exceeds classic ZIP limits"));
    }
    let tail = length.min((END_SIZE + 65_535) as u64);
    file.seek(SeekFrom::Start(length - tail))?;
    let mut buffer = vec![0; tail as usize];
    file.read_exact(&mut buffer)?;
    let end = (0..=buffer.len().saturating_sub(END_SIZE))
        .rev()
        .find(|&at| {
            buffer.len() >= END_SIZE
                && u32_at(&buffer, at) == END_SIGNATURE
                && at + END_SIZE + usize::from(u16_at(&buffer, at + 20)) == buffer.len()
        })
        .ok_or_else(|| bad("File is not a zip file"))?;
    let record = &buffer[end..];
    let (count, directory_size, directory_offset) =
        (u16_at(record, 10), u32_at(record, 12), u32_at(record, 16));

    if count == u16::MAX || directory_size == u32::MAX || directory_offset == u32::MAX {
        return Err(bad("zip64 archives are not supported"));
    }

    // More than 65,534 report names of 256 bytes plus their headers.
    if directory_size > 32 << 20 || u32_at(record, 4) != 0 || u16_at(record, 8) != count {
        return Err(bad("Invalid or oversized central directory"));
    }
    let location = length - tail + end as u64;
    // Bytes prepended to the archive shift every offset (zipfile's `concat`).
    let shift = location
        .checked_sub(u64::from(directory_size) + u64::from(directory_offset))
        .ok_or_else(|| bad("Bad offset for central directory"))?;
    let directory_start = file.seek(SeekFrom::Start(u64::from(directory_offset) + shift))?;
    let mut directory = vec![0; directory_size as usize];
    file.read_exact(&mut directory)?;
    let mut found = Vec::new();
    let mut at = 0;
    let mut expanded = 0;
    let mut packed = 0;
    let mut components = 0;
    for _ in 0..count {
        if at + 46 > directory.len() {
            return Err(bad("Truncated central directory"));
        }
        if u32_at(&directory, at) != CENTRAL_SIGNATURE {
            return Err(bad("Bad magic number for central directory"));
        }

        let name_length = usize::from(u16_at(&directory, at + 28));
        let skip =
            usize::from(u16_at(&directory, at + 30)) + usize::from(u16_at(&directory, at + 32));
        let name = directory
            .get(at + 46..at + 46 + name_length)
            .ok_or_else(|| bad("Truncated central directory"))?;
        let name = std::str::from_utf8(name).map_err(|_| bad("Invalid ZIP name"))?;
        let size = u64::from(u32_at(&directory, at + 24));
        let stored_size = u64::from(u32_at(&directory, at + 20));
        packed += stored_size;
        expanded += size;
        if packed > u64::from(directory_offset)
            || expanded > u64::from(u32::MAX)
            || size == u64::from(u32::MAX)
            || u16_at(&directory, at + 34) != 0
        {
            return Err(bad("Invalid profile size or disk"));
        }
        // Include implicit directories in the budget. The writer uses at most three components.
        let depth = name.split('/').count();
        components += depth;
        if name.contains('\0') || depth > 64 || components > 4 * usize::from(u16::MAX) {
            return Err(bad("Invalid profile member path"));
        }
        found.push(Entry {
            name: name.to_owned(),
            flags: u16_at(&directory, at + 8),
            method: u16_at(&directory, at + 10),
            crc: u32_at(&directory, at + 16),
            stored_size,
            size,
            local_offset: u64::from(u32_at(&directory, at + 42)) + shift,
        });
        at += 46 + name_length + skip;
    }

    if at != directory.len() {
        return Err(bad("Invalid central directory size"));
    }
    Ok((found, directory_start))
}

/// zipfile's `_extract_member` path: empty, `.` and `..` components dropped.
fn member_path(target: &Path, name: &str) -> PathBuf {
    name.split('/')
        .filter(|part| !matches!(*part, "" | "." | ".."))
        .fold(target.to_path_buf(), |path, part| path.join(part))
}

/// Require the final block even when a truncated stream already produced all bytes.
/// The input is capped at the packed size. Check expansion before every write.
fn inflate(mut input: impl BufRead, output: &mut impl Write, entry: &Entry) -> io::Result<()> {
    let mut decoder = Decompress::new(false);
    let mut buffer = vec![0; 1 << 16];
    loop {
        let start = decoder.total_in();
        let written = decoder.total_out();
        let status = decoder.decompress(input.fill_buf()?, &mut buffer, FlushDecompress::None)?;
        let consumed = (decoder.total_in() - start) as usize;
        let produced = (decoder.total_out() - written) as usize;
        if decoder.total_out() > entry.size {
            return Err(bad("Too much decompressed data"));
        }
        input.consume(consumed);
        output.write_all(&buffer[..produced])?;
        if status == Status::StreamEnd {
            if decoder.total_in() != entry.stored_size || decoder.total_out() != entry.size {
                return Err(bad("Incorrect DEFLATE lengths"));
            }

            return Ok(());
        }

        if consumed == 0 && produced == 0 {
            return Err(bad("Incomplete DEFLATE stream"));
        }
    }
}

fn extract(file: &mut File, entry: &Entry, target: &Path, directory_start: u64) -> io::Result<()> {
    let path = member_path(target, &entry.name);
    // UTF-8 names, data descriptor and DEFLATE tuning bits only.
    if entry.flags & !0x080e != 0 || !matches!(entry.method, 0 | 8) {
        return Err(bad("Unsupported ZIP flags or compression method"));
    }

    file.seek(SeekFrom::Start(entry.local_offset))?;
    let mut header = [0; 30];
    file.read_exact(&mut header)?;
    if u32_at(&header, 0) != LOCAL_SIGNATURE
        || u16_at(&header, 6) != entry.flags
        || u16_at(&header, 8) != entry.method
        || (entry.flags & 8 == 0
            && (u32_at(&header, 14) != entry.crc
                || u64::from(u32_at(&header, 18)) != entry.stored_size
                || u64::from(u32_at(&header, 22)) != entry.size))
    {
        return Err(bad("Inconsistent ZIP file header"));
    }
    let mut name = vec![0; usize::from(u16_at(&header, 26))];
    file.read_exact(&mut name)?;
    if name != entry.name.as_bytes() {
        return Err(bad("Inconsistent ZIP name"));
    }
    let start = file.seek(SeekFrom::Current(i64::from(u16_at(&header, 28))))?;
    if start + entry.stored_size > directory_start {
        return Err(bad("Member overlaps central directory"));
    }

    let mut input = file.take(entry.stored_size);
    if entry.name.ends_with('/') {
        if entry.size != 0 || entry.crc != 0 {
            return Err(bad("Invalid ZIP directory"));
        }
        if entry.method == 8 {
            inflate(BufReader::new(input), &mut io::sink(), entry)?;
        } else if entry.stored_size != 0 {
            return Err(bad("Invalid stored directory"));
        }
        return fs::create_dir_all(&path);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut output = CrcWriter::new(File::create_new(&path)?);
    if entry.method == 8 {
        inflate(BufReader::new(input), &mut output, entry)?;
    } else if entry.stored_size != entry.size || io::copy(&mut input, &mut output)? != entry.size {
        return Err(bad("Incorrect stored ZIP size"));
    }
    if output.crc().sum() != entry.crc {
        return Err(bad(format!(
            "Bad CRC-32 for file {}",
            crate::py::repr_str(&entry.name)
        )));
    }
    Ok(())
}

/// Unpack a profile zip beside it (`NAME.zip` → `NAME/`); return the capture directory inside.
pub fn unpack(archive: &Path) -> io::Result<PathBuf> {
    let _stall = stilra_log::StallGuard::start("profile", "unpack", 5_000);
    let mut file = File::open(archive).map_err(|error| crate::host::os_error(error, archive))?;
    let (found, directory_start) = entries(&mut file)?;
    let target = archive.with_extension("");
    let Some(capture) = found
        .iter()
        .map(|entry| entry.name.as_str())
        .filter(|name| name.ends_with("/capture.json"))
        .min_by_key(|name| name.len())
    else {
        return Err(value_error(format!(
            "{} holds no capture.json",
            archive.display()
        )));
    };

    let stage = stilra_os_files::file_tree::Stage::beside(archive)?;
    let payload = stage.path().join("profile");
    fs::DirBuilder::new().mode(0o700).create(&payload)?;
    for entry in &found {
        extract(&mut file, entry, &payload, directory_start)?;
    }

    // Only publish after every member validates. Never delete an existing sibling.
    for attempt in 1..100 {
        let mut name = target.as_os_str().to_owned();
        if attempt > 1 {
            name.push(format!("-{attempt}"));
        }
        let destination = PathBuf::from(name);
        match stilra_sys::rename::exclusive(&payload, &destination) {
            Ok(()) => {
                let mut directory = member_path(&destination, capture);
                directory.pop();
                return Ok(directory);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("Too many existing profile directories"))
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
pub fn write_stored(path: &Path, files: &[(&str, &[u8])]) {
    let mut out = Vec::new();
    let mut central = Vec::new();

    for (name, data) in files {
        let offset = out.len() as u32;
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let crc = crc.sum();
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
    #[test]
    fn crc_matches_zlib() {
        let mut crc = flate2::Crc::new();
        crc.update(b"1234");
        crc.update(b"56789");
        assert_eq!(crc.sum(), 0xcbf4_3926);
    }
}
