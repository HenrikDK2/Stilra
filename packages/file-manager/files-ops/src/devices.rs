use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use stilra_os::mountinfo::Mount;

mod local;
mod virtual_fs;
use crate::gvfs::{self, GvfsDeviceType};
pub use local::{LocalShare, local_shares, sharing};
use virtual_fs::is_gvfs_fuse;
pub use virtual_fs::is_virtual_fs;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    System,
    Drive,
    Usb,
    Phone,
    Camera,
}

#[derive(Clone, Default)]
pub struct Drive {
    pub name: String,
    pub gvfs: Option<GvfsDeviceType>,
    pub smb: Option<gvfs::SmbLabel>,
    pub points: Vec<PathBuf>,
    pub devices: BTreeSet<[u32; 2]>,
    pub labels: BTreeMap<PathBuf, String>,
    pub removable: bool,
    pub service: Option<String>,
    pub size: u64,
    pub can_unmount: bool,
    pub can_eject: bool,
}

impl Drive {
    pub fn kind(&self) -> DeviceKind {
        if self.points.iter().any(|point| point == Path::new("/")) {
            DeviceKind::System
        } else if let Some(kind) = self.gvfs {
            match kind {
                GvfsDeviceType::Mtp | GvfsDeviceType::Afc => DeviceKind::Phone,
                GvfsDeviceType::Gphoto2 => DeviceKind::Camera,
                GvfsDeviceType::Smb | GvfsDeviceType::Other => DeviceKind::Drive,
            }
        } else if self.removable {
            DeviceKind::Usb
        } else {
            DeviceKind::Drive
        }
    }
}

pub fn group(mounts: Vec<Mount>, hidden: &[String]) -> Vec<Drive> {
    group_in(mounts, hidden, stilra_os::xdg::runtime_dir().as_deref())
}

fn group_in(mut mounts: Vec<Mount>, hidden: &[String], runtime_dir: Option<&Path>) -> Vec<Drive> {
    mounts.sort_unstable_by_key(|mount| mount.point.as_os_str().len());
    let mut known = BTreeSet::new();
    let mut drives: BTreeMap<OsString, Drive> = BTreeMap::new();

    for mount in mounts {
        if !visible_in(&mount, hidden, runtime_dir) || !known.insert(mount.device) {
            continue;
        }

        // The FUSE bridge stays mounted even when empty. Its children
        // share one device number but each has its own navigable root.
        if is_gvfs_fuse(&mount, runtime_dir) {
            for device in gvfs::mounted_devices(&mount.point) {
                if let Some(point) = device.mount_point
                    && visible_point(&point, hidden)
                {
                    drives.insert(
                        point.as_os_str().to_owned(),
                        Drive {
                            name: device.name,
                            gvfs: Some(device.device_type),
                            smb: device.smb,
                            points: vec![point],
                            devices: BTreeSet::from([mount.device]),
                            ..Drive::default()
                        },
                    );
                }
            }
            continue;
        }

        let disk = block_name(mount.device)
            .or_else(|| {
                mount
                    .source
                    .strip_prefix("/dev")
                    .ok()?
                    .file_name()
                    .map(OsString::from)
            })
            .map_or_else(|| mount.point.as_os_str().to_owned(), disk);
        let system = mount.point == Path::new("/");
        let drive = drives.entry(disk.clone()).or_insert_with(|| Drive {
            name: if system {
                "System".into()
            } else {
                model(&disk)
            },
            removable: disk_removable(&disk),
            ..Drive::default()
        });
        drive.devices.insert(mount.device);

        if let Some(label) = label(&mount.source) {
            drive.labels.insert(mount.point.clone(), label);
        }

        drive.points.push(mount.point);
    }

    drives.into_values().collect()
}

fn visible_in(mount: &Mount, hidden: &[String], runtime_dir: Option<&Path>) -> bool {
    let point = &mount.point;

    if !visible_point(point, hidden) {
        return false;
    }

    if point == Path::new("/") {
        return true;
    }

    let media = ["/run/media", "/media", "/mnt"]
        .iter()
        .any(|path| point.starts_with(path));
    // A non-root btrfs mount can be a real removable subvolume, not a bind.
    if (mount.root != Path::new("/") && !(media && mount.filesystem == "btrfs"))
        || (mount.source.starts_with("/dev")
            && mount
                .source
                .file_name()
                .is_some_and(|name| name.as_encoded_bytes().starts_with(b"loop")))
    {
        return false;
    }

    media || is_gvfs_fuse(mount, runtime_dir) || mount.source.starts_with("/dev")
}

pub fn visible_point(point: &Path, hidden: &[String]) -> bool {
    !["/boot", "/efi"].iter().any(|path| point.starts_with(path))
        && !hidden.iter().any(|path| point.starts_with(path))
}

fn disk(part: OsString) -> OsString {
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

pub(crate) fn removable(device: u64) -> bool {
    let major = ((device >> 8) & 0xfff) | ((device >> 32) & 0xffff_f000);
    let minor = (device & 0xff) | ((device >> 12) & 0xffff_ff00);

    block_name([major as u32, minor as u32]).is_some_and(|name| disk_removable(&disk(name)))
}

fn block_name([major, minor]: [u32; 2]) -> Option<OsString> {
    fs::canonicalize(format!("/sys/dev/block/{major}:{minor}"))
        .ok()
        .and_then(|path| path.file_name().map(OsString::from))
}

fn disk_removable(name: &OsString) -> bool {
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

fn label(source: &Path) -> Option<String> {
    if let Ok(device) = source.canonicalize()
        && let Ok(labels) = fs::read_dir("/dev/disk/by-label")
        && let Some(label) = labels
            .flatten()
            .find(|label| label.path().canonicalize().ok().as_ref() == Some(&device))
    {
        return Some(label.file_name().to_string_lossy().into_owned());
    }

    None
}

fn model(disk: &OsString) -> String {
    fs::read_to_string(
        Path::new("/sys/class/block")
            .join(disk)
            .join("device/model"),
    )
    .map(|model| model.trim().to_owned())
    .unwrap_or_else(|_| disk.to_string_lossy().into_owned())
}

pub fn blocking_process(points: &[PathBuf]) -> Option<String> {
    let inside = |link: &Path| {
        fs::read_link(link)
            .ok()
            .is_some_and(|path| points.iter().any(|point| path.starts_with(point)))
    };

    for process in fs::read_dir("/proc").ok()?.flatten() {
        let Ok(pid) = process.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };

        let process = process.path();

        if (inside(&process.join("cwd"))
            || fs::read_dir(process.join("fd"))
                .is_ok_and(|fds| fds.flatten().any(|fd| inside(&fd.path()))))
            && let Ok(name) = fs::read_to_string(process.join("comm"))
        {
            return Some(format!("{} ({pid})", name.trim()));
        }
    }

    None
}

#[cfg(test)]
mod tests;
