//! XDG directories that hold applications and the shared MIME database.

use std::path::PathBuf;
use stilra_os_api::xdg;

/// `XDG_DATA_HOME` first, then `XDG_DATA_DIRS`: every data directory, highest priority first.
pub fn data_dirs() -> Vec<PathBuf> {
    xdg::data_home()
        .into_iter()
        .chain(xdg::data_dirs())
        .collect()
}

/// Directories that hold `.desktop` files, highest priority first.
pub fn application_dirs() -> Vec<PathBuf> {
    data_dirs()
        .into_iter()
        .map(|dir| dir.join("applications"))
        .collect()
}

/// Directories that hold the shared MIME database (`globs2`), highest priority first.
pub fn mime_dirs() -> Vec<PathBuf> {
    data_dirs()
        .into_iter()
        .map(|dir| dir.join("mime"))
        .collect()
}
