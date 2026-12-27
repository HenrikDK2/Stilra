//! Segment-aware ancestor path filtering for queries containing `/`.

use std::path::{Path, PathBuf};

use super::{Normalization, words};

pub(super) struct ParentFilter {
    raw: String,
    segments: Vec<String>,
    absolute: bool,
}

impl ParentFilter {
    pub(super) fn parse(raw: &str) -> Option<Self> {
        let absolute = raw.starts_with('/');
        let segments: Vec<String> = raw
            .split('/')
            .filter(|seg| !seg.is_empty())
            .map(str::to_owned)
            .collect();
        if segments.is_empty() && !absolute {
            return None;
        }

        Some(Self {
            raw: raw.to_owned(),
            segments,
            absolute,
        })
    }

    pub(super) fn matches(
        &self,
        parent: &Path,
        root: Option<&Path>,
        normalization: Normalization,
    ) -> bool {
        if self.absolute {
            let candidate = normalization.apply(&parent.to_string_lossy());
            return candidate == self.raw;
        }

        let scope = root.and_then(|base| {
            let relative = parent.strip_prefix(base).ok()?;
            let mut scoped = base.file_name().map(PathBuf::from).unwrap_or_default();
            scoped.push(relative);
            Some(scoped)
        });
        let target = scope.as_deref().unwrap_or(parent);
        let candidate = normalization.apply(&target.to_string_lossy());
        let mut wanted = self.segments.iter();
        let mut current = wanted.next();

        for component in candidate.split('/').filter(|part| !part.is_empty()) {
            let Some(segment) = current else {
                return true;
            };

            if segment_matches(component, segment, normalization) {
                current = wanted.next();
            }
        }

        current.is_none()
    }
}

fn segment_matches(component: &str, segment: &str, normalization: Normalization) -> bool {
    match segment.chars().count() {
        0 => true,
        1 => component == segment,
        2 => {
            component.starts_with(segment)
                || words::matches_at_word_start(component, None, normalization, segment)
        }
        _ => component.contains(segment),
    }
}
