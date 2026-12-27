use std::{cmp::Reverse, ffi::OsStr, path::Path};

use super::{Activity, EntryKind, Normalization, parent::ParentFilter, typo::Token, words};

/// Match quality tier, ordered from strongest to weakest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Quality {
    Exact,
    ExactStem,
    Prefix,
    WordPrefix,
    Substring,
    Acronym,
    Identifier,
    Typo { edits: usize, identifier: bool },
}

/// Pre-folded metadata fields for matching an application or `.desktop` entry.
pub struct DesktopFields<'a> {
    pub name_folded: &'a str,
    pub name_original: &'a str,
    pub id_folded: &'a str,
    pub generic_folded: Option<&'a str>,
    pub generic_original: Option<&'a str>,
    pub keywords_folded: &'a [String],
}

/// Compiled path and application query shared by Seek and Files.
pub struct Query {
    text: String,
    versioned: Option<(String, String)>,
    tokens: Vec<Token>,
    parent: Option<ParentFilter>,
    normalization: Normalization,
}

impl Query {
    /// Compile a query using accent- and case-folding normalization.
    pub fn new(text: &str) -> Self {
        Self::with_normalization(text, Normalization::Fold(super::fold::fold))
    }

    pub(crate) fn with_normalization(text: &str, normalization: Normalization) -> Self {
        let normalized = normalization.apply(text.trim());
        Self::from_normalized(&normalized, normalization)
    }

