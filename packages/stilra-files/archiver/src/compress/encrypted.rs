//! Check the archive our own bsdtar just wrote, before publishing it. libarchive
//! leaves directories and zero-length files unencrypted. Reject links (their targets
//! would be plain text), archives with no protected data and any plaintext payload.
use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::Path,
    process::Command,
};

use stilra_sys::fs::open_regular;

use super::Progress;

/// The password goes to the build-time package, or a verified system
/// installation in standalone builds. Never consult runtime PATH or the
/// ordinary archive command. Do not pass loader or plugin overrides.
pub(super) fn command() -> io::Result<Command> {
    match option_env!("STILRA_ZIP_BSDTAR") {
        Some(path) => trusted_command(&[path]),
        None => trusted_command(&[
            "/usr/bin/bsdtar",
            "/usr/local/bin/bsdtar",
            "/run/current-system/sw/bin/bsdtar",
        ]),
    }
}

fn trusted_command(paths: &[&str]) -> io::Result<Command> {
    let path = paths
        .iter()
        .map(Path::new)
        .filter(|p| p.is_absolute() && p.file_name() == Some("bsdtar".as_ref()))
        .find_map(|p| stilra_os_files::permissions::verified_tool(p).ok())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "No trusted bsdtar for ZIP encryption",
            )
        })?;
    let mut command = Command::new(path);
    command.env_clear().env("LC_ALL", "C");
    Ok(command)
}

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
    let offset = u32::from_le_bytes([end[16], end[17], end[18], end[19]]);
    if count != u16::MAX && offset != u32::MAX {
        return Ok((offset.into(), count.into()));
    }

    file.seek(SeekFrom::End(-42))?;
    let locator = read::<20>(file)?;
    if &locator[..4] != b"PK\x06\x07" {
        return Err(invalid());
    }

    file.seek(SeekFrom::Start(u64::from_le_bytes([
        locator[8],
        locator[9],
        locator[10],
        locator[11],
        locator[12],
        locator[13],
        locator[14],
        locator[15],
    ])))?;
    let record = read::<56>(file)?;
    if &record[..4] != b"PK\x06\x06" {
        return Err(invalid());
    }
    Ok((
        u64::from_le_bytes([
            record[48], record[49], record[50], record[51], record[52], record[53], record[54],
            record[55],
        ]),
        u64::from_le_bytes([
            record[32], record[33], record[34], record[35], record[36], record[37], record[38],
            record[39],
        ]),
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

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn unavailable_or_untrusted_zip_helper_cancels_encryption() {
    let dir = stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".zip-helper-")
        .unwrap();
    let path = dir.path().join("bsdtar");
    let candidates = [path.to_str().unwrap(), "bsdtar"];
    assert_eq!(
        trusted_command(&candidates).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    std::fs::write(&path, "fixture").unwrap();
    assert_eq!(
        trusted_command(&candidates).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
}
