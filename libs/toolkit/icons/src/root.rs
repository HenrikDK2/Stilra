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
    checked: std::time::Instant,
}

impl Root {
    pub fn open(path: PathBuf) -> Self {
        Self {
            cache: ThemeCache::open(&path),
            path,
            present: HashMap::new(),
            checked: std::time::Instant::now(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Cache each directory prefix; a missing parent such as `48x48` rules out
    /// every `48x48/<context>` without probing the children.
    pub fn has_directory(&mut self, directory: &str) -> bool {
        if self.checked.elapsed() >= crate::MISS_TTL {
            self.present.retain(|_, found| *found);
            self.checked = std::time::Instant::now();
        }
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
