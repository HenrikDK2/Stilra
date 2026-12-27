use std::{collections::BTreeMap, ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

use stilra_dbus::{Value, object_manager::Objects};
use stilra_os_files::mountinfo::device_number;

pub(super) const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
pub(super) const BLOCK: &str = "org.freedesktop.UDisks2.Block";
pub(super) const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";
pub(super) const ENCRYPTED: &str = "org.freedesktop.UDisks2.Encrypted";

/// One exported drive and its filesystem-capable blocks.
/// ```
/// use stilra_udisks::Disk;
/// let size = |disk: &Disk| disk.size;
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    pub path: String,
    pub model: String,
    pub size: u64,
    pub removable: bool,
    pub can_power_off: bool,
    pub volumes: Vec<Volume>,
    /// Encrypted blocks that are unlocked; the drive is in use until they are locked.
    pub unlocked: Vec<String>,
}

/// A filesystem-bearing block, with its Linux device number and mount points.
/// ```
/// use stilra_udisks::Volume;
/// let is_mounted = |volume: &Volume| !volume.mounts.is_empty();
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    pub path: String,
    pub device: [u32; 2],
    pub label: String,
    pub size: u64,
    pub mounts: Vec<PathBuf>,
}

impl Disk {
    pub fn can_eject(&self) -> bool {
        self.removable && self.can_power_off
    }
}

pub(super) fn disks(objects: &Objects) -> BTreeMap<String, Disk> {
    let mut disks: BTreeMap<_, _> = objects
        .all(DRIVE)
        .map(|(path, properties)| {
            let disk = Disk {
                path: path.into(),
                model: sanitize_device_text(properties.string("Model").unwrap_or_default()),
                size: properties.wide_number("Size").unwrap_or_default(),
                removable: properties.flag("Removable").unwrap_or(false),
                can_power_off: can_power_off(objects, path),
                volumes: Vec::new(),
                unlocked: Vec::new(),
            };

            (path.to_owned(), disk)
        })
        .collect();

    for (path, block) in objects.all(BLOCK) {
        let backing = block
            .string("CryptoBackingDevice")
            .filter(|backing| *backing != "/");
        let disk_path = block
            .string("Drive")
            .filter(|drive| *drive != "/")
            .or_else(|| objects.get(backing?, BLOCK)?.string("Drive"));
        let Some(disk) = disk_path.and_then(|drive| disks.get_mut(drive)) else {
            continue;
        };

        if let Some(backing) = backing {
            disk.unlocked.push(backing.into());
        }

        let Some(filesystem) = objects.get(path, FILESYSTEM) else {
            continue;
        };

        if block.flag("HintIgnore") == Some(true) {
            continue;
        }

        let Some(number) = block.wide_number("DeviceNumber") else {
            continue;
        };

        let mounts = match filesystem.get("MountPoints") {
            Some(Value::Array(_, paths)) => paths.iter().filter_map(byte_path).collect(),
            _ => Vec::new(),
        };

        disk.volumes.push(Volume {
            path: path.into(),
            device: device_number(number),
            label: sanitize_device_text(block.string("IdLabel").unwrap_or_default()),
            size: block.wide_number("Size").unwrap_or_default(),
            mounts,
        });
    }

    disks.retain(|_, disk| !disk.volumes.is_empty());

    disks
}

pub(crate) fn sanitize_device_text(raw: &str) -> String {
    const MAX_CHARS: usize = 128;

    raw.trim()
        .chars()
        .filter(|&ch| !stilra_announce::reorders(ch))
        .take(MAX_CHARS)
        .collect()
}

/// UDisks powers off every drive in the same sibling group. Only power off an independent drive.
pub(crate) fn can_power_off(objects: &Objects, path: &str) -> bool {
    let Some(drive) = objects.get(path, DRIVE) else {
        return false;
    };

    drive.flag("CanPowerOff") == Some(true)
        && !drive.string("SiblingId").is_some_and(|id| {
            !id.is_empty()
                && objects
                    .all(DRIVE)
                    .any(|(other, drive)| other != path && drive.string("SiblingId") == Some(id))
        })
}

