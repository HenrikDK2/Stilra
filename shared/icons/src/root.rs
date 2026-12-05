//! One installed copy of a theme: `<icon dir>/<theme name>`.

use super::theme_cache::ThemeCache;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

pub struct Root {
    path: PathBuf,
    /// The theme's `icon-theme.cache`, when it has a usable one.
    pub cache: Option<ThemeCache>,
    /// Whether each icon directory exists here, by path relative to the root. Themes list
    /// many directories that a given copy lacks, and each probe of a missing one is a
    /// wasted `stat`.
    present: HashMap<String, bool>,
}

impl Root {
    pub fn open(path: PathBuf) -> Self {
        Self {
            cache: ThemeCache::open(&path),
            path,
            present: HashMap::new(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether `directory` exists below this root; each answer costs at most one `stat`,
    /// and a missing parent such as `48x48` rules out every `48x48/<context>` at once.
    pub fn has_directory(&mut self, directory: &str) -> bool {
        if let Some(&known) = self.present.get(directory) {
            return known;
        }

        let parent_exists = directory
            .rsplit_once('/')
            .is_none_or(|(parent, _)| self.has_directory(parent));
        let exists = parent_exists && self.path.join(directory).is_dir();
        self.present.insert(directory.to_owned(), exists);

        exists
    }
}
