use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use stilra_os::mountinfo::Mount;

pub struct Drive {
    pub name: String,
    pub points: Vec<PathBuf>,
}

pub fn group(mut mounts: Vec<Mount>, hidden: &[String]) -> Vec<Drive> {
    mounts.sort_unstable_by_key(|mount| mount.point.as_os_str().len());
    let mut known = BTreeSet::new();
    let mut drives: BTreeMap<OsString, Drive> = BTreeMap::new();

    for mount in mounts {
        if !visible(&mount, hidden) || !known.insert(mount.device) {
            continue;
        }

        let disk = mount.source.file_name().map_or_else(
            || mount.point.as_os_str().to_owned(),
            |part| disk(part.to_owned()),
        );
        let system = mount.point == Path::new("/");
        let drive = drives.entry(disk.clone()).or_insert_with(|| Drive {
            name: if system {
                "System".into()
            } else {
                label(&mount.source, &disk)
            },
            points: Vec::new(),
        });
        drive.points.push(mount.point);
    }

    drives.into_values().collect()
}

fn visible(mount: &Mount, hidden: &[String]) -> bool {
    let point = &mount.point;

    if ["/boot", "/efi"].iter().any(|path| point.starts_with(path))
        || hidden.iter().any(|path| point.starts_with(path))
    {
        return false;
    }

    point == Path::new("/")
        || ["/run/media", "/media", "/mnt"]
            .iter()
            .any(|path| point.starts_with(path))
        || (mount.source.starts_with("/dev")
            && !mount
                .source
                .file_name()
                .is_some_and(|name| name.as_encoded_bytes().starts_with(b"loop")))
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

    fs::canonicalize(format!("/sys/dev/block/{major}:{minor}"))
        .ok()
        .and_then(|path| path.file_name().map(|name| disk(name.to_owned())))
        .and_then(|name| {
            fs::read_to_string(Path::new("/sys/class/block").join(name).join("removable")).ok()
        })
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

fn label(source: &Path, disk: &OsString) -> String {
    if let Ok(device) = source.canonicalize()
        && let Ok(labels) = fs::read_dir("/dev/disk/by-label")
        && let Some(label) = labels
            .flatten()
            .find(|label| label.path().canonicalize().ok().as_ref() == Some(&device))
    {
        return label.file_name().to_string_lossy().into_owned();
    }

    fs::read_to_string(
        Path::new("/sys/class/block")
            .join(disk)
            .join("device/model"),
    )
    .map(|model| model.trim().to_owned())
    .unwrap_or_else(|_| disk.to_string_lossy().into_owned())
}