pub(super) fn byte_path(value: &Value) -> Option<PathBuf> {
    let Value::Array(_, bytes) = value else {
        return None;
    };

    let (terminator, bytes) = bytes.split_last()?;
    if *terminator != Value::Byte(0) {
        return None;
    }
    let bytes = bytes
        .iter()
        .map(|value| match value {
            Value::Byte(byte) if *byte != 0 => Some(*byte),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    let path = PathBuf::from(OsString::from_vec(bytes));

    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, steps};

    const STICK: &str = "/drives/Stick";
    const LOCKED: &str = "/block_devices/sdb1";
    const OPENED: &str = "/block_devices/dm_2d3";

    fn add(objects: &mut Objects, path: &str, interface: &str, properties: Vec<(&str, Value)>) {
        let properties = properties
            .into_iter()
            .map(|(key, value)| (key.into(), value));
        objects.replace(path.into(), interface.into(), Value::dict_sv(properties));
    }

    /// A stick with one encrypted partition that is unlocked, mounted or not.
    fn encrypted(mounted: bool) -> Objects {
        let place = |path: &str| Value::Path(path.into());
        let mut objects = Objects::default();
        let drive = vec![
            ("Removable", Value::Bool(true)),
            ("CanPowerOff", Value::Bool(true)),
        ];
        add(&mut objects, STICK, DRIVE, drive);
        let block = vec![
            ("Drive", place(STICK)),
            ("CryptoBackingDevice", place("/")),
            ("DeviceNumber", Value::U64(1)),
        ];
        add(&mut objects, LOCKED, BLOCK, block);
        let block = vec![
            ("Drive", place("/")),
            ("CryptoBackingDevice", place(LOCKED)),
            ("DeviceNumber", Value::U64(2)),
        ];
        add(&mut objects, OPENED, BLOCK, block);
        let bytes = b"/mnt/stick\0".map(Value::Byte).to_vec();
        let byte = stilra_dbus::Type::Basic('y');
        let points = if mounted {
            vec![Value::Array(byte.clone(), bytes)]
        } else {
            Vec::new()
        };
        let points = Value::Array(stilra_dbus::Type::Array(Box::new(byte)), points);
        add(
            &mut objects,
            OPENED,
            FILESYSTEM,
            vec![("MountPoints", points)],
        );
        objects
    }

    #[test]
    fn ejecting_an_unlocked_drive_locks_it_before_the_power_goes() {
        let calls = |mounted, action| {
            let disks = disks(&encrypted(mounted));
            steps(&disks[STICK], action)
                .into_iter()
                .map(|step| (step.method, step.path))
                .collect::<Vec<_>>()
        };
        let lock = ("Lock", LOCKED.to_owned());
        let power = ("PowerOff", STICK.to_owned());
        let unmount = ("Unmount", OPENED.to_owned());

        assert_eq!(
            calls(true, Action::Eject),
            [unmount.clone(), lock.clone(), power.clone()]
        );
        assert_eq!(calls(false, Action::Eject), [lock, power]);
        // Unmounting alone keeps the drive open for the next mount.
        assert_eq!(calls(true, Action::Unmount), [unmount]);
    }

    #[test]
    fn a_mounted_sibling_prevents_sidebar_poweroff_without_disabling_unmount() {
        const SIBLING: &str = "/drives/Sibling";
        let caps = || {
            vec![
                ("Removable", Value::Bool(true)),
                ("CanPowerOff", Value::Bool(true)),
                ("SiblingId", Value::String("shared-power".into())),
            ]
        };
        let mut objects = encrypted(true);
        add(&mut objects, STICK, DRIVE, caps());
        assert!(disks(&objects)[STICK].can_eject());

        add(&mut objects, SIBLING, DRIVE, caps());
        add(
            &mut objects,
            "/block_devices/sibling",
            BLOCK,
            vec![
                ("Drive", Value::Path(SIBLING.into())),
                ("DeviceNumber", Value::U64(3)),
            ],
        );
        add(
            &mut objects,
            "/block_devices/sibling",
            FILESYSTEM,
            vec![(
                "MountPoints",
                Value::Array(
                    stilra_dbus::Type::parse("ay").unwrap().remove(0),
                    vec![Value::Array(
                        stilra_dbus::Type::Basic('y'),
                        b"/mnt/sibling\0".map(Value::Byte).to_vec(),
                    )],
                ),
            )],
        );
        let disks = disks(&objects);
        assert!(!disks[SIBLING].volumes[0].mounts.is_empty());
        assert!(!disks[STICK].can_eject());
        assert!(!disks[SIBLING].can_eject());
        assert!(steps(&disks[STICK], Action::Eject).is_empty());
        assert_eq!(steps(&disks[STICK], Action::Unmount)[0].method, "Unmount");
    }

    #[test]
    fn sanitize_device_text_strips_control_and_bidi_characters() {
        assert_eq!(
            sanitize_device_text("  SanDisk\x1b[31m\u{202E} Ultra\n "),
            "SanDisk[31m Ultra"
        );
        assert_eq!(sanitize_device_text(&"x".repeat(200)).chars().count(), 128);
    }
}

#[cfg(test)]
#[test]
fn malformed_device_paths_are_never_truncated_to_a_valid_prefix() {
    let path = |bytes: Vec<Value>| Value::Array(stilra_dbus::Type::Basic('y'), bytes);
    let valid = b"/mnt/device\0".map(Value::Byte).to_vec();
    assert_eq!(
        byte_path(&path(valid.clone())),
        Some(PathBuf::from("/mnt/device"))
    );
    let mut trailing = valid.clone();
    trailing.extend([Value::Byte(b'x'), Value::Byte(0)]);
    let mut wrong_type = valid.clone();
    wrong_type[4] = Value::U64(0);
    for bytes in [trailing, wrong_type, valid[..valid.len() - 1].to_vec()] {
        assert_eq!(byte_path(&path(bytes)), None);
    }
}
