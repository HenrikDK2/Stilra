use std::{
    ffi::OsStr,
    fs::{self, ReadDir},
    ops::Range,
    os::unix::ffi::OsStrExt,
    path::PathBuf,
};

use super::typo;

/// Incrementally index basenames under one root. Retain one directory handle
/// and share each indexed directory path among its entries.
pub(super) struct FileNames {
    directories: Vec<PathBuf>,
    pending: Vec<PathBuf>,
    reading: Option<ReadDir>,
    indexed: Vec<Name>,
}

struct Name {
    directory: usize,
    original: Box<OsStr>,
    folded: Option<Box<str>>,
}

impl Name {
    fn new(directory: usize, original: Box<OsStr>) -> Self {
        let folded = original
            .to_str()
            .filter(|text| text.is_ascii() && !text.bytes().any(|byte| byte.is_ascii_uppercase()))
            .is_none()
            .then(|| original.to_string_lossy().to_lowercase().into_boxed_str());
        Self {
            directory,
            original,
            folded,
        }
    }

    fn searchable(&self) -> &str {
        self.folded
            .as_deref()
            .unwrap_or_else(|| self.original.to_str().unwrap_or(""))
    }
}

impl FileNames {
    pub(super) fn new(home: Option<PathBuf>) -> Self {
        Self {
            directories: Vec::new(),
            pending: home.into_iter().collect(),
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
            let Some(entries) = &mut self.reading else {
                let Some(directory) = self.pending.pop() else {
                    break;
                };

                if let Ok(entries) = fs::read_dir(&directory) {
                    self.directories.push(directory);
                    self.reading = Some(entries);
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

            if kind.is_dir() {
                self.pending.push(entry.path());
            } else if kind.is_file() {
                self.indexed.push(Name::new(
                    self.directories.len() - 1,
                    original.into_boxed_os_str(),
                ));
            }
        }
    }

    pub(super) fn matches(
        &self,
        range: Range<usize>,
        query: &[&str],
        (exact, possible): (&mut Vec<PathBuf>, &mut Vec<PathBuf>),
        limit: usize,
    ) {
        for name in &self.indexed[range] {
            let basename = name.searchable();

            if query.iter().all(|word| basename.contains(word)) {
                exact.push(self.directories[name.directory].join(&*name.original));

                if exact.len() == limit {
                    break;
                }
            } else if exact.len() + possible.len() < limit
                && query
                    .iter()
                    .all(|word| basename.contains(word) || typo::matches(basename, word))
            {
                possible.push(self.directories[name.directory].join(&*name.original));
            }
        }
    }
}
