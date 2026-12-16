use std::{cmp::Reverse, path::Path};

use super::{
    PathMatch,
    typo::Token,
    usage::{Score, Scores, Usage},
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Quality {
    Exact,
    Prefix,
    Substring,
    Identifier,
    Typo { edits: usize, identifier: bool },
}

pub(super) struct Query<'a> {
    text: &'a str,
    versioned: Option<(&'a str, &'a str)>,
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
            versioned: name
                .rsplit_once('.')
                .filter(|(stem, ext)| !stem.is_empty() && matches!(*ext, "exe" | "appimage")),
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

    // A vendor may insert a dotted version between a program name and
    // extension. Never collapse arbitrary text or change literal matches.
    pub fn file(&self, name: &str) -> Option<Quality> {
        if let Some((stem, ext)) = self.versioned
            && let Some((candidate, suffix)) = name.rsplit_once('.')
            && suffix == ext
            && let Some(tail) = candidate.strip_prefix(stem)
            && let Some(version) = tail.strip_prefix(['.', '-', '_'])
            && version
                .strip_prefix('v')
                .unwrap_or(version)
                .split('.')
                .all(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
        {
            return Some(Quality::Prefix);
        }
        self.name(name)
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

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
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

        // Preserve the best file even when the ordinary top matches are
        // all folders. No filesystem reads or guesses about executability.
        if !directory
            && quality == Quality::Prefix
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

            // perf-ok: per-item string, count bounded by the input list
            let folded = name.to_string_lossy().to_lowercase();
            if let Some(quality) = query.file(&folded)
                && query.includes_parent(parent)
                && let Ok(metadata) = path.symlink_metadata()
                && (metadata.is_dir() || metadata.is_file())
            {
                let quality = if metadata.is_dir() {
                    let Some(quality) = query.name(&folded) else {
                        continue;
                    };
                    quality
                } else {
                    quality
                };
                self.consider(quality, parent, metadata.is_dir(), || path.to_owned());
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
mod tests {
    use super::*;

    #[test]
    fn versioned_program_names_keep_their_extension() {
        for (query, file) in [
            ("bsglauncher.exe", "bsglauncher.15.2.0.4683.exe"),
            ("example.appimage", "example-v1.2.appimage"),
        ] {
            let query = Query::new(query);
            assert!(matches!(query.file(file), Some(Quality::Prefix)));
            assert!(matches!(query.file(query.text), Some(Quality::Exact)));
        }
        let query = Query::new("bsglauncher.exe");
        for name in [
            "bsglauncher.docs.exe",
            "bsglauncher.15.2.exe.txt",
            "bsglauncher-helper.exe",
        ] {
            assert!(query.file(name).is_none());
        }
        assert!(
            Query::new("invoice.pdf")
                .file("invoice.15.2.1.pdf")
                .is_none()
        );
    }

    #[test]
    fn crowded_prefix_keeps_a_file_without_displacing_the_leading_folder() {
        let scores = Scores::default();
        for index in [0, 5, 12] {
            let mut ranked = Ranked::new(8, &scores);
            let dir = Path::new("/home/test");
            for i in 0..=12 {
                if i == index {
                    ranked.consider(Quality::Prefix, dir, false, || {
                        dir.join("nvforever-launcher")
                    });
                } else {
                    ranked.consider(Quality::Prefix, dir, true, || {
                        dir.join(format!("nvforever-{i}"))
                    });
                }
            }
            let paths: Vec<_> = ranked.paths().collect();
            assert_eq!(paths.len(), 8);
            assert!(paths[0].directory);
            assert!(paths[2].path.ends_with("nvforever-launcher"));
            assert_eq!(paths.iter().filter(|item| !item.directory).count(), 1);
        }
    }
}
