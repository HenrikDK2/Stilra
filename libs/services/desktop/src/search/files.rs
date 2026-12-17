use std::{
    collections::HashMap,
    ffi::OsStr,
    fs::{self, ReadDir},
    ops::Range,
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    vec::IntoIter,
};

use stilra_os::xdg;

mod persist;

use super::{
    cache::State,
    rank::{Query, Ranked},
    steam, typo,
};

/// Incrementally index basenames under one root. Retain one directory handle
/// and share each indexed directory path among its entries.
pub(super) struct FileNames {
    directories: Vec<PathBuf>,
    pending: Vec<Scan>,
    reading: Option<(Source, Scope)>,
    indexed: Vec<Name>,
    cache: Option<persist::Persist>,
}

/// Where a directory's entries come from: the disk, or a cached listing that still holds.
enum Source {
    Disk(ReadDir),
    Known(IntoIter<(Box<OsStr>, bool)>),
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

struct Name {
    directory: usize,
    is_directory: bool,
    letters: u32,
    original: Box<OsStr>,
    folded: Option<Box<str>>,
}

impl Name {
    fn new(directory: usize, original: Box<OsStr>, is_directory: bool) -> Self {
        let folded = original
            .to_str()
            .filter(|text| text.is_ascii() && !text.bytes().any(|byte| byte.is_ascii_uppercase()))
            .is_none()
            .then(|| original.to_string_lossy().to_lowercase().into_boxed_str());
        let mut name = Self {
            letters: 0,
            directory,
            is_directory,
            original,
            folded,
        };
        name.letters = typo::letters(name.searchable());
        name
    }

    fn searchable(&self) -> &str {
        self.folded
            .as_deref()
            .unwrap_or_else(|| self.original.to_str().unwrap_or(""))
    }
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
            indexed: Vec::new(),
            cache: record.then(|| persist::Persist {
                roots: paths,
                states: Vec::new(),
                known: HashMap::new(),
                read_disk: false,
                saved: false,
            }),
        }
    }

    pub(super) fn len(&self) -> usize {
        self.indexed.len()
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
            let (original, is_directory) = match next_entry(source, visible_tree) {
                Next::Done => {
                    self.reading = None;
                    continue;
                }
                Next::Skip => continue,
                Next::Entry(original, is_directory) => (original, is_directory),
            };

            let directory = self.directories.len() - 1;

            if is_directory && visible_tree {
                self.pending.push(Scan {
                    path: self.directories[directory].join(&*original),
                    scope: Scope::VisibleTree,
                });
            }

            self.indexed
                .push(Name::new(directory, original, is_directory));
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
                .is_some_and(|known| known.state.holds(state))
        {
            let known = persist.known.remove(&directory.path)?;
            persist.states.push(known.state);
            self.directories.push(directory.path);

            return Some((Source::Known(known.entries.into_iter()), directory.scope));
        }

        let entries = fs::read_dir(&directory.path).ok()?;

        if let Some(persist) = &mut self.cache {
            persist.states.push(state.unwrap_or(State::Unsettled));
            persist.read_disk = true;
        }

        self.directories.push(directory.path);

        Some((Source::Disk(entries), directory.scope))
    }

    pub(super) fn matches(&self, range: Range<usize>, query: &Query<'_>, ranked: &mut Ranked<'_>) {
        for name in &self.indexed[range] {
            if !query.could_match(name.letters) {
                continue;
            }

            let quality = if name.is_directory {
                query.name(name.searchable())
            } else {
                query.file(name.searchable())
            };
            let Some(quality) = quality else {
                continue;
            };

            let parent = &self.directories[name.directory];

            if query.includes_parent(parent) {
                ranked.consider(quality, parent, name.is_directory, || {
                    parent.join(&*name.original)
                });
            }
        }
    }
}

enum Next {
    Done,
    Skip,
    Entry(Box<OsStr>, bool),
}

/// The next indexable entry: directories everywhere, files only in the visible tree.
fn next_entry(source: &mut Source, visible_tree: bool) -> Next {
    match source {
        Source::Known(entries) => entries
            .next()
            .map_or(Next::Done, |(name, is_dir)| Next::Entry(name, is_dir)),
        Source::Disk(entries) => {
            let Some(entry) = entries.next() else {
                return Next::Done;
            };
            let Ok(entry) = entry else { return Next::Skip };
            let original = entry.file_name();

            if original.as_bytes().starts_with(b".") {
                return Next::Skip;
            }

            let Ok(kind) = entry.file_type() else {
                return Next::Skip;
            };

            if kind.is_dir() || (visible_tree && kind.is_file()) {
                Next::Entry(original.into_boxed_os_str(), kind.is_dir())
            } else {
                Next::Skip
            }
        }
    }
}
