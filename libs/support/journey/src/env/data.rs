//! System data directories without the host's applications.
//!
//! A case must see only the desktop entries it writes itself: a handler installed on
//! the host (`/usr/share/applications`, a Nix profile's browser) would join Open With
//! menus and default-application lookups and make them depend on the machine. Every
//! `XDG_DATA_DIRS` entry that holds `applications` is replaced by a private mirror
//! that links all its other children (icons, MIME database, sounds, ...).

use std::{
    collections::HashSet,
    ffi::OsString,
    io,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

/// The XDG default when the parent sets no `XDG_DATA_DIRS`.
const DEFAULT: &str = "/usr/local/share:/usr/share";

/// `XDG_DATA_DIRS` for the case: the dev shell's pinned journey fonts first (as CI
/// adds them), then the parent's list (or the XDG default), with every directory that
/// holds applications swapped for a mirror under `root/system-data`.
pub(super) fn data_dirs(root: &Path) -> io::Result<OsString> {
    let parent = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| DEFAULT.into());
    let fonts = std::env::var("JOURNEY_FONTS").ok();
    let fonts = fonts
        .as_deref()
        .and_then(|fonts| fonts.strip_suffix("/fonts"));
    let parent = match fonts {
        Some(fonts) => format!("{fonts}:{parent}"),
        None => parent,
    };
    let mirrors = root.join("system-data");
    let mut seen = HashSet::new();
    let mut dirs = Vec::new();

    for dir in parent.split(':').filter(|dir| !dir.is_empty()) {
        if !seen.insert(dir) {
            continue;
        }
        let dir = Path::new(dir);
        if !dir.join("applications").exists() {
            dirs.push(dir.to_path_buf());
            continue;
        }
        let mirror = mirrors.join(dirs.len().to_string());
        mirror_without_applications(dir, &mirror)?;
        dirs.push(mirror);
    }

    std::env::join_paths(dirs).map_err(io::Error::other)
}

fn mirror_without_applications(dir: &Path, mirror: &PathBuf) -> io::Result<()> {
    std::fs::create_dir_all(mirror)?;

    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name() != "applications" {
            symlink(entry.path(), mirror.join(entry.file_name()))?;
        }
    }

    Ok(())
}
