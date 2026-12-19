use std::{collections::BTreeMap, ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

use stilra_dbus::{Value, object_manager::Objects};

pub(super) const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
pub(super) const BLOCK: &str = "org.freedesktop.UDisks2.Block";
pub(super) const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";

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

pub(super) fn disks(objects: &Objects) -> BTreeMap<String, Disk> {
    let mut disks: BTreeMap<_, _> = objects
        .all(DRIVE)
        .map(|(path, properties)| {
            let disk = Disk {
                path: path.into(),
                model: sanitize_device_text(properties.string("Model").unwrap_or_default()),
                size: properties.wide_number("Size").unwrap_or_default(),
                removable: properties.flag("Removable").unwrap_or(false),
                can_power_off: properties.flag("CanPowerOff").unwrap_or(false),
                volumes: Vec::new(),
            };

            (path.to_owned(), disk)
        })
        .collect();

    for (path, block) in objects.all(BLOCK) {
        let disk_path = block
            .string("Drive")
            .filter(|drive| *drive != "/")
            .or_else(|| {
                block
                    .string("CryptoBackingDevice")
                    .and_then(|backing| objects.get(backing, BLOCK)?.string("Drive"))
            });
        let (Some(disk), Some(filesystem)) = (
            disk_path.and_then(|drive| disks.get_mut(drive)),
            objects.get(path, FILESYSTEM),
        ) else {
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
        .filter(|ch| {
            !ch.is_control()
                && !matches!(
                    ch,
                    '\u{061C}'
                        | '\u{200E}'
                        | '\u{200F}'
                        | '\u{202A}'..='\u{202E}'
                        | '\u{2066}'..='\u{2069}'
                )
        })
        .take(MAX_CHARS)
        .collect()
}

pub(super) fn device_number(number: u64) -> [u32; 2] {
    [
        (((number >> 8) & 0xfff) | ((number >> 32) & 0xffff_f000)) as u32,
        ((number & 0xff) | ((number >> 12) & 0xffff_ff00)) as u32,
    ]
}

pub(super) fn byte_path(value: &Value) -> Option<PathBuf> {
    let Value::Array(_, bytes) = value else {
        return None;
    };

    let bytes = bytes
        .iter()
        .map_while(|value| match value {
            Value::Byte(byte) if *byte != 0 => Some(*byte),
            _ => None,
        })
        .collect();
    let path = PathBuf::from(OsString::from_vec(bytes));

    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::sanitize_device_text;

    #[test]
    fn sanitize_device_text_strips_control_and_bidi_characters() {
        assert_eq!(
            sanitize_device_text("  SanDisk\x1b[31m\u{202E} Ultra\n "),
            "SanDisk[31m Ultra"
        );
        assert_eq!(sanitize_device_text(&"x".repeat(200)).chars().count(), 128);
    }
}
