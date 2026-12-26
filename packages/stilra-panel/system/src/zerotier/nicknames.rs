//! The user's own device names, one file per user, keyed by node ID.
//!
//! A node ID is the same device on every network, so one name applies
//! everywhere. The file stays on this machine and is never sent anywhere.
//! Format: one `<10 hex digits><TAB><name>` per line; `#` starts a comment.
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs, io,
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use stilra_os_api::{AtomicWrite, xdg};

use super::names::clean;

/// Room for [`MAX_ENTRIES`] of the longest names, so a saved file always reads back.
const LIMIT: u64 = 1024 * 1024;
const MAX_ENTRIES: usize = 4096;
const HEADER: &str =
    "# Stilra device nicknames for ZeroTier. One \"<node id>\\t<name>\" per line.\n";

#[derive(Debug, Default)]
pub(super) struct Nicknames {
    file: Option<PathBuf>,
    names: BTreeMap<String, String>,
}

pub(super) fn path() -> Option<PathBuf> {
    if stilra_sys::test_switch::ENABLED {
        let dir = stilra_sys::test_var!("WM_TEST_PANEL_ZEROTIER")?;
        return Some(PathBuf::from(dir).join("nicknames"));
    }
    xdg::config_home().map(|dir| dir.join("stilra/zerotier-nicknames"))
}

fn node(text: &str) -> Option<String> {
    (text.len() == 10 && text.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| text.to_ascii_lowercase())
}

fn parse(text: &str) -> io::Result<BTreeMap<String, String>> {
    let mut names = BTreeMap::new();
    for line in text.lines() {
        let Some((id, name)) = line.split_once('\t') else {
            continue;
        };
        if let (Some(id), Some(name)) = (node(id), clean(name)) {
            if names.len() == MAX_ENTRIES && !names.contains_key(&id) {
                return Err(io::Error::other("too many nicknames"));
            }
            names.insert(id, name);
        }
    }
    Ok(names)
}

/// The file's nicknames, none when it is missing. An error means it exists but
/// cannot be read whole, so it must not be replaced.
fn read(file: &Path) -> io::Result<BTreeMap<String, String>> {
    let opened = match fs::File::open(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        opened => opened?,
    };
    let mut text = String::new();
    opened.take(LIMIT + 1).read_to_string(&mut text)?;
    if text.len() as u64 > LIMIT {
        return Err(io::Error::other("nickname file too large"));
    }
    parse(&text)
}

impl Nicknames {
    pub(super) fn load() -> Self {
        Self::at(path())
    }

    pub(super) fn at(file: Option<PathBuf>) -> Self {
        let mut nicknames = Self {
            file,
            names: BTreeMap::new(),
        };
        nicknames.reload();
        nicknames
    }

    /// Re-read the file; an unreadable or oversized one leaves no nicknames.
    pub(super) fn reload(&mut self) {
        self.names = self
            .file
            .as_deref()
            .and_then(|file| read(file).ok())
            .unwrap_or_default();
    }

    pub(super) fn get(&self, id: &str) -> Option<&str> {
        self.names.get(&id.to_ascii_lowercase()).map(String::as_str)
    }

    /// Set the nickname, or clear it with `None` or a blank name, so the
    /// discovered name shows again. A non-blank name that is still invalid is
    /// refused and the previous nickname stays. Merges with the file's current
    /// content first so another session's edits are not lost, and refuses to
    /// replace a file it cannot read. Returns whether anything changed.
    pub(super) fn set(&mut self, id: &str, name: Option<&str>) -> io::Result<bool> {
        let id = node(id).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let wanted = match name.filter(|text| !text.trim().is_empty()) {
            Some(text) => {
                Some(clean(text).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?)
            }
            None => None,
        };
        let file = self.file.as_deref().ok_or(io::ErrorKind::NotFound)?;
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        // The data inode changes on each atomic save. Lock its stable sibling.
        let lock = fs::File::options()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(file.with_added_extension("lock"))?;
        lock.lock()?;
        let mut names = read(file)?;
        let write = names.get(&id) != wanted.as_ref();
        match wanted {
            Some(name) => {
                if names.len() >= MAX_ENTRIES && !names.contains_key(&id) {
                    return Err(io::Error::other("too many nicknames"));
                }
                names.insert(id, name);
            }
            None => {
                names.remove(&id);
            }
        }
        let changed = self.names != names;
        let previous = std::mem::replace(&mut self.names, names);
        if write && let Err(error) = self.save() {
            self.names = previous;
            return Err(error);
        }
        Ok(changed)
    }

    fn save(&self) -> io::Result<()> {
        let file = self
            .file
            .as_deref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let mut text = HEADER.to_owned();
        for (id, name) in &self.names {
            let _ = writeln!(text, "{id}\t{name}");
        }
        AtomicWrite::private(file).write(text.as_bytes())
    }
}

#[cfg(test)]
mod tests;
