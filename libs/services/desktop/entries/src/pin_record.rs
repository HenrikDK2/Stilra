//! What a generated pin remembers about its file, so that a rename is still followed
//! after a restart: the inode, size and modification time. Only the same file, in
//! the same folder, is ever followed. Following never changes a permission.

use std::{
    fs,
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use stilra_desktop_launch::is_executable;
use stilra_os_api::{AtomicWrite, xdg};

use crate::pin::exec_line;

const FILE_KEY: &str = "X-Stilra-File=";
const PINNED_KEY: &str = "X-Stilra-Pinned=";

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

/// The record line of the pinned file.
fn line(file: Identity) -> String {
    let Identity {
        inode,
        bytes,
        modified: (seconds, nanos),
    } = file;

    format!("{FILE_KEY}{inode}:{bytes}:{seconds}:{nanos}\n")
}

/// What a new pin entry ends with: the file and the path the user pinned. A name
/// with a line break keeps no path.
pub(crate) fn new_lines(file: Identity, path: &str) -> String {
    let mut lines = line(file);

    if !path.contains(['\n', '\r']) {
        lines = format!("{lines}{PINNED_KEY}{path}\n");
    }

    lines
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

fn pinned_path(text: &str) -> Option<PathBuf> {
    text.lines()
        .find_map(|line| line.strip_prefix(PINNED_KEY))
        .map(PathBuf::from)
}

/// The entry `text` keeping `path` as the one the user pinned, unless it has one.
fn with_pinned(mut text: String, path: &Path) -> String {
    let Some(path) = path.to_str().filter(|path| !path.contains(['\n', '\r'])) else {
        return text;
    };

    if pinned_path(&text).is_none() {
        if !text.ends_with('\n') {
            text.push('\n');
        }

        text = format!("{text}{PINNED_KEY}{path}\n");
    }

    text
}

/// Stores what the pin `id` currently runs. `false` when nothing was stored because
/// the entry is not a generated pin of `path`, so a later call must try again.
pub(crate) fn remember(id: &str, path: &Path) -> io::Result<bool> {
    let Some(file) = Identity::of(path) else {
        return Ok(false);
    };
    let Ok(text) = read_entry(id) else {
        return Ok(false);
    };

    if !runs(&text, path) {
        return Ok(false);
    }

    if recorded(&text) != Some(file) || pinned_path(&text).is_none() {
        let text = with_pinned(with_record(&text, file), path);
        AtomicWrite::new(entry_path(id)?).write(text.as_bytes())?;
    }

    Ok(true)
}

/// The file the pin `id`, running `from`, should run now, with the pin pointed at
/// it. `None` when there is none. The ID stays, so the dock keeps the pin.
///
/// The user's file is followed through a rename, also when another file has taken
/// its old name. The exception is an update: an executable file at a path whose old
/// file was set aside under a name that contains its own, as `.backup` or `.zs-old`.
pub(crate) fn locate(id: &str, from: &Path) -> Option<PathBuf> {
    let present = || from.is_file().then(|| from.to_owned());
    let Ok(text) = read_entry(id) else {
        return present();
    };

    let record = recorded(&text);

    let to = match pinned_path(&text) {
        Some(pinned) if pinned != from && updates(&pinned, from) => Some(pinned),
        pinned => {
            let here = Identity::of(from);
            let moved = record
                .filter(|record| here != Some(*record))
                .and_then(|record| renamed_in(from.parent()?, record))
                .filter(|moved| !updates(from, moved));

            moved
                .or_else(present)
                .or_else(|| pinned.filter(|pinned| pinned.is_file()))
        }
    }?;

    if to != from && !retarget(id, &with_pinned(text, from), from, &to) {
        return present();
    }

    Some(to)
}

/// Whether the executable at `path` replaces the file set aside as `old`.
fn updates(path: &Path, old: &Path) -> bool {
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
    };

    is_executable(path)
        && name(old)
            .zip(name(path))
            .is_some_and(|(old, new)| old != new && old.contains(&new))
}

fn retarget(id: &str, text: &str, from: &Path, to: &Path) -> bool {
    // Another thread may have moved it already.
    if runs(text, to) {
        return true;
    }

    let (Some(old), Some(new)) = (from.to_str(), to.to_str()) else {
        return false;
    };

    if !runs(text, from) {
        return false;
    }

    let text = text.replacen(&exec_line(old), &exec_line(new), 1);

    // In the same write: a new path beside the old file's record would later be
    // taken for a rename of that old file. A target gone by now keeps the pin as it was.
    let Some(file) = Identity::of(to) else {
        return false;
    };

    let text = with_record(&text, file);

    let written = entry_path(id).and_then(|entry| AtomicWrite::new(entry).write(text.as_bytes()));

    if let Err(error) = written {
        stilra_log::warn!("launch", app = id, "Cannot follow the renamed app: {error}");
        return false;
    }

    true
}

fn renamed_in(folder: &Path, identity: Identity) -> Option<PathBuf> {
    let listing = fs::read_dir(folder).ok()?;

    listing
        .flatten()
        .map(|entry| entry.path())
        .find(|path| Identity::of(path) == Some(identity))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vanished_target_is_not_followed() {
        let text = format!("{}\n", exec_line("/gone/from"));

        // No entry is written: this returns before the first write.
        assert!(!retarget(
            "stilra-pin-0",
            &text,
            Path::new("/gone/from"),
            Path::new("/gone/to")
        ));
    }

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
