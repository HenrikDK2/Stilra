//! Saved direct-capture answers: one versioned record per executable. Legacy
//! path-only records cannot authorize.
use super::image::Image;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// `$XDG_STATE_HOME/stilra/share-direct`, else `$HOME/.local/state/stilra/share-direct`.
pub fn file() -> Option<PathBuf> {
    let state = match std::env::var_os("XDG_STATE_HOME").filter(|value| !value.is_empty()) {
        Some(state) => PathBuf::from(state),
        None => PathBuf::from(std::env::var_os("HOME")?).join(".local/state"),
    };

    Some(state.join("stilra/share-direct"))
}

/// Whether a record line can hold the path `exe`.
pub fn recordable(exe: &str) -> bool {
    exe.starts_with('/') && !exe.contains(['\n', '\r', '\0'])
}

/// The images of a saved file; unfinished and foreign lines are skipped.
pub fn records(text: &str) -> impl Iterator<Item = Image> {
    text.split_inclusive('\n')
        .filter_map(|line| line.strip_suffix('\n'))
        .filter_map(Image::parse)
}

/// Saves `image` in the file at `path`, in place of an earlier image of the same path.
pub fn append(path: &Path, image: &Image) -> io::Result<()> {
    let directory = path.parent().expect("state file has a parent");
    fs::create_dir_all(directory)?;
    let guard = fs::File::open(directory)?;
    guard.try_lock()?;

    let saved = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };

    stilra_os_api::AtomicWrite::private(path).write_with(|file| {
        for record in records(&saved).filter(|record| record.path != image.path) {
            writeln!(file, "{}", record.record())?;
        }

        writeln!(file, "{}", image.record())
    })
}

#[cfg(test)]
mod tests;
