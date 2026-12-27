//! Progressive batched snapshot streaming and candidate matching helpers for Files search.

use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs, io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
};

use stilra_desktop_search::path_search::{
    Activity, EntryKind, Match, Metadata, Quality, Query, fold_text,
};
use stilra_sys::time::monotonic_ns;

use super::{SearchUpdate, desktop::DesktopMeta, search_row};

const STREAM_INTERVAL_NS: u64 = 40_000_000;
const STREAM_VISITED: usize = 2048;
const STREAM_SNAPSHOT_CAP: usize = 512;

pub(super) struct RunParams<'a> {
    pub(super) token: u64,
    pub(super) publish_first: bool,
    pub(super) query: &'a Query,
    pub(super) activity: &'a dyn Fn(&Path) -> Activity,
    pub(super) used_in: &'a dyn Fn(&Path) -> bool,
}

pub(super) fn match_candidate(
    query: &Query,
    kind: EntryKind,
    folded: &str,
    original: &OsStr,
    name_letters: u32,
    desktop: Option<&DesktopMeta>,
) -> Option<(Quality, usize)> {
    let file_hit = query
        .could_match(name_letters)
        .then(|| query.path_name(kind, folded, original))
        .flatten()
        .map(|quality| (quality, folded.len()));
    let desktop_hit = desktop
        .filter(|meta| query.could_match(meta.letters))
        .and_then(|meta| {
            query
                .desktop_metadata(&meta.fields())
                .map(|quality| (quality, meta.name_folded.len()))
        });
    file_hit.into_iter().chain(desktop_hit).min()
}

pub(super) fn fold_os_str(name: &OsStr) -> String {
    if name.as_bytes().is_ascii() {
        let mut text = name.to_string_lossy().into_owned();
        text.make_ascii_lowercase();
        text
    } else {
        fold_text(&name.to_string_lossy())
    }
}

pub(super) fn read_symlink_metadata(path: &Path) -> io::Result<Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    Ok(Metadata {
        size: metadata.len(),
        modified: (metadata.mtime() >= 0).then(|| metadata.mtime()),
    })
}

pub(super) struct Collector<'a> {
    pub(super) params: &'a RunParams<'a>,
    pub(super) matches: BTreeMap<Match, Option<Metadata>>,
    pub(super) extra_unreadable: usize,
    published_any: bool,
    dirty: bool,
    visited: usize,
    last_publish_ns: u64,
}

impl<'a> Collector<'a> {
    pub(super) fn new(params: &'a RunParams<'a>) -> Self {
        Self {
            params,
            matches: BTreeMap::new(),
            extra_unreadable: 0,
            published_any: false,
            dirty: false,
            visited: 0,
            last_publish_ns: monotonic_ns(),
        }
    }

    pub(super) fn record_hit(
        &mut self,
        hit: Match,
        metadata: io::Result<Metadata>,
        base_unreadable: usize,
        report: &mut impl FnMut(SearchUpdate),
    ) {
        let metadata = metadata.inspect_err(|_| self.extra_unreadable += 1).ok();
        if self.matches.is_empty() && self.params.publish_first && !self.published_any {
            report(SearchUpdate {
                token: self.params.token,
                rows: vec![search_row(hit.clone(), metadata.as_ref())],
                scanning: true,
                unreadable: base_unreadable + self.extra_unreadable,
            });
            self.published_any = true;
            self.dirty = false;
            self.visited = 0;
            self.last_publish_ns = monotonic_ns();
        }

        self.matches.insert(hit, metadata);
        self.dirty = true;
    }

    pub(super) fn note_visited(
        &mut self,
        base_unreadable: usize,
        report: &mut impl FnMut(SearchUpdate),
    ) {
        self.visited += 1;
        if self.params.publish_first
            && self.dirty
            && (self.visited >= STREAM_VISITED
                || monotonic_ns().saturating_sub(self.last_publish_ns) >= STREAM_INTERVAL_NS)
        {
            self.publish_snapshot(base_unreadable, report);
        }
    }

    pub(super) fn publish_cached_if_any(
        &mut self,
        base_unreadable: usize,
        report: &mut impl FnMut(SearchUpdate),
    ) {
        if !self.matches.is_empty() && self.params.publish_first {
            self.publish_snapshot(base_unreadable, report);
        }
    }

    fn publish_snapshot(&mut self, base_unreadable: usize, report: &mut impl FnMut(SearchUpdate)) {
        let rows = self
            .matches
            .iter()
            .take(STREAM_SNAPSHOT_CAP)
            .map(|(hit, metadata)| search_row(hit.clone(), metadata.as_ref()))
            .collect();
        report(SearchUpdate {
            token: self.params.token,
            rows,
            scanning: true,
            unreadable: base_unreadable + self.extra_unreadable,
        });
        self.published_any = true;
        self.dirty = false;
        self.visited = 0;
        self.last_publish_ns = monotonic_ns();
    }

    pub(super) fn finish(
        self,
        base_unreadable: usize,
        cancelled: &mut impl FnMut() -> bool,
    ) -> Option<SearchUpdate> {
        let mut rows = Vec::with_capacity(self.matches.len());
        for (hit, metadata) in self.matches {
            if cancelled() {
                return None;
            }

            rows.push(search_row(hit, metadata.as_ref()));
        }

        Some(SearchUpdate {
            token: self.params.token,
            rows,
            scanning: false,
            unreadable: base_unreadable + self.extra_unreadable,
        })
    }
}
