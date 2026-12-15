use std::{
    ffi::OsStr,
    fs::{self, ReadDir},
    ops::Range,
    os::unix::ffi::OsStrExt,
    path::PathBuf,
};

use stilra_os::xdg;

use super::{
    rank::{Query, Ranked},
    steam, typo,
};

/// Incrementally index basenames under one root. Retain one directory handle
/// and share each indexed directory path among its entries.
pub(super) struct FileNames {
    directories: Vec<PathBuf>,
    pending: Vec<Scan>,
    reading: Option<(ReadDir, Scope)>,
    indexed: Vec<Name>,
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
        let home = xdg::home();
        let steam = steam::common_dirs(home.as_deref(), xdg::data_home().as_deref());
        let pending = home
            .into_iter()
            .map(|path| Scan {
                path,
                scope: Scope::VisibleTree,
            })
            .chain(steam.into_iter().rev().map(|path| Scan {
                path,
                scope: Scope::GameFolders,
            }))
            .collect();

        Self {
            directories: Vec::new(),
            pending,
            reading: None,
            indexed: Vec::new(),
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
            let Some((entries, scope)) = &mut self.reading else {
                let Some(directory) = self.pending.pop() else {
                    break;
                };

                if let Ok(entries) = fs::read_dir(&directory.path) {
                    self.directories.push(directory.path);
                    self.reading = Some((entries, directory.scope));
                }

                continue;
            };

            let Some(entry) = entries.next() else {
                self.reading = None;
                continue;
            };

            let Ok(entry) = entry else { continue };
            let original = entry.file_name();

            if original.as_bytes().starts_with(b".") {
                continue;
            }

            let Ok(kind) = entry.file_type() else {
                continue;
            };

            let visible_tree = matches!(scope, Scope::VisibleTree);

            if kind.is_dir() && visible_tree {
                self.pending.push(Scan {
                    path: entry.path(),
                    scope: Scope::VisibleTree,
                });
            }

            if kind.is_dir() || (visible_tree && kind.is_file()) {
                self.indexed.push(Name::new(
                    self.directories.len() - 1,
                    original.into_boxed_os_str(),
                    kind.is_dir(),
                ));
            }
        }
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
