//! XDG directories that hold icons and applications.

use shared_os::xdg;
use std::path::PathBuf;

/// `XDG_DATA_HOME` first, then `XDG_DATA_DIRS`.
fn data_dirs() -> Vec<PathBuf> {
    xdg::data_home()
        .into_iter()
        .chain(xdg::data_dirs())
        .collect()
}

/// Directories that hold icon themes, highest priority first.
pub fn icon_dirs() -> Vec<PathBuf> {
    let legacy = xdg::home().map(|home| home.join(".icons"));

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
