use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use stilra_os::mountinfo::Mount;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    System,
    Drive,
    Usb,
    Phone,
}

#[derive(Clone)]
pub struct Drive {
    pub name: String,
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
        self.kind_in(stilra_os::xdg::runtime_dir().as_deref())
    }

    fn kind_in(&self, runtime_dir: Option<&Path>) -> DeviceKind {
        if self.points.iter().any(|point| point == Path::new("/")) {
            DeviceKind::System
        } else if self
            .points
            .iter()
            .any(|point| is_gvfs_path(point, runtime_dir))
        {
            DeviceKind::Phone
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

        let gvfs = is_gvfs_fuse(&mount, runtime_dir);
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
            } else if gvfs {
                "Phone".into()
            } else {
                model(&disk)
            },
            points: Vec::new(),
            devices: BTreeSet::new(),
            labels: BTreeMap::new(),
            removable: disk_removable(&disk),
            service: None,
            size: 0,
            can_unmount: false,
            can_eject: false,
        });
        drive.devices.insert(mount.device);

        if let Some(label) = label(&mount.source) {
            drive.labels.insert(mount.point.clone(), label);
        }

        drive.points.push(mount.point);
    }

    drives.into_values().collect()
}

/// Returns `true` when `path` resides on a FUSE filesystem or under `$XDG_RUNTIME_DIR/gvfs`.
pub fn is_virtual_fs(path: &Path) -> bool {
    let runtime = stilra_os::xdg::runtime_dir();
    let Ok(mounts) = fs::read("/proc/self/mountinfo") else {
        return is_gvfs_path(path, runtime.as_deref());
    };

    is_virtual_fs_in(path, &mounts, runtime.as_deref())
}

fn is_virtual_fs_in(path: &Path, mountinfo: &[u8], runtime_dir: Option<&Path>) -> bool {
    let resolved = resolve_for_mount(path);
    let check = resolved.as_deref().unwrap_or(path);

    if is_gvfs_path(check, runtime_dir) || is_gvfs_path(path, runtime_dir) {
        return true;
    }

    stilra_os::mountinfo::parse(mountinfo)
        .filter(|mount| check.starts_with(&mount.point))
        .max_by_key(|mount| mount.point.components().count())
        .is_some_and(|mount| mount.filesystem.starts_with("fuse."))
}

fn resolve_for_mount(path: &Path) -> Option<PathBuf> {
    if let Ok(canonical) = path.canonicalize() {
        return Some(canonical);
    }

    let parent = path.parent()?.canonicalize().ok()?;
    Some(match path.file_name() {
        Some(name) => parent.join(name),
        None => parent,
    })
}

fn is_gvfs_path(path: &Path, runtime_dir: Option<&Path>) -> bool {
    runtime_dir.is_some_and(|dir| path.starts_with(dir.join("gvfs")))
}

fn is_gvfs_fuse(mount: &Mount, runtime_dir: Option<&Path>) -> bool {
    mount.filesystem == "fuse.gvfsd-fuse" && is_gvfs_path(&mount.point, runtime_dir)
}

fn visible_in(mount: &Mount, hidden: &[String], runtime_dir: Option<&Path>) -> bool {
    let point = &mount.point;

    if !visible_point(point, hidden) {
        return false;
    }

    point == Path::new("/")
        || ["/run/media", "/media", "/mnt"]
            .iter()
            .any(|path| point.starts_with(path))
        || is_gvfs_fuse(mount, runtime_dir)
        // A bind of a subtree, such as a read-only /nix/store, is no device root.
        || (mount.root == Path::new("/")
            && mount.source.starts_with("/dev")
            && !mount
                .source
                .file_name()
                .is_some_and(|name| name.as_encoded_bytes().starts_with(b"loop")))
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
mod tests {
    use super::*;

    #[test]
    fn gvfsd_fuse_mount_is_visible_and_classified_as_phone() {
        let runtime = Path::new("/run/user/1000");
        let mounts = stilra_os::mountinfo::parse(
            b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
              88 21 0:55 / /run/user/1000/gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw\n\
              89 21 0:56 / /tmp/other-gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw\n",
        )
        .collect();

        let drives = group_in(mounts, &[], Some(runtime));
        assert_eq!(drives.len(), 2);

        let phone = drives
            .iter()
            .find(|drive| drive.kind_in(Some(runtime)) == DeviceKind::Phone)
            .expect("gvfsd-fuse mount should be visible as Phone");
        assert_eq!(phone.points, [PathBuf::from("/run/user/1000/gvfs")]);
        assert_eq!(phone.name, "Phone");

        let system = drives
            .iter()
            .find(|drive| drive.kind_in(Some(runtime)) == DeviceKind::System)
            .expect("root mount should be System");
        assert_eq!(system.name, "System");

        let usb = Drive {
            removable: true,
            ..system.clone()
        };
        let mut usb_only = usb;
        usb_only.points = vec![PathBuf::from("/run/media/me/USB")];
        assert_eq!(usb_only.kind_in(Some(runtime)), DeviceKind::Usb);

        usb_only.removable = false;
        assert_eq!(usb_only.kind_in(Some(runtime)), DeviceKind::Drive);
    }

    #[test]
    fn is_virtual_fs_detects_fuse_and_gvfs_paths() {
        let runtime = Path::new("/run/user/1000");
        let mountinfo = b"21 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
            88 21 0:55 / /run/user/1000/gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw\n\
            90 21 0:57 / /mnt/ssh rw - fuse.sshfs user@host:/ rw\n";

        assert!(is_virtual_fs_in(
            Path::new("/run/user/1000/gvfs/mtp:host=Pixel/DCIM/a.jpg"),
            mountinfo,
            Some(runtime),
        ));
        assert!(is_virtual_fs_in(
            Path::new("/mnt/ssh/notes.txt"),
            mountinfo,
            Some(runtime),
        ));
        assert!(!is_virtual_fs_in(
            Path::new("/home/user/notes.txt"),
            mountinfo,
            Some(runtime),
        ));
    }
}
