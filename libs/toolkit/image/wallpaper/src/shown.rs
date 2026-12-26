//! The wallpaper file each output last showed, so the next session, the lock screen and the
//! login screen start from the same picture.
//!
//! One line per output, newest first: `output<TAB>path`.

use std::{
    io,
    path::{Path, PathBuf},
};
use stilra_os_api::{AtomicWrite, xdg};

/// Outputs remembered; older entries drop off.
const MAX_ENTRIES: usize = 16;
/// Larger state files are ignored as corrupt.
const MAX_BYTES: u64 = 64 * 1024;

/// `$XDG_STATE_HOME/stilra/wallpaper-shown`.
pub fn file() -> Option<PathBuf> {
    Some(xdg::state_home()?.join("stilra").join("wallpaper-shown"))
}

/// The file `output` last showed, else the newest any output showed.
pub fn get(output: &str) -> Option<PathBuf> {
    lookup(&load(&file()?), output)
}

/// The file any output showed last.
pub fn latest() -> Option<PathBuf> {
    load(&file()?).into_iter().next().map(|(_, path)| path)
}

/// Record that `output` now shows `shown`.
pub fn remember(output: &str, shown: &Path) -> io::Result<()> {
    let file = file().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no state home"))?;
    remember_in(&file, output, shown)
}

pub(crate) fn lookup(entries: &[(String, PathBuf)], output: &str) -> Option<PathBuf> {
    entries
        .iter()
        .find(|(name, _)| name == output)
        .or_else(|| entries.first())
        .map(|(_, path)| path.clone())
}

pub(crate) fn remember_in(file: &Path, output: &str, shown: &Path) -> io::Result<()> {
    if !valid(output, shown) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "unrecordable wallpaper",
        ));
    }

    // Atomic replacement changes the data inode. Serialize publishers on its stable parent.
    let parent = file.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(parent)?;
    let directory = std::fs::File::open(parent)?;
    directory.lock()?;
    let mut entries = load(file);

    if entries
        .first()
        .is_some_and(|(name, path)| name == output && path == shown)
    {
        return Ok(());
    }

    entries.retain(|(name, _)| name != output);
    entries.insert(0, (output.to_owned(), shown.to_owned()));
    entries.truncate(MAX_ENTRIES);

    AtomicWrite::private(file)
        .without_sync()
        .write(format(&entries).as_bytes())
}

pub(crate) fn load(file: &Path) -> Vec<(String, PathBuf)> {
    use std::io::Read;

    let mut text = String::new();
    let read = std::fs::File::open(file)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_string(&mut text));

    match read {
        Ok(length) if length as u64 <= MAX_BYTES => parse(&text),
        _ => Vec::new(),
    }
}

pub(crate) fn parse(text: &str) -> Vec<(String, PathBuf)> {
    text.lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(name, path)| (name.to_owned(), PathBuf::from(path)))
        .filter(|(name, path)| valid(name, path))
        .take(MAX_ENTRIES)
        .collect()
}

fn format(entries: &[(String, PathBuf)]) -> String {
    entries
        .iter()
        .filter_map(|(name, path)| Some(format!("{name}\t{}\n", path.to_str()?)))
        .collect()
}

fn valid(output: &str, path: &Path) -> bool {
    let plain = |text: &str| !text.is_empty() && !text.contains(['\t', '\n', '\r']);

    plain(output) && output.len() <= 255 && path.is_absolute() && path.to_str().is_some_and(plain)
}

#[cfg(test)]
mod tests;
