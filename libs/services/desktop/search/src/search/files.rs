use std::{
    cell::LazyCell,
    collections::HashMap,
    ffi::OsString,
    fs::{self, ReadDir},
    ops::Range,
    os::unix::ffi::OsStrExt,
    path::PathBuf,
};

use stilra_os_api::xdg;

mod names;
mod persist;
mod unchanged;

use super::{
    cache::State,
    file_cache::Entries,
    rank::{Parent, Quality, Query, Ranked},
    steam,
};
use names::{Listed, Names};

/// Incrementally index basenames under one root. Retain one directory handle
/// and share each indexed directory path among its entries.
pub(super) struct FileNames {
    directories: Vec<Directory>,
    pending: Vec<Scan>,
    reading: Option<(Source, Scope)>,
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
    Disk(ReadDir),
    Known(Entries),
}

#[derive(Clone, Copy)]
enum Scope {
    VisibleTree,
    GameFolders,
}

struct Scan {
    path: PathBuf,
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

        home.into_iter()
            .map(|path| (path, true))
            .chain(steam.into_iter().rev().map(|path| (path, false)))
            .collect()
    }

    fn walk(roots: Vec<(PathBuf, bool)>, record: bool) -> Self {
        let paths = roots.iter().map(|(path, _)| path.clone()).collect();
        let pending = roots
            .into_iter()
            .map(|(path, visible)| Scan {
                path,
                scope: if visible {
                    Scope::VisibleTree
                } else {
                    Scope::GameFolders
                },
            })
            .collect();

        Self {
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
            let Some((source, scope)) = &mut self.reading else {
                let Some(directory) = self.pending.pop() else {
                    break;
                };

                self.reading = self.open(directory);
                continue;
            };

            let visible_tree = matches!(scope, Scope::VisibleTree);
            let name = match source {
                Source::Disk(entries) => match next_entry(entries, visible_tree) {
                    Next::Done => {
                        self.reading = None;
                        continue;
                    }
                    Next::Skip => continue,
                    Next::Entry(name, is_directory) => self.names.push(&name, is_directory),
                },
                Source::Known(entries) => {
                    let Some((place, is_directory)) = entries.next(self.names.stored()) else {
                        self.reading = None;
                        continue;
                    };
                    self.names.push_stored(place, is_directory)
                }
            };

            if visible_tree
                && let Some(name) = name.filter(|name| name.is_directory())
                && let Some(directory) = self.directories.last()
            {
                self.pending.push(Scan {
                    path: directory.path.join(name.original()),
                    scope: Scope::VisibleTree,
                });
            }
        }
    }

    /// Start reading `directory`: from its persisted listing while that holds, else the disk.
    fn open(&mut self, directory: Scan) -> Option<(Source, Scope)> {
        let state = self
            .cache
            .as_ref()
            .map(|_| State::of(&directory.path, false));

        if let (Some(persist), Some(state)) = (&mut self.cache, &state)
            && persist
                .known
                .get(&directory.path)
                .is_some_and(|(known, _)| known.holds(state))
        {
            let (state, entries) = persist.known.remove(&directory.path)?;
            persist.states.push(state);
            self.enter(directory.path);

            return Some((Source::Known(entries), directory.scope));
        }

        let entries = fs::read_dir(&directory.path).ok()?;

        if let Some(persist) = &mut self.cache {
            persist.states.push(state.unwrap_or(State::Unsettled));
        }

        self.enter(directory.path);

        Some((Source::Disk(entries), directory.scope))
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

    pub(super) fn matches(&self, range: Range<usize>, query: &Query<'_>, ranked: &mut Ranked<'_>) {
        let scores = ranked.scores();
        let entered = |directory: &Directory| directory.first <= range.start;
        let first = self.directories.partition_point(entered).saturating_sub(1);

        for (index, directory) in self.directories.iter().enumerate().skip(first) {
            let names = self.names_in(index);

            if names.start >= range.end {
                break;
            }

            let included = LazyCell::new(|| query.includes_parent(&directory.path));
            let parent = LazyCell::new(|| Parent::new(&directory.path, scores));

            let names = names.start.max(range.start)..names.end.min(range.end);

            for name in self.names.range(names) {
                let Some(quality) = name.quality(query) else {
                    continue;
                };

                if !*included {
                    break;
                }

                ranked.consider(
                    quality,
                    || *parent,
                    name.is_directory(),
                    || directory.path.join(name.original()),
                );
            }
        }
    }
}

impl Listed<'_> {
    /// How well the name matches, whatever directory it is in.
    fn quality(self, query: &Query<'_>) -> Option<Quality> {
        if !query.could_match(self.letters()) {
            None
        } else if self.is_directory() {
            query.name(self.searched())
        } else {
            query.file(self.searched())
        }
    }
}

enum Next {
    Done,
    Skip,
    Entry(OsString, bool),
}

/// The next indexable entry: directories everywhere, files only in the visible tree.
fn next_entry(entries: &mut ReadDir, visible_tree: bool) -> Next {
    let Some(entry) = entries.next() else {
        return Next::Done;
    };
    let Ok(entry) = entry else { return Next::Skip };
    let name = entry.file_name();

    if name.as_bytes().starts_with(b".") {
        return Next::Skip;
    }

    let Ok(kind) = entry.file_type() else {
        return Next::Skip;
    };

    if kind.is_dir() || (visible_tree && kind.is_file()) {
        Next::Entry(name, kind.is_dir())
    } else {
        Next::Skip
    }
}
