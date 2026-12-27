use std::{
    cell::LazyCell,
    collections::{HashMap, VecDeque},
    fs::File,
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use stilra_os_api::xdg;

mod names;
mod persist;
mod unchanged;

use super::{
    cache::State,
    file_cache::Entries,
    rank::{Parent, Ranked},
    steam,
};
use crate::path_search::{EntryKind, Query, walk};
use names::Names;

/// Incrementally index basenames, sharing each indexed directory path among its entries.
pub(super) struct FileNames {
    roots: Vec<PathBuf>,
    directories: Vec<Directory>,
    pending: VecDeque<Scan>,
    reading: Option<(Source, Scan, Arc<walk::Root>)>,
    names: Names,
    cache: Option<persist::Persist>,
}

/// An indexed directory. Its names lie together, up to the first one of the next directory.
struct Directory {
    path: PathBuf,
    first: usize,
}

/// Where a directory's entries come from: the disk, or a cached listing that still holds.
enum Source {
    Disk(walk::Reader),
    Known(Entries, Arc<File>),
}

#[derive(Clone, Copy)]
enum Scope {
    VisibleTree,
    GameFolders,
}

struct Scan {
    directory: walk::Directory,
    scope: Scope,
}

impl FileNames {
    pub(super) fn new() -> Self {
        Self::walk(Self::roots(), false)
    }

    /// Starting directories of the walk: the home tree, then each Steam library's game folders.
    pub(super) fn roots() -> Vec<(PathBuf, bool)> {
        let home = xdg::home();
        let steam = steam::common_dirs(home.as_deref(), xdg::data_home().as_deref());

        Self::scoped_roots(home, steam)
    }

    fn scoped_roots(home: Option<PathBuf>, mut steam: Vec<PathBuf>) -> Vec<(PathBuf, bool)> {
        if let Some(tree) = home.as_deref().and_then(|path| path.canonicalize().ok()) {
            steam.retain(|root| {
                !root.strip_prefix(&tree).is_ok_and(|relative| {
                    relative
                        .components()
                        .all(|part| !part.as_os_str().as_encoded_bytes().starts_with(b"."))
                })
            });
        }

        home.into_iter()
            .map(|path| (path, true))
            .chain(steam.into_iter().map(|path| (path, false)))
            .collect()
    }

    fn walk(roots: Vec<(PathBuf, bool)>, record: bool) -> Self {
        let paths: Vec<PathBuf> = roots.iter().map(|(path, _)| path.clone()).collect();
        let pending = roots
            .into_iter()
            .filter(|(path, _)| !walk::is_virtual_fs(path))
            .map(|(path, visible)| Scan {
                directory: walk::Directory::root(path),
                scope: if visible {
                    Scope::VisibleTree
                } else {
                    Scope::GameFolders
                },
            })
            .collect();

        Self {
            roots: paths.clone(),
            directories: Vec::new(),
            pending,
            reading: None,
            names: Names::default(),
            cache: record.then(|| persist::Persist {
                roots: paths,
                states: Vec::new(),
                known: HashMap::new(),
                saved: false,
            }),
        }
    }

    pub(super) fn len(&self) -> usize {
        self.names.len()
    }

    pub(super) fn complete(&self) -> bool {
        self.reading.is_none() && self.pending.is_empty()
    }

    pub(super) fn advance(&mut self, budget: usize) {
        for _ in 0..budget {
            let Some((source, scan, root)) = &mut self.reading else {
                let Some(directory) = self.pending.pop_front() else {
                    break;
                };

                self.reading = self.open(directory);
                continue;
            };

            let visible_tree = matches!(scan.scope, Scope::VisibleTree);
            let (name, handle) = match source {
                Source::Disk(reader) => match reader.next(false) {
                    None => {
                        self.reading = None;
                        continue;
                    }
                    Some(Ok(Some((name, kind)))) if scan.scope.includes(kind) => {
                        (self.names.push(&name, kind), &reader.handle)
                    }
                    Some(Err(_)) => {
                        if let Some(state) = self
                            .cache
                            .as_mut()
                            .and_then(|cache| cache.states.last_mut())
                        {
                            *state = State::Unsettled;
                        }

                        continue;
                    }
                    Some(Ok(_)) => continue,
                },
                Source::Known(entries, handle) => {
                    let Some((place, kind)) = entries.next(self.names.stored()) else {
                        self.reading = None;
                        continue;
                    };

                    (self.names.push_stored(place, kind), &*handle)
                }
            };

            if visible_tree && name.is_directory() {
                let child_path = scan.directory.path.join(name.original());
                if !root.is_virtual_child(&child_path) {
                    let parent =
                        (self.pending.len() < walk::MAX_BUFFERED_PARENTS).then_some(handle);
                    self.pending.push_back(Scan {
                        directory: scan.directory.child(name.original(), root, parent),
                        scope: Scope::VisibleTree,
                    });
                }
            }
        }
    }

    /// Start reading from a cached listing while its stamp holds, else from the open directory.
    fn open(&mut self, scan: Scan) -> Option<(Source, Scan, Arc<walk::Root>)> {
        let (handle, root) = scan.directory.open().ok()??;
        let path = &scan.directory.path;
        if let Some(persist) = &mut self.cache {
            let state = State::opened(&handle, false);
            if let Some((known, entries)) = persist.known.remove(path)
                && known.holds(&state)
            {
                persist.states.push(known);
                self.enter(path.clone());
                return Some((Source::Known(entries, handle), scan, root));
            }

            let reader = walk::Reader::open(handle).ok()?;
            persist.states.push(state);
            self.enter(path.clone());
            Some((Source::Disk(reader), scan, root))
        } else {
            let reader = walk::Reader::open(handle).ok()?;
            self.enter(path.clone());
            Some((Source::Disk(reader), scan, root))
        }
    }

    /// Names added from here on are in the directory `path`.
    fn enter(&mut self, path: PathBuf) {
        self.directories.push(Directory {
            path,
            first: self.names.len(),
        });
    }

    /// The names of the directory at `index`.
    fn names_in(&self, index: usize) -> Range<usize> {
        let next = self.directories.get(index + 1);

        self.directories[index].first..next.map_or(self.names.len(), |next| next.first)
    }

    fn root_for(&self, directory: &Path) -> Option<&Path> {
        self.roots
            .iter()
            .find(|root| directory.starts_with(root))
            .map(PathBuf::as_path)
    }

    pub(super) fn matches(&self, range: Range<usize>, query: &Query, ranked: &mut Ranked<'_>) {
        let scores = ranked.scores();
        let entered = |directory: &Directory| directory.first <= range.start;
        let first = self.directories.partition_point(entered).saturating_sub(1);

        for (index, directory) in self.directories.iter().enumerate().skip(first) {
            let names = self.names_in(index);

            if names.start >= range.end {
                break;
            }

            let included = match self.root_for(&directory.path) {
                Some(root) => query.includes_parent_in(&directory.path, root),
                None => query.includes_parent(&directory.path),
            };
            if !included {
                continue;
            }

            let parent = LazyCell::new(|| Parent::new(&directory.path, scores));
            let names = names.start.max(range.start)..names.end.min(range.end);

            for name in self.names.range(names) {
                if !query.could_match(name.letters()) {
                    continue;
                }

                let searched = name.searched();
                let Some(quality) = query.path_name(name.kind(), searched, name.original()) else {
                    continue;
                };

                ranked.consider(
                    quality,
                    || *parent,
                    name.kind(),
                    searched.len(),
                    || directory.path.join(name.original()),
                );
            }
        }
    }
}

impl Scope {
    fn includes(self, kind: EntryKind) -> bool {
        match self {
            Self::VisibleTree => kind != EntryKind::Other,
            Self::GameFolders => kind == EntryKind::Directory,
        }
    }
}
