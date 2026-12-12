//! Check the archive our own bsdtar just wrote, before publishing it. libarchive
//! leaves directories and zero-length files unencrypted. Reject links (their targets
//! would be plain text), archives with no protected data and any plaintext payload.
use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::Path,
};

use stilra_sys::fs::open_regular;

use super::Progress;

fn invalid() -> io::Error {
    io::Error::other("Could not verify AES-256 encryption of the ZIP archive")
}

fn read<const N: usize>(source: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    source.read_exact(&mut bytes)?;
    Ok(bytes)
}

// bsdtar writes a single disk with no archive comment. ZIP64 appends a
// locator immediately before the regular end-of-central-directory record.
fn directory(file: &mut File) -> io::Result<(u64, u64)> {
    file.seek(SeekFrom::End(-22))?;
    let end = read::<22>(file)?;
    if &end[..4] != b"PK\x05\x06" || end[20..] != [0, 0] {
        return Err(invalid());
    }
    let count = u16::from_le_bytes([end[10], end[11]]);
    let offset = u32::from_le_bytes(end[16..20].try_into().unwrap());
    if count != u16::MAX && offset != u32::MAX {
        return Ok((offset.into(), count.into()));
    }

    file.seek(SeekFrom::End(-42))?;
    let locator = read::<20>(file)?;
    if &locator[..4] != b"PK\x06\x07" {
        return Err(invalid());
    }
    file.seek(SeekFrom::Start(u64::from_le_bytes(
        locator[8..16].try_into().unwrap(),
    )))?;
    let record = read::<56>(file)?;
    if &record[..4] != b"PK\x06\x06" {
        return Err(invalid());
    }
    Ok((
        u64::from_le_bytes(record[48..56].try_into().unwrap()),
        u64::from_le_bytes(record[32..40].try_into().unwrap()),
    ))
}

fn aes256(mut extra: &[u8]) -> bool {
    while let [tag_lo, tag_hi, len_lo, len_hi, rest @ ..] = extra {
        let length = usize::from(u16::from_le_bytes([*len_lo, *len_hi]));
        let Some((field, tail)) = rest.split_at_checked(length) else {
            return false;
        };
        // WinZip AES extra field 0x9901, AE-1 or AE-2, strength 3 = 256 bits.
        if (*tag_lo, *tag_hi) == (1, 0x99) {
            return matches!(field, [1 | 2, 0, b'A', b'E', 3, _, _]);
        }
        extra = tail;
    }
    false
}

pub(super) fn verify(path: &Path, progress: &Progress) -> io::Result<()> {
    let mut file = open_regular(path)?;
    let (offset, count) = directory(&mut file)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut reader = BufReader::new(file);
    let mut extra = Vec::new();
    let mut protected = false;
    for _ in 0..count {
        progress.checkpoint()?;
        let header = read::<46>(&mut reader)?;
        if &header[..4] != b"PK\x01\x02" {
            return Err(invalid());
        }
        let length = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
        reader.seek_relative(length(28).into())?;
        extra.resize(length(30).into(), 0);
        reader.read_exact(&mut extra)?;
        reader.seek_relative(length(32).into())?;

        if header[24..28] != [0; 4] {
            if header[8] & 1 == 0 || length(10) != 99 || !aes256(&extra) {
                return Err(invalid());
            }
            protected = true;
        }
    }
    if !protected {
        return Err(io::Error::other(
            "Encryption requires at least one non-empty file",
        ));
    }
    Ok(())
}
