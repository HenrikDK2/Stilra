//! What a generated pin remembers about its file, so that a rename is still followed
//! after a restart: the inode, size and modification time, and whether it was an
//! AppImage. Only the same file, in the same folder, is ever followed.

use std::{
    fs,
    io::{self, Read},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

use stilra_desktop_launch::{has_app_image_header, is_app_image};
use stilra_os_api::{AtomicWrite, xdg};

use crate::pin::exec_line;

const FILE_KEY: &str = "X-Stilra-File=";
const APP_IMAGE_KEY: &str = "X-Stilra-AppImage=true";

/// Survives a rename and tells the renamed file from a new one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Identity {
    inode: u64,
    bytes: u64,
    modified: (i64, i64),
}

impl Identity {
    pub(crate) fn of(path: &Path) -> Option<Self> {
        let info = fs::metadata(path).ok()?;

        info.is_file().then(|| Self::from_metadata(&info))
    }

    fn from_metadata(info: &fs::Metadata) -> Self {
        Self {
            inode: info.ino(),
            bytes: info.len(),
            modified: (info.mtime(), info.mtime_nsec()),
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split(':');
        let identity = Self {
            inode: parts.next()?.parse().ok()?,
            bytes: parts.next()?.parse().ok()?,
            modified: (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?),
        };

        parts.next().is_none().then_some(identity)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Record {
    file: Identity,
    app_image: bool,
}

impl Record {
    fn read(text: &str) -> Option<Self> {
        let file = text.lines().find_map(|line| line.strip_prefix(FILE_KEY))?;

        Some(Self {
            file: Identity::parse(file)?,
            app_image: text.lines().any(|line| line == APP_IMAGE_KEY),
        })
    }

    /// The entry `text` with this record in place of any older one.
    fn written(self, text: &str) -> String {
        let mut out: String = text
            .split_inclusive('\n')
            .filter(|line| !line.starts_with(FILE_KEY) && line.trim_end() != APP_IMAGE_KEY)
            .collect();

        if !out.ends_with('\n') {
            out.push('\n');
        }

        out.push_str(&lines(self.file, self.app_image));
        out
    }
}

/// The record lines a new pin entry ends with.
pub(crate) fn lines(file: Identity, app_image: bool) -> String {
    let Identity {
        inode,
        bytes,
        modified: (seconds, nanos),
    } = file;
    let mut lines = format!("{FILE_KEY}{inode}:{bytes}:{seconds}:{nanos}\n");

    if app_image {
        lines.push_str(APP_IMAGE_KEY);
        lines.push('\n');
    }

    lines
}

/// Whether the file is an AppImage by name or content, executable or not.
pub(crate) fn looks_like_app_image(path: &Path) -> bool {
    is_app_image(path)
        || stilra_sys::fs::open_regular(path).is_ok_and(|file| has_app_image_header(&file))
}

fn entry_path(id: &str) -> io::Result<PathBuf> {
    let home = xdg::data_home().ok_or_else(|| io::Error::other("no data directory"))?;

    Ok(home.join("applications").join(format!("{id}.desktop")))
}

fn read_entry(id: &str) -> io::Result<String> {
    let mut text = String::new();
    stilra_sys::fs::open_regular(&entry_path(id)?)?
        .take(1024 * 1024)
        .read_to_string(&mut text)?;

    Ok(text)
}

fn runs(text: &str, path: &Path) -> bool {
    path.to_str()
        .map(exec_line)
        .is_some_and(|exec| text.lines().any(|line| line == exec))
}

/// Stores what the pin `id` currently runs. Does nothing for an entry that is not a
/// generated pin of `path`.
pub(crate) fn remember(id: &str, path: &Path) -> io::Result<()> {
    let Some(file) = Identity::of(path) else {
        return Ok(());
    };
    let Ok(text) = read_entry(id) else {
        return Ok(());
    };

    if !runs(&text, path) {
        return Ok(());
    }

    let old = Record::read(&text);
    // A renamed AppImage may carry neither the name nor the header any more.
    let app_image =
        looks_like_app_image(path) || old.is_some_and(|old| old.app_image && old.file == file);
    let record = Record { file, app_image };

    if old == Some(record) {
        return Ok(());
    }

    AtomicWrite::new(entry_path(id)?).write(record.written(&text).as_bytes())
}

/// Finds the file the pin `id` ran as `from` under its new name in the same folder,
/// and points the pin at it. The ID stays, so the dock keeps the pin.
pub(crate) fn follow(id: &str, from: &Path) -> Option<PathBuf> {
    let text = read_entry(id).ok()?;
    let record = Record::read(&text)?;
    let to = renamed_in(from.parent()?, record.file)?;

    // Another thread may have followed it already.
    if runs(&text, &to) {
        return Some(to);
    }

    if !runs(&text, from) {
        return None;
    }

    let text = text.replacen(&exec_line(from.to_str()?), &exec_line(to.to_str()?), 1);
    let written = entry_path(id).and_then(|entry| AtomicWrite::new(entry).write(text.as_bytes()));

    if let Err(error) = written {
        stilra_log::warn!("launch", app = id, "Cannot follow the renamed app: {error}");
        return None;
    }

    Some(to)
}

/// Pinning an AppImage is the wish to run it: before the pinned one starts, gives it
/// the owner's execute bit. Any other file, or a changed one, is left alone.
pub(crate) fn allow_start(id: &str, path: &Path) -> io::Result<()> {
    let Ok(text) = read_entry(id) else {
        return Ok(());
    };
    let Some(record) = Record::read(&text).filter(|record| record.app_image) else {
        return Ok(());
    };

    if !runs(&text, path) {
        return Ok(());
    }

    let file = stilra_sys::fs::open_regular(path)?;
    let info = file.metadata()?;
    let mut permissions = info.permissions();

    if Identity::from_metadata(&info) == record.file && permissions.mode() & 0o111 == 0 {
        permissions.set_mode(permissions.mode() | 0o100);
        file.set_permissions(permissions)?;
    }

    Ok(())
}

fn renamed_in(folder: &Path, identity: Identity) -> Option<PathBuf> {
    let listing = fs::read_dir(folder).ok()?;

    listing.flatten().map(|entry| entry.path()).find(|path| {
        // An updater keeps the old file aside under these names; that is not a rename.
        let aside = path.to_str().is_none_or(|name| {
            [".bak", ".old", ".zs-old", "~"]
                .iter()
                .any(|end| name.ends_with(end))
        });

        !aside && Identity::of(path) == Some(identity)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_replaces_the_older_one_and_reads_back() {
        let record = |inode| Record {
            file: Identity {
                inode,
                bytes: 2,
                modified: (3, 4),
            },
            app_image: true,
        };
        let text = record(2).written(&record(1).written("[Desktop Entry]\nExec=a"));

        assert_eq!(text.matches(FILE_KEY).count(), 1);
        assert!(Record::read(&text) == Some(record(2)));
    }
}
