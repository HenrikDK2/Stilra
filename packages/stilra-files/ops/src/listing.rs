use std::{
    ffi::{OsStr, OsString},
    fs, io,
    os::fd::AsFd,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use files_core::{Entries, Kind};
use stilra_sys::stat_at::{Stat, stat_at};

mod sized;

pub use sized::{Sizing, list_sized};
pub(crate) use sized::{list_sized_complete, list_with_sizes};

pub fn list(path: &Path) -> io::Result<Entries> {
    let mut entries = Entries::default();

    for item in fs::read_dir(path)? {
        let item = item?;

        if let Ok(file_type) = item.file_type() {
            entries.push(&item.file_name(), kind(file_type));
        }
    }

    Ok(entries)
}

pub struct Metadata {
    pub size: u64,
    pub modified: Option<i64>,
    pub kind: Kind,
}

pub fn metadata(path: PathBuf, names: Vec<OsString>) -> Vec<(OsString, Option<Metadata>)> {
    // opt-switch: owner=lead since=2026-12-17
    if stilra_sys::opt!("files-meta-stat-at")
        && let Ok(dir) = fs::File::open(&path)
    {
        stilra_sys::opt_active!("files-meta-stat-at");
        return names
            .into_iter()
            .map(|name| {
                let result = stat_at(dir.as_fd(), &name).ok().map(from_raw);
                (name, result)
            })
            .collect();
    }

    let mut file = path;
    names
        .into_iter()
        .map(|name| {
            let result = read_metadata(&mut file, &name);
            (name, result)
        })
        .collect()
}

fn from_raw(stat: Stat) -> Metadata {
    Metadata {
        size: stat.size,
        modified: (stat.modified >= 0).then_some(stat.modified),
        kind: if stat.is_directory() {
            Kind::Directory
        } else if stat.is_symlink() {
            Kind::Link
        } else if stat.is_file() {
            Kind::File
        } else {
            Kind::Other
        },
    }
}

fn read_metadata(file: &mut PathBuf, name: &OsStr) -> Option<Metadata> {
    file.push(name);
    let result = fs::symlink_metadata(&file)
        .ok()
        .map(|data| from_stat(&data));
    file.pop();
    result
}

fn from_stat(data: &fs::Metadata) -> Metadata {
    Metadata {
        size: data.len(),
        modified: data.modified().ok().and_then(|time| {
            time.duration_since(UNIX_EPOCH)
                .ok()
                .and_then(|duration| i64::try_from(duration.as_secs()).ok())
        }),
        kind: kind(data.file_type()),
    }
}

fn kind(file_type: fs::FileType) -> Kind {
    if file_type.is_dir() {
        Kind::Directory
    } else if file_type.is_symlink() {
        Kind::Link
    } else if file_type.is_file() {
        Kind::File
    } else {
        Kind::Other
    }
}

pub fn complete(path: &Path) -> io::Result<Option<PathBuf>> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let prefix = path.file_name().unwrap_or_default().as_encoded_bytes();
    let mut matches = fs::read_dir(parent)?.filter_map(|item| {
        let item = item.ok()?;
        (item.file_name().as_encoded_bytes().starts_with(prefix) && item.file_type().ok()?.is_dir())
            .then(|| item.path())
    });
    let first = matches.next();

    Ok(first.filter(|_| matches.next().is_none()))
}
