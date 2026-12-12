use std::{cmp::Reverse, path::Path};

use super::{
    PathMatch,
    typo::Token,
    usage::{Score, Scores, Usage},
};

#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Quality {
    Exact,
    Prefix,
    Substring,
    Identifier,
    Typo { edits: usize, identifier: bool },
}

pub(super) struct Query<'a> {
    text: &'a str,
    tokens: Vec<Token<'a>>,
    parent: Option<&'a str>,
}

impl<'a> Query<'a> {
    pub fn new(text: &'a str) -> Self {
        let (parent, name) = text
            .rsplit_once('/')
            .map_or((None, text), |(parent, name)| {
                if name.is_empty() {
                    (None, parent)
                } else {
                    (Some(parent), name)
                }
            });
        Self {
            text: name,
            tokens: name.split_whitespace().map(Token::new).collect(),
            parent,
        }
    }

    pub fn app(&self, name: &str, id: &str) -> Option<Quality> {
        if self.parent.is_some() || self.tokens.is_empty() {
            return None;
        }

        let display = self.name(name);
        if matches!(
            display,
            Some(Quality::Exact | Quality::Prefix | Quality::Substring)
        ) {
            return display;
        }

        let identifier = self.edits(id).map(|edits| match edits {
            0 => Quality::Identifier,
            _ => Quality::Typo {
                edits,
                identifier: true,
            },
        });
        display.into_iter().chain(identifier).min()
    }

    pub fn could_match(&self, letters: u32) -> bool {
        self.tokens.iter().all(|token| token.could_match(letters))
    }

    pub fn name(&self, name: &str) -> Option<Quality> {
        if self.tokens.is_empty() {
            None
        } else if name == self.text {
            Some(Quality::Exact)
        } else if name.starts_with(self.text) {
            Some(Quality::Prefix)
        } else {
            self.edits(name).map(|edits| match edits {
                0 => Quality::Substring,
                _ => Quality::Typo {
                    edits,
                    identifier: false,
                },
            })
        }
    }

    fn edits(&self, name: &str) -> Option<usize> {
        self.tokens.iter().map(|token| token.edits(name)).sum()
    }

    pub fn includes_parent(&self, parent: &Path) -> bool {
        self.parent.is_none_or(|query| {
            let candidate = parent.to_string_lossy().to_lowercase();

            if query.starts_with('/') {
                candidate == query
            } else {
                candidate
                    .strip_suffix(query)
                    .is_some_and(|prefix| prefix.ends_with('/'))
            }
        })
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    name: Quality,
    activity: Reverse<Score>,
    file: bool,
    depth: usize,
}

pub(super) struct Ranked<'a> {
    limit: usize,
    scores: &'a Scores,
    paths: Vec<(Rank, PathMatch)>,
}

impl<'a> Ranked<'a> {
    pub fn new(limit: usize, scores: &'a Scores) -> Self {
        Self {
            limit,
            scores,
            paths: Vec::new(),
        }
    }

    pub fn consider(
        &mut self,
        quality: Quality,
        parent: &Path,
        directory: bool,
        path: impl FnOnce() -> std::path::PathBuf,
    ) {
        if self.paths.len() == self.limit
            && self
                .paths
                .last()
                .is_some_and(|(rank, _)| quality > rank.name)
        {
            return;
        }

        let path = path();
        let rank = Rank {
            name: quality,
            activity: Reverse(self.scores.get(Usage::Path(&path))),
            file: !directory,
            depth: parent.components().count(),
        };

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

    pub fn recent(&mut self, query: &Query<'_>) {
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

            if let Some(quality) = query.name(&name.to_string_lossy().to_lowercase())
                && query.includes_parent(parent)
                && let Ok(metadata) = path.symlink_metadata()
                && (metadata.is_dir() || metadata.is_file())
            {
                self.consider(quality, parent, metadata.is_dir(), || path.to_owned());
            }
        }
    }

    pub fn paths(&self) -> impl Iterator<Item = &PathMatch> {
        self.paths.iter().map(|(_, path)| path)
    }
}
