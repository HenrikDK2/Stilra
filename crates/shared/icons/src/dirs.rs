//! XDG base directories for icons and applications.

use std::{env, path::PathBuf};

fn home() -> Option<PathBuf> {
    env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

fn data_home() -> Option<PathBuf> {
    env::var_os("XDG_DATA_HOME")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| home().map(|home| home.join(".local/share")))
}

/// `XDG_DATA_HOME` first, then `XDG_DATA_DIRS`.
fn data_dirs() -> Vec<PathBuf> {
    let configured = env::var("XDG_DATA_DIRS").unwrap_or_default();

    let configured = if configured.is_empty() {
        "/usr/local/share:/usr/share"
    } else {
        &configured
    };

    data_home()
        .into_iter()
        .chain(
            configured
                .split(':')
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from),
        )
        .collect()
}

/// Directories that hold icon themes, highest priority first.
pub fn icon_dirs() -> Vec<PathBuf> {
    let legacy = home().map(|home| home.join(".icons"));

    legacy
        .into_iter()
        .chain(data_dirs().into_iter().map(|dir| dir.join("icons")))
        .collect()
}

pub fn application_dirs() -> Vec<PathBuf> {
    data_dirs()
        .into_iter()
        .map(|dir| dir.join("applications"))
        .collect()
}

/// Directories of loose icon files outside any theme.
pub fn pixmap_dirs() -> Vec<PathBuf> {
    data_dirs()
        .into_iter()
        .map(|dir| dir.join("pixmaps"))
        .collect()
}
