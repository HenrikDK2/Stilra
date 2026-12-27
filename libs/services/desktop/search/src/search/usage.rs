use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::Read,
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
};

use stilra_os_api::{AtomicWrite, xdg};
use stilra_sys::fs::open_regular;

use crate::path_search::Activity;

const CAPACITY: usize = 256;
const MAX_KEY: usize = 4096;

/// A successful desktop action that can improve future search ranking.
///
/// ```no_run
/// use stilra_desktop_search::search::{Usage, remember};
/// remember(Usage::App("org.mozilla.firefox.desktop"));
/// ```
pub enum Usage<'a> {
    App(&'a str),
    Path(&'a Path),
}

impl Usage<'_> {
    fn key(&self) -> (u8, &[u8]) {
        match self {
            Self::App(id) => (b'a', id.as_bytes()),
            Self::Path(path) => (b'p', path.as_os_str().as_bytes()),
        }
    }
}

/// Remember a successful launch or visit in the private, bounded ranking cache.
/// Call from a worker or after a window has dismissed.
pub fn remember(usage: Usage<'_>) {
    let Some(path) = state_file() else { return };
    let (kind, key) = usage.key();

    if key.is_empty() || key.len() > MAX_KEY {
        return;
    }

    let Some(parent) = path.parent() else { return };

    if fs::create_dir_all(parent).is_err() {
        return;
    }

    let Ok(lock) = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path.with_extension("lock"))
    else {
        return;
    };

    if lock.lock().is_err() {
        return;
    }

    let mut records = read(&path);
    let index = records
        .iter()
        .position(|record| record.kind == kind && record.key == key);
    let count = index.map_or(1, |index| records.remove(index).count.saturating_add(1));

    if records.len() == CAPACITY {
        records.remove(0);
    }

    records.push(Record {
        kind,
        key: key.to_vec(),
        count,
    });
    let mut bytes = Vec::new();

    for record in records {
        bytes.push(record.kind);
        bytes.extend(record.count.to_le_bytes());
        bytes.extend((record.key.len() as u16).to_le_bytes());
        bytes.extend(record.key);
    }

    let _ = AtomicWrite::private(path).without_sync().write(&bytes);
}

fn state_file() -> Option<PathBuf> {
    Some(xdg::state_home()?.join("stilra/search-usage"))
}

struct Record {
    kind: u8,
    key: Vec<u8>,
    count: u16,
}

fn read(path: &Path) -> Vec<Record> {
    let mut bytes = Vec::new();
    let max = CAPACITY * (MAX_KEY + 5);

    if open_regular(path)
        .and_then(|file| file.take(max as u64).read_to_end(&mut bytes))
        .is_err()
    {
        return Vec::new();
    }

    let mut input = bytes.as_slice();
    let mut records = Vec::new();

    while let [kind, count_lo, count_hi, length_lo, length_hi, rest @ ..] = input {
        let length = usize::from(u16::from_le_bytes([*length_lo, *length_hi]));

        if length == 0 || length > MAX_KEY || rest.len() < length || records.len() == CAPACITY {
            break;
        }

        let (key, tail) = rest.split_at(length);
        records.push(Record {
            kind: *kind,
            key: key.to_vec(),
            count: u16::from_le_bytes([*count_lo, *count_hi]),
        });
        input = tail;
    }

    records
}

/// Loaded frecency scores for previously launched applications and visited paths.
#[derive(Default)]
pub struct Scores {
    apps: HashMap<Vec<u8>, Activity>,
    paths: HashMap<Vec<u8>, Activity>,
    /// The directories of `paths`.
    parents: HashSet<Vec<u8>>,
}

impl Scores {
    pub fn load() -> Self {
        let mut scores = Self::default();

        if let Some(path) = state_file() {
            for (recency, record) in read(&path).into_iter().enumerate() {
                let map = match record.kind {
                    b'a' => &mut scores.apps,
                    b'p' => &mut scores.paths,
                    _ => continue,
                };

                map.insert(
                    record.key,
                    Activity {
                        count: record.count,
                        recency,
                    },
                );
            }
        }

        let parents = scores.paths().filter_map(Path::parent);
        scores.parents = parents
            .map(|path| path.as_os_str().as_bytes().to_vec())
            .collect();

        scores
    }

    /// Whether [`Self::get`] knows any path in `directory`.
    pub fn used_in(&self, directory: &Path) -> bool {
        self.parents.contains(directory.as_os_str().as_bytes())
    }

    pub fn get(&self, usage: Usage<'_>) -> Activity {
        let (kind, key) = usage.key();

        let map = if kind == b'a' {
            &self.apps
        } else {
            &self.paths
        };

        map.get(key).copied().unwrap_or_default()
    }

    pub(super) fn paths(&self) -> impl Iterator<Item = &Path> {
        self.paths
            .keys()
            .map(|key| Path::new(std::ffi::OsStr::from_bytes(key)))
    }
}

#[cfg(test)]
impl Scores {
    pub fn from_path_activity(activity: &[(&Path, Activity)]) -> Self {
        let mut scores = Self::default();
        for (path, score) in activity {
            scores
                .paths
                .insert(path.as_os_str().as_bytes().to_vec(), *score);
            if let Some(parent) = path.parent() {
                scores
                    .parents
                    .insert(parent.as_os_str().as_bytes().to_vec());
            }
        }
        scores
    }
}