    pub(crate) fn from_normalized(normalized: &str, normalization: Normalization) -> Self {
        let trimmed = normalized.trim_end_matches('/');
        let (parent, name) = trimmed
            .rsplit_once('/')
            .map_or((None, trimmed), |(parent, name)| {
                if parent.is_empty() && !trimmed.starts_with('/') {
                    (None, name)
                } else {
                    (Some(parent), name)
                }
            });
        let versioned = name
            .rsplit_once('.')
            .filter(|(stem, ext)| !stem.is_empty() && matches!(*ext, "exe" | "appimage"))
            .map(|(stem, ext)| (stem.to_owned(), ext.to_owned()));
        Self {
            text: name.to_owned(),
            versioned,
            tokens: name.split_whitespace().map(Token::new).collect(),
            parent: parent.and_then(ParentFilter::parse),
            normalization,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }

    pub(crate) fn has_parent(&self) -> bool {
        self.parent.is_some()
    }

    pub(crate) fn app(&self, fields: &DesktopFields<'_>) -> Option<Quality> {
        if self.parent.is_some() || self.tokens.is_empty() {
            return None;
        }

        self.desktop_metadata(fields)
    }

    /// Match `.desktop` metadata (`Name`, `GenericName`, `Keywords`, `id`) regardless of parent filter.
    pub fn desktop_metadata(&self, fields: &DesktopFields<'_>) -> Option<Quality> {
        if self.tokens.is_empty() {
            return None;
        }

        let display = self.name_with_original(fields.name_folded, Some(fields.name_original));
        if matches!(
            display,
            Some(
                Quality::Exact
                    | Quality::Prefix
                    | Quality::WordPrefix
                    | Quality::Substring
                    | Quality::Acronym
            )
        ) {
            return display;
        }

        let mut best = display;
        best = min_quality(best, self.match_identifier(fields.id_folded, None));
        if let Some(generic) = fields.generic_folded {
            best = min_quality(
                best,
                self.match_identifier(generic, fields.generic_original),
            );
        }

        for keyword in fields.keywords_folded {
            best = min_quality(best, self.match_identifier(keyword, None));
        }

        best
    }

    fn match_identifier(&self, folded: &str, original: Option<&str>) -> Option<Quality> {
        let quality = self.name_with_original(folded, original)?;
        Some(match quality {
            Quality::Typo { edits, .. } => Quality::Typo {
                edits,
                identifier: true,
            },
            _ => Quality::Identifier,
        })
    }

    pub fn could_match(&self, letters: u32) -> bool {
        self.tokens.iter().all(|token| token.could_match(letters))
    }

    pub(crate) fn name_with_original(
        &self,
        folded: &str,
        original: Option<&str>,
    ) -> Option<Quality> {
        if self.tokens.is_empty() {
            return None;
        }

        if folded == self.text {
            return Some(Quality::Exact);
        }

        if folded.starts_with(&self.text) {
            return Some(Quality::Prefix);
        }

        if self.all_substring(folded) {
            return if self.all_word_prefix(folded, original) {
                Some(Quality::WordPrefix)
            } else {
                Some(Quality::Substring)
            };
        }

        if self.tokens.len() == 1
            && words::matches_acronym(&self.text, folded, original, self.normalization)
        {
            return Some(Quality::Acronym);
        }

        self.edits(folded, original).map(|edits| Quality::Typo {
            edits,
            identifier: false,
        })
    }

    // A vendor may insert a dotted version between a program name and
    // extension. Never collapse arbitrary text or change literal matches.
    #[cfg(test)]
    pub(crate) fn file(&self, folded: &str) -> Option<Quality> {
        self.file_with_original(folded, None)
    }

    pub(crate) fn file_with_original(
        &self,
        folded: &str,
        original: Option<&str>,
    ) -> Option<Quality> {
        if self.tokens.is_empty() {
            return None;
        }

        if folded == self.text {
            return Some(Quality::Exact);
        }

        if !self.text.contains('.')
            && let Some((stem, ext)) = folded.rsplit_once('.')
            && !ext.is_empty()
            && stem == self.text
        {
            return Some(Quality::ExactStem);
        }

        if self.matches_versioned(folded) || folded.starts_with(&self.text) {
            return Some(Quality::Prefix);
        }

        if self.all_substring(folded) {
            return if self.all_word_prefix(folded, original) {
                Some(Quality::WordPrefix)
            } else {
                Some(Quality::Substring)
            };
        }

        let (stem_folded, stem_orig) = strip_extension(folded, original);
        if self.tokens.len() == 1
            && words::matches_acronym(&self.text, stem_folded, stem_orig, self.normalization)
        {
            return Some(Quality::Acronym);
        }

        self.edits(folded, original).map(|edits| Quality::Typo {
            edits,
            identifier: false,
        })
    }

    pub fn path_name(&self, kind: EntryKind, folded: &str, original: &OsStr) -> Option<Quality> {
        let orig = original.to_str();
        if kind == EntryKind::Directory {
            self.name_with_original(folded, orig)
        } else {
            self.file_with_original(folded, orig)
        }
    }

    fn matches_versioned(&self, folded: &str) -> bool {
        let Some((stem, ext)) = &self.versioned else {
            return false;
        };

        let Some((candidate, suffix)) = folded.rsplit_once('.') else {
            return false;
        };

        suffix == ext
            && candidate
                .strip_prefix(stem.as_str())
                .and_then(|tail| tail.strip_prefix(['.', '-', '_']))
                .is_some_and(|version| {
                    version
                        .strip_prefix('v')
                        .unwrap_or(version)
                        .split('.')
                        .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                })
    }

    fn all_substring(&self, folded: &str) -> bool {
        self.tokens
            .iter()
            .all(|token| folded.contains(token.text.as_str()))
    }

    fn all_word_prefix(&self, folded: &str, original: Option<&str>) -> bool {
        self.tokens.iter().all(|token| {
            words::matches_at_word_start(folded, original, self.normalization, &token.text)
        })
    }

    fn edits(&self, folded: &str, original: Option<&str>) -> Option<usize> {
        self.tokens
            .iter()
            .map(|token| token.edits(folded, original, self.normalization))
            .sum()
    }

    pub(crate) fn includes_parent(&self, parent: &Path) -> bool {
        self.parent
            .as_ref()
            .is_none_or(|filter| filter.matches(parent, None, self.normalization))
    }

    pub fn includes_parent_in(&self, parent: &Path, root: &Path) -> bool {
        self.parent
            .as_ref()
            .is_none_or(|filter| filter.matches(parent, Some(root), self.normalization))
    }
}

fn strip_extension<'a>(folded: &'a str, original: Option<&'a str>) -> (&'a str, Option<&'a str>) {
    let Some((stem, ext)) = folded.rsplit_once('.') else {
        return (folded, original);
    };

    if stem.is_empty() || ext.is_empty() {
        return (folded, original);
    }

    let orig_stem = original.and_then(|orig| orig.rsplit_once('.').map(|(s, _)| s));
    (stem, orig_stem)
}

fn min_quality(left: Option<Quality>, right: Option<Quality>) -> Option<Quality> {
    left.into_iter().chain(right).min()
}

/// Sort key shared across Seek and Files results.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rank {
    pub(crate) name: Quality,
    pub(crate) activity: Reverse<Activity>,
    file: bool,
    depth: usize,
    name_len: usize,
}

impl Rank {
    pub fn new(
        quality: Quality,
        activity: Activity,
        kind: EntryKind,
        depth: usize,
        name_len: usize,
    ) -> Self {
        Self {
            name: quality,
            activity: Reverse(activity),
            file: kind != EntryKind::Directory,
            depth,
            name_len,
        }
    }
}
