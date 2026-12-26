//! One installed copy of a theme: `<icon dir>/<theme name>`.

use super::theme_cache::ThemeCache;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

pub struct Root {
    path: PathBuf,
    /// The theme's `icon-theme.cache`, when it has a usable one.
    cache: Option<ThemeCache>,
    /// Whether each icon directory exists here, by path relative to the root. Themes list
    /// many directories that a given copy lacks, and each probe of a missing one is a
    /// wasted `stat`.
    present: HashMap<String, bool>,
    checked: std::time::Instant,
    validated: bool,
}

impl Root {
    pub fn open(path: PathBuf) -> Self {
        Self {
            cache: ThemeCache::open(&path),
            path,
            present: HashMap::new(),
            checked: stilra_sys::time::instant(),
            validated: false,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reopen the GTK index before deriving a search order from it. An open
    /// file still refers to the old inode after a theme update.
    pub fn cache(&mut self, dirs: &[super::theme::Directory]) -> Option<&mut ThemeCache> {
        if stilra_sys::time::instant().duration_since(self.checked) >= crate::MISS_TTL {
            self.present.clear();
            self.validated = false;
            self.cache = ThemeCache::open(&self.path);
            self.checked = stilra_sys::time::instant();
        }

        // An install inside an existing directory leaves the root mtime unchanged.
        if !self.validated
            && let Some(cache) = &self.cache
        {
            self.validated = true;
            if dirs
                .iter()
                .any(|dir| cache.stale_for(&self.path.join(&dir.path)))
            {
                self.cache = None;
            }
        }
        self.cache.as_mut()
    }

    /// Cache each directory prefix; a missing parent such as `48x48` rules out
    /// every `48x48/<context>` without probing the children.
    pub fn has_directory(&mut self, directory: &str) -> bool {
        if let Some(&known) = self.present.get(directory) {
            return known;
        }

        let ends = directory
            .match_indices('/')
            .map(|(end, _)| end)
            .chain(std::iter::once(directory.len()));

        for end in ends {
            let prefix = &directory[..end];
            let exists = match self.present.get(prefix) {
                Some(&known) => known,
                None => {
                    let exists = self.path.join(prefix).is_dir();
                    self.present.insert(prefix.to_owned(), exists);
                    exists
                }
            };

            if !exists {
                self.present.insert(directory.to_owned(), false);
                return false;
            }
        }

        true
    }
}

#[cfg(test)]
mod tests;
