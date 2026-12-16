//! Where a screenshot goes: `<pictures>/Screenshots/Screenshot from <local date> <local time>.png`.
//!
use stilra_image::{Image, Level, Png};
use stilra_os::{AtomicWrite, PreparedWrite};
use stilra_time::LocalTime;

use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

const SUBDIRECTORY: &str = "Screenshots";

/// The folder screenshots are written to.
pub(super) fn folder() -> io::Result<PathBuf> {
    stilra_os::xdg::pictures_dir()
        .map(|pictures| pictures.join(SUBDIRECTORY))
        .ok_or_else(|| io::Error::other("no home directory"))
}

/// The PNG file content of `image`.
pub(super) fn encode(image: &Image) -> io::Result<Vec<u8>> {
    Png::with_level(Level::Fast)
        .write(image)
        .map_err(io::Error::other)
}

/// Writes the PNG `bytes` as a new file in `folder`.
pub(super) fn prepare(bytes: &[u8], folder: &Path) -> io::Result<PreparedWrite> {
    let stem = format!("Screenshot from {}", LocalTime::now().file_stamp());
    AtomicWrite::private(folder.join(format!("{stem}.png")))
        .without_sync()
        .prepare(|file| file.write_all(bytes))
}
