//! Records in Linux /proc/self/mountinfo.

use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

/// One mounted filesystem, including its device identity and mount point.
///
/// ```text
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

#[cfg(test)]
mod tests {
    use super::parse;
    use std::path::Path;

    #[test]
    fn empty_input_has_no_mounts() {
        assert_eq!(parse(b"").count(), 0);
        assert_eq!(parse(b"\n\n").count(), 0);
    }

    #[test]
    fn decodes_escaped_paths_and_bind_roots() {
        let source = b"30 1 259:2 /nix/store /nix/store ro master:15 - ext4 /dev/nvme0n1p2 rw\n\
            31 1 8:17 / /run/media/me/My\\040Disk rw - vfat /dev/sdb1 rw\n";
        let mounts: Vec<_> = parse(source).collect();
        assert_eq!(mounts[0].root, Path::new("/nix/store"));
        assert_eq!(mounts[0].source, Path::new("/dev/nvme0n1p2"));
        assert_eq!(mounts[1].point, Path::new("/run/media/me/My Disk"));
        assert_eq!(mounts[1].device, [8, 17]);
    }

    #[test]
    fn handles_missing_and_many_optional_fields() {
        let none = b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n";
        let many = b"21 1 8:1 / / rw shared:1 master:2 propagate_from:3 - ext4 /dev/sda1 rw\n";
        assert_eq!(parse(none).next().unwrap().filesystem, "ext4");
        assert_eq!(parse(many).next().unwrap().source, Path::new("/dev/sda1"));
    }

    #[test]
    fn skips_malformed_lines() {
        let source = b"garbage\n21 1 8:x / / rw - ext4 /dev/sda1 rw\n\
            22 1 8:1 / /a\\09 rw - ext4 s rw\n23 1 8:1 / /b rw ext4 /dev/sda1\n\
            24 1 4294967295:0 / /c rw - tmpfs tmpfs rw\n";
        let points: Vec<_> = parse(source).map(|mount| mount.point).collect();
        assert_eq!(points, [Path::new("/c")]);
    }
}
