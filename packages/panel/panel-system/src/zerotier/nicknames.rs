//! The user's own device names, one file per user, keyed by node ID.
//!
//! A node ID is the same device on every network, so one name applies
//! everywhere. The file stays on this machine and is never sent anywhere.
//! Format: one `<10 hex digits><TAB><name>` per line; `#` starts a comment.
use std::{collections::BTreeMap, fs, io, io::Read, path::PathBuf};
use stilra_os::{AtomicWrite, xdg};

use super::names::clean;

const LIMIT: u64 = 256 * 1024;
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

fn parse(text: &str) -> BTreeMap<String, String> {
    let mut names = BTreeMap::new();
    for line in text.lines() {
        let Some((id, name)) = line.split_once('\t') else {
            continue;
        };
        if let (Some(id), Some(name)) = (node(id), clean(name))
            && (names.len() < MAX_ENTRIES || names.contains_key(&id))
        {
            names.insert(id, name);
        }
    }
    names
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
            .and_then(|file| {
                let mut text = String::new();
                fs::File::open(file)
                    .ok()?
                    .take(LIMIT + 1)
                    .read_to_string(&mut text)
                    .ok()?;
                (text.len() as u64 <= LIMIT).then(|| parse(&text))
            })
            .unwrap_or_default();
    }

    pub(super) fn get(&self, id: &str) -> Option<&str> {
        self.names.get(&id.to_ascii_lowercase()).map(String::as_str)
    }

    /// Set the nickname, or clear it with `None` or a blank name, so the
    /// discovered name shows again. A non-blank name that is still invalid is
    /// refused and the previous nickname stays. Merges with the file's current
    /// content first so another session's edits are not lost. Returns whether
    /// anything changed.
    pub(super) fn set(&mut self, id: &str, name: Option<&str>) -> io::Result<bool> {
        let id = node(id).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let previous = self.names.clone();
        self.reload();
        let wanted = match name.filter(|text| !text.trim().is_empty()) {
            Some(text) => {
                Some(clean(text).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?)
            }
            None => None,
        };
        match wanted {
            Some(name) => {
                if self.names.len() >= MAX_ENTRIES && !self.names.contains_key(&id) {
                    self.names = previous;
                    return Err(io::Error::other("too many nicknames"));
                }
                self.names.insert(id, name);
            }
            None => {
                self.names.remove(&id);
            }
        }
        let changed = self.names != previous;
        if changed && let Err(error) = self.save() {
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
            text.push_str(&format!("{id}\t{name}\n"));
        }
        AtomicWrite::private(file).write(text.as_bytes())
    }
}

#[cfg(test)]
mod tests;
