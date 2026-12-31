//! The user's own device names, one file per user, keyed by node ID.
//!
//! A node ID is the same device on every network, so one name applies
//! everywhere. The file stays on this machine and is never sent anywhere.
//! Format: one `<10 hex digits><TAB><name>` per line; `#` starts a comment.
use std::{
    collections::BTreeMap,
    fmt, fs, io,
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

/// Failure while reading, validating, or saving the local nickname store.
#[derive(Debug)]
pub enum NicknameError {
    InvalidNodeId,
    InvalidName,
    NoLocation,
    FileTooLarge,
    TooManyEntries,
    Io(io::Error),
}

impl NicknameError {
    #[cfg(test)]
    pub fn kind(&self) -> io::ErrorKind {
        match self {
            Self::InvalidNodeId | Self::InvalidName => io::ErrorKind::InvalidInput,
            Self::NoLocation => io::ErrorKind::NotFound,
            Self::FileTooLarge | Self::TooManyEntries => io::ErrorKind::Other,
            Self::Io(error) => error.kind(),
        }
    }
}

impl fmt::Display for NicknameError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidNodeId => formatter.write_str("invalid ZeroTier node ID"),
            Self::InvalidName => formatter.write_str("invalid device nickname"),
            Self::NoLocation => formatter.write_str("nickname file location unavailable"),
            Self::FileTooLarge => formatter.write_str("nickname file too large"),
            Self::TooManyEntries => formatter.write_str("too many nicknames"),
            Self::Io(error) => write!(formatter, "nickname store I/O error: {error}"),
        }
    }
}

impl std::error::Error for NicknameError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for NicknameError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Debug, Default)]
pub struct Nicknames {
    file: Option<PathBuf>,
    names: BTreeMap<String, String>,
}

pub fn path() -> Option<PathBuf> {
    if stilra_sys::test_switch::ENABLED {
        let dir = stilra_sys::test_var!("WM_TEST_PANEL_ZEROTIER")?;
        return Some(PathBuf::from(dir).join("nicknames"));
    }
    xdg::config_home().map(|dir| dir.join("stilra/zerotier-nicknames"))
}

fn node(text: &str) -> Option<String> {
    stilra_network_api::zerotier::valid_node_id(text).then(|| text.to_ascii_lowercase())
}

fn parse(text: &str) -> Result<BTreeMap<String, String>, NicknameError> {
    let mut names = BTreeMap::new();
    for line in text.lines() {
        let Some((id, name)) = line.split_once('\t') else {
            continue;
        };
        if let (Some(id), Some(name)) = (node(id), clean(name)) {
            if names.len() == MAX_ENTRIES && !names.contains_key(&id) {
                return Err(NicknameError::TooManyEntries);
            }
            names.insert(id, name);
        }
    }
    Ok(names)
}

/// The file's nicknames, none when it is missing. An error means it exists but
/// cannot be read whole, so it must not be replaced.
fn read(file: &Path) -> Result<BTreeMap<String, String>, NicknameError> {
    let opened = match fs::File::open(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        opened => opened?,
    };
    let mut text = String::new();
    opened.take(LIMIT + 1).read_to_string(&mut text)?;
    if text.len() as u64 > LIMIT {
        return Err(NicknameError::FileTooLarge);
    }
    parse(&text)
}

impl Nicknames {
    pub fn load() -> Self {
        Self::at(path())
    }

    pub fn at(file: Option<PathBuf>) -> Self {
        let mut nicknames = Self {
            file,
            names: BTreeMap::new(),
        };
        nicknames.reload();
        nicknames
    }

    /// Re-read the file; an unreadable or oversized one leaves no nicknames.
    pub fn reload(&mut self) {
        self.names = match self.file.as_deref() {
            Some(file) => match read(file) {
                Ok(names) => names,
                Err(error) => {
                    stilra_log::warn!("zerotier", "failed to load nicknames: {error}");
                    BTreeMap::new()
                }
            },
            None => BTreeMap::new(),
        };
    }

    #[inline]
    pub fn get(&self, id: &str) -> Option<&str> {
        let bytes = id.as_bytes();
        if bytes.len() != 10 {
            return None;
        }
        if !bytes.iter().any(u8::is_ascii_uppercase) {
            return self.names.get(id).map(String::as_str);
        }

        let mut buf = [0u8; 10];
        for (dst, &src) in buf.iter_mut().zip(bytes) {
            *dst = src.to_ascii_lowercase();
        }

        let key = std::str::from_utf8(&buf).ok()?;
        self.names.get(key).map(String::as_str)
    }

    /// Set the nickname, or clear it with `None` or a blank name, so the
    /// discovered name shows again. A non-blank name that is still invalid is
    /// refused and the previous nickname stays. Merges with the file's current
    /// content first so another session's edits are not lost, and refuses to
    /// replace a file it cannot read. Returns whether anything changed.
    pub fn set(&mut self, id: &str, name: Option<&str>) -> Result<bool, NicknameError> {
        let _stall = stilra_log::StallGuard::start("zerotier", "nicknames_save", 250);
        let id = node(id).ok_or(NicknameError::InvalidNodeId)?;
        let wanted = match name.filter(|text| !text.trim().is_empty()) {
            Some(text) => Some(clean(text).ok_or(NicknameError::InvalidName)?),
            None => None,
        };
        let file = self.file.as_deref().ok_or(NicknameError::NoLocation)?;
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
                    return Err(NicknameError::TooManyEntries);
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

    fn save(&self) -> Result<(), NicknameError> {
        let file = self.file.as_deref().ok_or(NicknameError::NoLocation)?;
        let mut text = String::with_capacity(HEADER.len() + self.names.len() * 32);
        text.push_str(HEADER);
        for (id, name) in &self.names {
            text.push_str(id);
            text.push('\t');
            text.push_str(name);
            text.push('\n');
        }

        AtomicWrite::private(file).write(text.as_bytes())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
