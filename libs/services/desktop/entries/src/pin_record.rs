//! What a generated pin remembers about its file, so that a rename is still followed
//! after a restart: the inode, size and modification time. Only the same file, in
//! the same folder, is ever followed. Following never changes a permission.

use std::{
    fs,
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use stilra_os_api::{AtomicWrite, xdg};

use crate::pin::exec_line;

const FILE_KEY: &str = "X-Stilra-File=";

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

    pub(crate) fn from_metadata(info: &fs::Metadata) -> Self {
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

fn recorded(text: &str) -> Option<Identity> {
    Identity::parse(text.lines().find_map(|line| line.strip_prefix(FILE_KEY))?)
}

/// The record line a new pin entry ends with.
pub(crate) fn line(file: Identity) -> String {
    let Identity {
        inode,
        bytes,
        modified: (seconds, nanos),
    } = file;

    format!("{FILE_KEY}{inode}:{bytes}:{seconds}:{nanos}\n")
}

/// The entry `text` with this record in place of any older one.
fn with_record(text: &str, file: Identity) -> String {
    let mut out: String = text
        .split_inclusive('\n')
        .filter(|line| !line.starts_with(FILE_KEY))
        .collect();

    if !out.ends_with('\n') {
        out.push('\n');
    }

    out.push_str(&line(file));
    out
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

    if recorded(&text) == Some(file) {
        return Ok(());
    }

    AtomicWrite::new(entry_path(id)?).write(with_record(&text, file).as_bytes())
}

/// Finds the file the pin `id` ran as `from` under its new name in the same folder,
/// and points the pin at it. The ID stays, so the dock keeps the pin.
pub(crate) fn follow(id: &str, from: &Path) -> Option<PathBuf> {
    let text = read_entry(id).ok()?;
    let to = renamed_in(from.parent()?, recorded(&text)?)?;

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
        let file = |inode| Identity {
            inode,
            bytes: 2,
            modified: (3, 4),
        };
        let text = with_record(&with_record("[Desktop Entry]\nExec=a", file(1)), file(2));

        assert_eq!(text.matches(FILE_KEY).count(), 1);
        assert!(recorded(&text) == Some(file(2)));
    }
}
