use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

use stilra_dbus::{Value, object_manager::Objects};

use crate::model::{BLOCK, DRIVE, FILESYSTEM, byte_path, unsigned};

const PARTITION: &str = "org.freedesktop.UDisks2.Partition";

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
    ["/", "/boot", "/efi", "/home"]
        .into_iter()
        .any(|root| path == Path::new(root) || root != "/" && path.starts_with(root))
}

pub(super) fn targets(objects: &Objects, generation: u64) -> io::Result<Vec<Target>> {
    let mounts = fs::read("/proc/self/mountinfo")?;
    let mut system = BTreeSet::new();
    let mut btrfs = false;

    for mount in stilra_os::mountinfo::parse(&mounts).filter(|mount| protected(&mount.point)) {
        if matches!(mount.filesystem.as_str(), "zfs" | "bcachefs") {
            return Ok(Vec::new());
        }

        system.insert(mount.device);
        btrfs |= mount.filesystem == "btrfs";
    }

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
        let Value::U64(number) = block.get("DeviceNumber")? else {
            return None;
        };

        if block.flag("HintSystem") != Some(false)
            || block.flag("HintIgnore") != Some(false)
            || system.contains(&device_number(*number)) && *number != 0
            || mounts(objects, path_on_bus)?
                .iter()
                .any(|path| protected(path))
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

            whole = Some((path_on_bus, block, *number));
        }
    }

    let (block_path, block, number) = whole?;
    let size = unsigned(block.get("Size"));

    if size == 0 || !kernel_eligible(number, system) {
        return None;
    }

    let vendor = drive.string("Vendor").unwrap_or_default();
    let model = drive.string("Model").unwrap_or_default();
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
        media_since: unsigned(drive.get("TimeMediaDetected")),
        drive_since: unsigned(drive.get("TimeDetected")),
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

fn device_number(number: u64) -> [u32; 2] {
    [
        (((number >> 8) & 0xfff) | ((number >> 32) & 0xffff_f000)) as u32,
        ((number & 0xff) | ((number >> 12) & 0xffff_ff00)) as u32,
    ]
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
