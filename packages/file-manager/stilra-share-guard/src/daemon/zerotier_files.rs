//! A ZeroTier network turning PRIVATE or PUBLIC changes no link or address,
//! so the guard watches the saved configurations instead. ZeroTier rewrites
//! a network's file when its controller sends a changed configuration, which
//! includes routine credential refreshes, about once a minute per network.
//! Each rewrite costs one read of that small file; only a changed type or a
//! joined or left network makes the guard ask ZeroTier and recompute.
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs, io,
    os::fd::AsFd,
    path::{Path, PathBuf},
};
use stilra_share_guard::zerotier::{config_network, config_private};
use stilra_sys::inotify::{DirectoryWatch, WatchId};

/// Deepest first: the configurations, then where they will appear. Only one
/// is watched at a time, so ZeroTier's other files never wake the guard.
const CHAIN: [&str; 3] = [
    "/var/lib/zerotier-one/networks.d",
    "/var/lib/zerotier-one",
    "/var/lib",
];
const LIMIT: u64 = 1 << 16;

pub struct ZeroTierFiles {
    chain: Vec<PathBuf>,
    watch: DirectoryWatch,
    /// The watched directory: its index in [`CHAIN`] and descriptor.
    level: Option<(usize, WatchId)>,
    types: BTreeMap<u64, Option<bool>>,
}

/// Every joined network and whether its saved configuration says PRIVATE.
fn scan(directory: &Path) -> BTreeMap<u64, Option<bool>> {
    fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id = config_network(entry.file_name().to_str()?)?;
            let bytes = stilra_sys::fs::read_regular_limited(&entry.path(), LIMIT).ok();
            Some((id, bytes.and_then(|b| config_private(&b))))
        })
        .collect()
}

impl ZeroTierFiles {
    pub fn new() -> io::Result<Self> {
        Self::watching(CHAIN.map(PathBuf::from).to_vec())
    }

    fn watching(chain: Vec<PathBuf>) -> io::Result<Self> {
        let mut files = Self {
            chain,
            watch: DirectoryWatch::new(&[])?,
            level: None,
            types: BTreeMap::new(),
        };
        files.arm();
        files.types = scan(&files.chain[0]);
        Ok(files)
    }

    /// Watch the deepest directory of the chain that exists.
    fn arm(&mut self) {
        if let Some((_, id)) = self.level.take() {
            let _ = self.watch.remove(id);
        }
        self.level = self
            .chain
            .iter()
            .enumerate()
            .find_map(|(index, path)| Some((index, self.watch.add(path).ok()?)));
    }

    /// Drain events: `true` when a network was joined or left or its type
    /// changed.
    pub fn changed(&mut self) -> io::Result<bool> {
        let Some((index, id)) = self.level else {
            self.watch.changed()?;
            return Ok(false);
        };
        let next = index
            .checked_sub(1)
            .and_then(|i| self.chain[i].file_name().map(OsStr::to_owned));
        let (mut rescan, mut rearm) = (false, false);
        self.watch.drain(|event| {
            if event.overflow() {
                rescan = true;
            }
            if event.watch != Some(id) {
                return;
            }
            if event.directory_changed() {
                (rescan, rearm) = (true, true);
            } else if index == 0 {
                rescan |= event
                    .name
                    .and_then(OsStr::to_str)
                    .is_some_and(|name| config_network(name).is_some());
            } else if event.name.is_some() && event.name == next.as_deref() {
                (rescan, rearm) = (true, true);
            }
        })?;
        if rearm {
            self.arm();
        }
        if !rescan {
            return Ok(false);
        }
        let types = scan(&self.chain[0]);
        let changed = types != self.types;
        self.types = types;
        Ok(changed)
    }
}

impl AsFd for ZeroTierFiles {
    fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
        self.watch.as_fd()
    }
}

#[cfg(test)]
mod tests;
