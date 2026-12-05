//! Records in Linux /proc/self/mountinfo.

use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

/// One mounted filesystem, including its device identity and mount point.
///
/// ```
/// use stilra_os::mountinfo::parse;
/// let mut mounts = parse(b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n");
/// assert_eq!(mounts.next().unwrap().device, [8, 1]);
/// ```
pub struct Mount {
    pub device: [u32; 2],
    pub root: PathBuf,
    pub point: PathBuf,
    pub filesystem: String,
    pub source: PathBuf,
}

/// Reads mountinfo, skipping malformed lines and decoding octal-escaped path bytes.
pub fn parse(source: &[u8]) -> impl Iterator<Item = Mount> + '_ {
    source.split(|&byte| byte == b'\n').filter_map(record)
}

fn record(line: &[u8]) -> Option<Mount> {
    let mut fields = line.split(|&byte| byte == b' ');
    let mut identity = fields.nth(2)?.splitn(2, |&byte| byte == b':');
    let device = [number(identity.next()?)?, number(identity.next()?)?];
    let root = path(fields.next()?)?;
    let point = path(fields.next()?)?;
    fields.find(|field| *field == b"-")?;
    let filesystem = std::str::from_utf8(fields.next()?).ok()?.to_owned();
    let source = path(fields.next()?)?;

    Some(Mount {
        device,
        root,
        point,
        filesystem,
        source,
    })
}

fn number(bytes: &[u8]) -> Option<u32> {
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

fn path(bytes: &[u8]) -> Option<PathBuf> {
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut bytes = bytes.iter().copied();

    while let Some(byte) = bytes.next() {
        if byte == b'\\' {
            let first = octal(bytes.next()?)?;
            let second = octal(bytes.next()?)?;
            let third = octal(bytes.next()?)?;
            decoded.push(first.checked_mul(64)? + second * 8 + third);
        } else {
            decoded.push(byte);
        }
    }

    Some(OsString::from_vec(decoded).into())
}

fn octal(byte: u8) -> Option<u8> {
    byte.checked_sub(b'0').filter(|&value| value < 8)
}
