use std::path::Path;

use crate::path_search::{
    Activity, EntryKind, Quality, Query, Rank, fold::fold as fold_for_search,
};

use super::{
    PathMatch,
    usage::{Scores, Usage},
};

/// What the ranks of all names in one directory share.
#[derive(Clone, Copy)]
pub(super) struct Parent {
    depth: usize,
    /// Whether anything in it was opened before.
    used: bool,
}

impl Parent {
    pub fn new(path: &Path, scores: &Scores) -> Self {
        Self {
            depth: path.components().count(),
            used: scores.used_in(path),
        }
    }
}

pub(super) struct Ranked<'a> {
    limit: usize,
    scores: &'a Scores,
    paths: Vec<(Rank, PathMatch)>,
    prefix_file: Option<(Rank, PathMatch)>,
}

impl<'a> Ranked<'a> {
    pub fn new(limit: usize, scores: &'a Scores) -> Self {
        Self {
            limit,
            scores,
            paths: Vec::new(),
            prefix_file: None,
        }
    }

    pub fn scores(&self) -> &'a Scores {
        self.scores
    }

    pub fn consider(
        &mut self,
        quality: Quality,
        parent: impl FnOnce() -> Parent,
        kind: EntryKind,
        name_len: usize,
        path: impl Fn() -> std::path::PathBuf,
    ) {
        if self.paths.len() == self.limit
            && self
                .paths
                .last()
                .is_some_and(|(rank, _)| quality > rank.name)
        {
            return;
        }

        let parent = parent();
        let activity = if parent.used {
            self.scores.get(Usage::Path(&path()))
        } else {
            Activity::default()
        };

        let rank = Rank::new(quality, activity, kind, parent.depth, name_len);
        let directory = kind == EntryKind::Directory;
        // Preserve the best file even when the ordinary top matches are
        // all folders. No filesystem reads or guesses about executability.
        let before = |other: Option<&(Rank, PathMatch)>| other.is_none_or(|(old, _)| rank <= *old);
        let file = !directory && quality == Quality::Prefix && before(self.prefix_file.as_ref());

        // Most names of a large tree rank behind the ones found already: they need no path.
        if !file && self.paths.len() == self.limit && !before(self.paths.last()) {
            return;
        }

        let path = path();

        if file
            && self
                .prefix_file
                .as_ref()
                .is_none_or(|(old, entry)| (rank, &path) < (*old, &entry.path))
        {
            self.prefix_file = Some((
                rank,
                PathMatch {
                    path: path.clone(),
                    directory,
                },
            ));
        }

        let index = self
            .paths
            .binary_search_by(|(other, entry)| (other, &entry.path).cmp(&(&rank, &path)));
        let Err(index) = index else { return };

        if index < self.limit {
            if self.paths.len() == self.limit {
                self.paths.pop();
            }

            self.paths
                .insert(index, (rank, PathMatch { path, directory }));
        }
    }

    pub fn recent(&mut self, query: &Query) {
        for path in self.scores.paths() {
            if !path.is_absolute()
                || path
                    .components()
                    .any(|part| part.as_os_str().as_encoded_bytes().starts_with(b"."))
            {
                continue;
            }

            let Some(name) = path.file_name() else {
                continue;
            };

            let Some(parent) = path.parent() else {
                continue;
            };

            // perf-ok: per-item string, count bounded by the input list
            let folded = fold_for_search(&name.to_string_lossy());
            if let Some(quality) = query.file_with_original(&folded, name.to_str())
                && query.includes_parent(parent)
                && let Ok(metadata) = path.symlink_metadata()
                && (metadata.is_dir() || metadata.is_file())
            {
                let quality = if metadata.is_dir() {
                    let Some(quality) = query.name_with_original(&folded, name.to_str()) else {
                        continue;
                    };

                    quality
                } else {
                    quality
                };
                let parent = || Parent::new(parent, self.scores);
                let kind = EntryKind::from(metadata.file_type());
                self.consider(quality, parent, kind, folded.len(), || path.to_owned());
            }
        }
    }

    pub fn paths(&self) -> impl Iterator<Item = &PathMatch> {
        // Keep the first two results, then show a file alongside folders
        // when they have identical match quality and usage.
        let promoted = self.prefix_file.as_ref().and_then(|(file, entry)| {
            let (rank, item) = self.paths.get(2)?;
            (item.directory && rank.name == file.name && rank.activity == file.activity)
                .then_some(entry)
        });
        let paths = self.paths.iter().map(|(_, path)| path);
        paths
            .clone()
            .take(2)
            .chain(promoted)
            .chain(paths.skip(2).filter(move |entry| Some(*entry) != promoted))
            .take(self.limit)
    }
}

#[cfg(test)]
mod tests;
