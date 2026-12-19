use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs, io,
    os::unix::{ffi::OsStringExt, fs::MetadataExt},
    path::{Path, PathBuf},
};

use stilra_dbus::{Value, object_manager::Objects};

use crate::model::{BLOCK, DRIVE, FILESYSTEM, byte_path, device_number};

const PARTITION: &str = "org.freedesktop.UDisks2.Partition";
const SWAPSPACE: &str = "org.freedesktop.UDisks2.Swapspace";

const PROTECTED_ROOTS: &[&str] = &[
    "/", "/boot", "/efi", "/home", "/nix", "/usr", "/var", "/etc", "/opt", "/srv", "/root", "/bin",
    "/sbin", "/lib", "/lib64",
];

/// A whole drive and the identity checked again before each operation.
/// ```
/// let fits = |target: &stilra_udisks::flash::Target| target.size >= 1024;
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    pub device: PathBuf,
    pub size: u64,
    pub(super) drive: String,
    pub(super) block: String,
    pub(super) number: u64,
    pub(super) media_since: u64,
    pub(super) drive_since: u64,
    pub(super) id: String,
    pub(super) eject: Option<&'static str>,
    pub(super) generation: u64,
}

impl Target {
    pub fn can_eject(&self) -> bool {
        self.eject.is_some()
    }

    pub fn same_drive(&self, other: &Self) -> bool {
        self.generation == other.generation
            && self.drive == other.drive
            && self.block == other.block
            && self.number == other.number
            && self.media_since == other.media_since
            && self.drive_since == other.drive_since
    }
}

pub(super) fn protected(path: &Path) -> bool {
    PROTECTED_ROOTS
        .iter()
        .any(|root| path == Path::new(root) || *root != "/" && path.starts_with(root))
}

