use std::{cmp::Reverse, path::Path};

use super::{Activity, EntryKind, Normalization, typo::Token};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Quality {
    Exact,
    Prefix,
    Substring,
    Identifier,
    Typo { edits: usize, identifier: bool },
}

pub(crate) struct Query<'a> {
    text: &'a str,
    versioned: Option<(&'a str, &'a str)>,
    tokens: Vec<Token<'a>>,
    parent: Option<&'a str>,
    normalization: Normalization,
}

impl<'a> Query<'a> {
    pub fn new(text: &'a str) -> Self {
        Self::with_normalization(text, Normalization::Lowercase)
    }

    pub(crate) fn with_normalization(text: &'a str, normalization: Normalization) -> Self {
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
            normalization,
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
    pub(crate) fn file(&self, name: &str) -> Option<Quality> {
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

    pub(crate) fn path_name(&self, kind: EntryKind, name: &str) -> Option<Quality> {
        if kind == EntryKind::Directory {
            self.name(name)
        } else {
            self.file(name)
        }
    }

    fn edits(&self, name: &str) -> Option<usize> {
        self.tokens.iter().map(|token| token.edits(name)).sum()
    }

    pub fn includes_parent(&self, parent: &Path) -> bool {
        self.parent.is_none_or(|query| {
            let candidate = self.normalization.apply(&parent.to_string_lossy());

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Rank {
    pub(crate) name: Quality,
    pub(crate) activity: Reverse<Activity>,
    file: bool,
    depth: usize,
}

impl Rank {
    pub(crate) fn new(quality: Quality, activity: Activity, kind: EntryKind, depth: usize) -> Self {
        Self {
            name: quality,
            activity: Reverse(activity),
            file: kind != EntryKind::Directory,
            depth,
        }
    }
}
