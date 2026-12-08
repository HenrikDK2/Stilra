use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use stilra_os::mountinfo::Mount;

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

pub fn group(mut mounts: Vec<Mount>, hidden: &[String]) -> Vec<Drive> {
    mounts.sort_unstable_by_key(|mount| mount.point.as_os_str().len());
    let mut known = BTreeSet::new();
    let mut drives: BTreeMap<OsString, Drive> = BTreeMap::new();

    for mount in mounts {
        if !visible(&mount, hidden) || !known.insert(mount.device) {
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

fn visible(mount: &Mount, hidden: &[String]) -> bool {
    let point = &mount.point;

    if !visible_point(point, hidden) {
        return false;
    }

    point == Path::new("/")
        || ["/run/media", "/media", "/mnt"]
            .iter()
            .any(|path| point.starts_with(path))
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
