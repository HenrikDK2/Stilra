//! Records in Linux /proc/self/mountinfo.

use std::{ffi::OsString, fs, io, os::unix::ffi::OsStringExt, path::Path, path::PathBuf};

pub use stilra_os_api::device_number;

/// Read the system mount snapshot, or its isolated counterpart in a device journey.
pub fn read_snapshot(kernel: impl FnOnce() -> io::Result<Vec<u8>>) -> io::Result<Vec<u8>> {
    match stilra_sys::fixture_var!("STILRA_FILES_MOUNTINFO") {
        Some(table) => fs::read(table),
        None => kernel(),
    }
}

/// Resolve a partition or mapped device to its underlying drive.
pub fn disk(part: OsString) -> OsString {
    let block = Path::new("/sys/class/block").join(&part);

    if let Some(slave) = fs::read_dir(block.join("slaves"))
        .ok()
        .and_then(|mut items| items.next())
        && let Ok(slave) = slave
    {
        return parent_disk(slave.file_name());
    }

    parent_disk(part)
}

/// Check the backing drive for a file metadata device identifier.
pub fn removable(device: u64) -> bool {
    block_name(device_number(device)).is_some_and(|name| disk_removable(&disk(name)))
}

/// Look up a kernel device by major and minor number.
pub fn block_name([major, minor]: [u32; 2]) -> Option<OsString> {
    fs::canonicalize(format!("/sys/dev/block/{major}:{minor}"))
        .ok()
        .and_then(|path| path.file_name().map(OsString::from))
}

/// Read the kernel removable flag for a drive.
pub fn disk_removable(name: &OsString) -> bool {
    fs::read_to_string(Path::new("/sys/class/block").join(name).join("removable"))
        .ok()
        .is_some_and(|value| value.trim() == "1")
}

fn parent_disk(part: OsString) -> OsString {
    let block = Path::new("/sys/class/block").join(&part);

    if block.join("partition").is_file()
        && let Ok(path) = block.canonicalize()
        && let Some(parent) = path.parent().and_then(Path::file_name)
    {
        return parent.to_owned();
    }

    part
}

/// One mounted filesystem, including its device identity and mount point.
///
/// ```text
/// use stilra_os_files::mountinfo::parse;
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

/// How an ordinary file operation can reach a mount. This is a hint for
/// automatic reads, never proof that a path is trusted or safe to export.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Filesystem {
    Local,
    Network,
    Automount,
    Fuse,
    FuseBlock,
    Other,
}

/// Classify the deepest matching mount from a snapshot without probing the path.
pub fn filesystem(mounts: &[Mount], path: &Path) -> Option<Filesystem> {
    let mount = mounts
        .iter()
        .filter(|mount| path.starts_with(&mount.point))
        .max_by_key(|mount| mount.point.components().count())?;
    Some(match mount.filesystem.as_str() {
        "nfs" | "nfs4" | "cifs" | "smb3" | "smbfs" | "sshfs" | "9p" | "ceph" => Filesystem::Network,
        "autofs" => Filesystem::Automount,
        "fuseblk" => Filesystem::FuseBlock,
        name if name.starts_with("fuse") => Filesystem::Fuse,
        "ext2" | "ext3" | "ext4" | "btrfs" | "xfs" | "zfs" | "f2fs" | "vfat" | "exfat"
        | "ntfs3" => Filesystem::Local,
        _ => Filesystem::Other,
    })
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
    fn deepest_mount_controls_access_classification() {
        use super::{Filesystem::*, filesystem};
        let path = Path::new("/data/child");
        assert_eq!(filesystem(&[], path), None);
        for (fs, expected) in [
            ("nfs", Network),
            ("nfs4", Network),
            ("cifs", Network),
            ("smb3", Network),
            ("sshfs", Network),
            ("smbfs", Network),
            ("9p", Network),
            ("ceph", Network),
            ("autofs", Automount),
            ("fuse", Fuse),
            ("fuse.sshfs", Fuse),
            ("fuseblk", FuseBlock),
            ("tmpfs", Other),
            ("unknown", Other),
            ("ext4", Local),
        ] {
            let source = format!("1 0 8:1 / / rw - ext4 root rw\n2 1 0:2 / /data rw - {fs} x rw\n");
            let mounts: Vec<_> = parse(source.as_bytes()).collect();
            assert_eq!(filesystem(&mounts, path), Some(expected), "{fs}");
            assert_eq!(filesystem(&mounts, Path::new("/database")), Some(Local));
        }
    }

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
