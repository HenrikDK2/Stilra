//! XDG directories that hold icons.

use shared_os::xdg;
use std::path::PathBuf;

/// Directories that hold icon themes, highest priority first.
pub fn icon_dirs() -> Vec<PathBuf> {
    let legacy = xdg::home().map(|home| home.join(".icons"));

    legacy
        .into_iter()
        .chain(
            shared_desktop::data_dirs()
                .into_iter()
                .map(|dir| dir.join("icons")),
        )
        .collect()
}

/// Directories of loose icon files outside any theme.
pub fn pixmap_dirs() -> Vec<PathBuf> {
    shared_desktop::data_dirs()
        .into_iter()
        .map(|dir| dir.join("pixmaps"))
        .collect()
}