fn unescape_proc_path(raw: &[u8]) -> PathBuf {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;

    while i < raw.len() {
        if raw[i] == b'\\'
            && i + 3 < raw.len()
            && raw[i + 1..i + 4].iter().all(|b| matches!(b, b'0'..=b'7'))
        {
            let byte =
                ((raw[i + 1] - b'0') << 6) | ((raw[i + 2] - b'0') << 3) | (raw[i + 3] - b'0');
            out.push(byte);
            i += 4;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }

    PathBuf::from(OsString::from_vec(out))
}

fn swap_devices_from(
    raw: &[u8],
    mut resolve: impl FnMut(&Path, bool) -> io::Result<[u32; 2]>,
) -> io::Result<Vec<[u32; 2]>> {
    let mut lines = raw.split(|&b| b == b'\n');
    let Some(header) = lines.next() else {
        return Err(io::Error::other("Empty /proc/swaps"));
    };

    if !header.starts_with(b"Filename") {
        return Err(io::Error::other("Malformed /proc/swaps header"));
    }

    let mut devices = Vec::new();

    for line in lines {
        let mut fields = line
            .split(|&b| b == b' ' || b == b'\t')
            .filter(|f| !f.is_empty());
        let Some(filename) = fields.next() else {
            continue;
        };
        let Some(kind) = fields.next() else {
            return Err(io::Error::other("Malformed /proc/swaps entry"));
        };
        let is_partition = kind == b"partition";
        let path = unescape_proc_path(filename);
        devices.push(resolve(&path, is_partition)?);
    }

    Ok(devices)
}

/// Returns `Ok(None)` when a protected mount or active swap resides on a
/// multi-device filesystem (`zfs`/`bcachefs`) whose members cannot be enumerated,
/// signalling the caller to fail closed with an empty target list.
fn collect_protected_devices(
    mounts_raw: &[u8],
    swaps_raw: &[u8],
    resolve_swap: impl FnMut(&Path, bool) -> io::Result<[u32; 2]>,
) -> io::Result<Option<(BTreeSet<[u32; 2]>, bool)>> {
    let parsed_mounts: Vec<_> = stilra_os::mountinfo::parse(mounts_raw).collect();
    let mut system = BTreeSet::new();
    let mut btrfs = false;

    for mount in parsed_mounts.iter().filter(|mount| protected(&mount.point)) {
        if matches!(mount.filesystem.as_str(), "zfs" | "bcachefs") {
            return Ok(None);
        }

        system.insert(mount.device);
        btrfs |= mount.filesystem == "btrfs";
    }

    for device in swap_devices_from(swaps_raw, resolve_swap)? {
        system.insert(device);

        for mount in parsed_mounts.iter().filter(|mount| mount.device == device) {
            if matches!(mount.filesystem.as_str(), "zfs" | "bcachefs") {
                return Ok(None);
            }

            btrfs |= mount.filesystem == "btrfs";
        }
    }

    Ok(Some((system, btrfs)))
}

pub(super) fn targets(objects: &Objects, generation: u64) -> io::Result<Vec<Target>> {
    let mounts = fs::read("/proc/self/mountinfo")?;
    let swaps = fs::read("/proc/swaps")?;
    let Some((mut system, btrfs)) = collect_protected_devices(&mounts, &swaps, |path, is_part| {
        let meta = fs::metadata(path)?;
        let raw = if is_part { meta.rdev() } else { meta.dev() };
        Ok(device_number(raw))
    })?
    else {
        return Ok(Vec::new());
    };

    if btrfs {
        // Mountinfo can report an anonymous dev_t for a multi-device filesystem.
        // Protect every member of every mounted Btrfs filesystem in this case.
        for filesystem in fs::read_dir("/sys/fs/btrfs")? {
            let devices = filesystem?.path().join("devices");

            if !devices.is_dir() {
                continue;
            }

            for device in fs::read_dir(devices)? {
                let id = fs::read_to_string(device?.path().join("dev"))?;
                let (major, minor) = id
                    .trim()
                    .split_once(':')
                    .ok_or_else(|| io::Error::other("Could not identify Btrfs device"))?;
                let numbers = [major.parse(), minor.parse()];
                let [Ok(major), Ok(minor)] = numbers else {
                    return Err(io::Error::other("Could not identify Btrfs device"));
                };

                system.insert([major, minor]);
            }
        }
    }

    Ok(objects
        .all(DRIVE)
        .filter_map(|(path, _)| target(objects, path, &system, generation))
        .collect())
}

fn target(
    objects: &Objects,
    path: &str,
    system: &BTreeSet<[u32; 2]>,
    generation: u64,
) -> Option<Target> {
    let drive = objects.get(path, DRIVE)?;

    if !(drive.flag("Removable") == Some(true)
        || matches!(drive.string("ConnectionBus"), Some("usb" | "ieee1394")))
        || drive.flag("MediaAvailable") != Some(true)
        || drive.flag("Optical") != Some(false)
    {
        return None;
    }

    let mut whole = None;

    for (path_on_bus, block) in objects
        .all(BLOCK)
        .filter(|(_, block)| block.string("Drive") == Some(path))
    {
        let number = block.wide_number("DeviceNumber")?;

        if block.flag("HintSystem") != Some(false)
            || block.flag("HintIgnore") != Some(false)
            || system.contains(&device_number(number)) && number != 0
            || mounts(objects, path_on_bus)?
                .iter()
                .any(|path| protected(path))
            || objects
                .get(path_on_bus, SWAPSPACE)
                .is_some_and(|swap| swap.flag("Active") == Some(true))
            || objects
                .all(BLOCK)
                .any(|(_, candidate)| candidate.string("CryptoBackingDevice") == Some(path_on_bus))
        {
            return None;
        }

        if objects.get(path_on_bus, PARTITION).is_none() {
            if whole.is_some() || block.flag("ReadOnly") != Some(false) {
                return None;
            }

            whole = Some((path_on_bus, block, number));
        }
    }

    let (block_path, block, number) = whole?;
    let size = block.wide_number("Size").unwrap_or_default();

    if size == 0 || !kernel_eligible(number, system) {
        return None;
    }

    let vendor = crate::model::sanitize_device_text(drive.string("Vendor").unwrap_or_default());
    let model = crate::model::sanitize_device_text(drive.string("Model").unwrap_or_default());
    let eject = if drive.flag("CanPowerOff") == Some(true)
        && !drive.string("SiblingId").is_some_and(|id| {
            !id.is_empty()
                && objects
                    .all(DRIVE)
                    .any(|(other, drive)| other != path && drive.string("SiblingId") == Some(id))
        }) {
        Some("PowerOff")
    } else if drive.flag("Ejectable") == Some(true) {
        Some("Eject")
    } else {
        None
    };

    Some(Target {
        name: format!("{vendor} {model}").trim().into(),
        device: byte_path(block.get("Device")?)?,
        size,
        drive: path.into(),
        block: block_path.into(),
        number,
        media_since: drive.wide_number("TimeMediaDetected").unwrap_or_default(),
        drive_since: drive.wide_number("TimeDetected").unwrap_or_default(),
        id: block.string("Id")?.into(),
        eject,
        generation,
    })
}

pub(super) fn mounts(objects: &Objects, path: &str) -> Option<Vec<PathBuf>> {
    let Some(filesystem) = objects.get(path, FILESYSTEM) else {
        return Some(Vec::new());
    };

    match filesystem.get("MountPoints")? {
        Value::Array(_, paths) => paths.iter().map(byte_path).collect(),
        _ => None,
    }
}

fn kernel_eligible(number: u64, system: &BTreeSet<[u32; 2]>) -> bool {
    // A regular-file fixture uses 0; a real descriptor must match its dev_t.
    if number == 0 {
        return true;
    }

    let [major, minor] = device_number(number);
    let path = PathBuf::from(format!("/sys/dev/block/{major}:{minor}"));

    check_topology(&path, system).unwrap_or(false)
}

fn check_topology(path: &Path, system: &BTreeSet<[u32; 2]>) -> io::Result<bool> {
    if path.join("partition").exists() || fs::read_dir(path.join("holders"))?.next().is_some() {
        return Ok(false);
    }

    for entry in fs::read_dir(path)? {
        let child = entry?.path();

        if !child.join("partition").exists() {
            continue;
        }

        let dev = fs::read_to_string(child.join("dev"))?;
        let is_system = system
            .iter()
            .any(|[major, minor]| dev.trim() == format!("{major}:{minor}"));

        if is_system || fs::read_dir(child.join("holders"))?.next().is_some() {
            return Ok(false);
        }
    }

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_covers_all_system_mounts_and_allows_removable_media() {
        for path in [
            "/",
            "/boot",
            "/boot/efi",
            "/efi",
            "/home",
            "/home/user",
            "/nix",
            "/nix/store",
            "/usr",
            "/usr/local",
            "/var",
            "/var/log",
            "/etc",
            "/etc/nixos",
            "/opt",
            "/srv",
            "/root",
            "/bin",
            "/sbin",
            "/lib",
            "/lib64",
        ] {
            assert!(
                protected(Path::new(path)),
                "{path} must be protected from flashing"
            );
        }

        for removable in ["/run/media/user/USB", "/mnt/usb", "/media/disk", "/var2"] {
            assert!(
                !protected(Path::new(removable)),
                "{removable} should not be classified as a system mount"
            );
        }
    }

    #[test]
    fn swap_devices_from_extracts_partitions_files_and_fails_closed() {
        let table = b"Filename\t\t\t\tType\t\tSize\t\tUsed\t\tPriority\n\
                      /dev/sda2                               partition\t8388604\t\t0\t\t-2\n\
                      /mnt/my\\040usb/swapfile                 file\t\t2097148\t\t0\t\t-3\n";

        let mut seen = Vec::new();
        let devices = swap_devices_from(table, |path, is_partition| {
            seen.push((path.to_path_buf(), is_partition));
            Ok(if is_partition { [8, 2] } else { [8, 17] })
        })
        .unwrap();

        assert_eq!(devices, vec![[8, 2], [8, 17]]);
        assert_eq!(
            seen,
            vec![
                (PathBuf::from("/dev/sda2"), true),
                (PathBuf::from("/mnt/my usb/swapfile"), false),
            ]
        );

        // Failing resolver (e.g. unidentifiable live swap device) must fail closed.
        let err = swap_devices_from(table, |_, _| Err(io::Error::other("stat failed")));
        assert!(err.is_err());

        // Malformed /proc/swaps line must fail closed.
        let malformed = b"Filename Type Size Used Priority\n/dev/sda2\n";
        assert!(swap_devices_from(malformed, |_, _| Ok([8, 2])).is_err());

        // Empty or headerless /proc/swaps must fail closed.
        assert!(swap_devices_from(b"", |_, _| Ok([8, 2])).is_err());
        assert!(swap_devices_from(b"/dev/sda2 partition 1024 0 -2\n", |_, _| Ok([8, 2])).is_err());
    }

    #[test]
    fn swapfile_on_non_protected_btrfs_zfs_or_bcachefs_mount_is_protected() {
        let swaps = b"Filename Type Size Used Priority\n/mnt/usb/swapfile file 2097148 0 -2\n";

        // Swapfile on a removable Btrfs mount (anonymous dev 0:42) must trigger Btrfs scanning.
        let btrfs_mounts = b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
                             42 21 0:42 / /mnt/usb rw - btrfs /dev/sdb1 rw\n";
        let (system, btrfs) = collect_protected_devices(btrfs_mounts, swaps, |_, _| Ok([0, 42]))
            .unwrap()
            .expect("btrfs returns device set with btrfs=true");
        assert!(btrfs, "btrfs swapfile on /mnt/usb must set btrfs = true");
        assert!(system.contains(&[0, 42]));

        // Swapfile on a removable ZFS or bcachefs mount must fail closed (Ok(None)).
        for fs_type in ["zfs", "bcachefs"] {
            let mounts = format!(
                "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
                 42 21 0:42 / /mnt/usb rw - {fs_type} pool/usb rw\n"
            );
            let result =
                collect_protected_devices(mounts.as_bytes(), swaps, |_, _| Ok([0, 42])).unwrap();
            assert!(
                result.is_none(),
                "{fs_type} swapfile on /mnt/usb must fail closed"
            );
        }
    }
}
