//! Bounded per-root warm tree cache for Files recursive search.

use std::{
    ffi::OsStr,
    ops::Range,
    path::{Path, PathBuf},
};

use stilra_desktop_entries::Locale;
use stilra_desktop_search::path_search::{
    Activity, DirReader, EntryKind, Match, Rank, TreeWalker, letters,
};

use super::{
    SearchUpdate,
    arena::EntryArena,
    desktop,
    stream::{Collector, RunParams, fold_os_str, match_candidate, read_symlink_metadata},
};

pub(super) const MAX_CACHE_ENTRIES: usize = 200_000;

struct CachedDir {
    path: PathBuf,
    depth: usize,
    first: usize,
}

#[derive(Clone, Copy)]
struct DirFlags {
    included: bool,
    used: bool,
}

struct WalkEntry<'a> {
    dir: &'a DirReader,
    name: &'a OsStr,
    kind: EntryKind,
    flags: DirFlags,
}

/// Resumable, bounded in-memory tree snapshot for one `(root, hidden)` search session.
pub(super) struct TreeCache {
    root: PathBuf,
    hidden: bool,
    locale: Locale,
    dirs: Vec<CachedDir>,
    arena: EntryArena,
    walker: Option<TreeWalker>,
    current: Option<DirReader>,
    desktop_reads: usize,
    max_desktop_reads: usize,
    pub(super) unreadable: usize,
    pub(super) capped: bool,
}

impl TreeCache {
    pub(super) fn new(root: PathBuf, hidden: bool) -> Self {
        let walker = TreeWalker::new([root.clone()], hidden);
        Self {
            root,
            hidden,
            locale: Locale::from_env(),
            dirs: Vec::new(),
            arena: EntryArena::default(),
            walker: Some(walker),
            current: None,
            desktop_reads: 0,
            max_desktop_reads: desktop::MAX_DESKTOP_FILES,
            unreadable: 0,
            capped: false,
        }
    }

    #[cfg(test)]
    pub(super) fn with_desktop_limit(mut self, limit: usize) -> Self {
        self.max_desktop_reads = limit;
        self
    }

    #[cfg(test)]
    pub(super) fn desktop_reads(&self) -> usize {
        self.desktop_reads
    }

    pub(super) fn matches_session(&self, root: &Path, hidden: bool) -> bool {
        !self.capped && self.root == root && self.hidden == hidden
    }

    #[cfg(test)]
    pub(super) fn is_complete(&self) -> bool {
        self.walker.is_none() && self.current.is_none() && !self.capped
    }

    pub(super) fn execute(
        &mut self,
        params: &RunParams<'_>,
        cancelled: &mut impl FnMut() -> bool,
        report: &mut impl FnMut(SearchUpdate),
    ) -> Option<SearchUpdate> {
        let mut collector = Collector::new(params);
        if !self.query_cached(&mut collector, cancelled) {
            return None;
        }

        if self.walker.is_some() || self.current.is_some() {
            collector.publish_cached_if_any(self.unreadable, report);
            if !self.advance_walk(&mut collector, cancelled, report) {
                return None;
            }
        }

        collector.finish(self.unreadable, cancelled)
    }

    fn query_cached(
        &self,
        collector: &mut Collector<'_>,
        cancelled: &mut impl FnMut() -> bool,
    ) -> bool {
        let mut checked = 0_usize;
        for (dir_index, dir) in self.dirs.iter().enumerate() {
            if cancelled() {
                return false;
            }

            if !collector
                .params
                .query
                .includes_parent_in(&dir.path, &self.root)
            {
                continue;
            }

            let dir_used = (collector.params.used_in)(&dir.path);
            for entry in self.arena.slice(self.dir_range(dir_index)) {
                checked += 1;
                if checked.is_multiple_of(256) && cancelled() {
                    return false;
                }

                let folded = self.arena.folded(entry);
                let original = self.arena.original(entry);
                let desktop = self.arena.desktop(entry);
                let Some((quality, name_len)) = match_candidate(
                    collector.params.query,
                    entry.kind,
                    folded,
                    original,
                    entry.letters,
                    desktop,
                ) else {
                    continue;
                };

                let path = dir.path.join(original);
                let activity = if dir_used {
                    (collector.params.activity)(&path)
                } else {
                    Activity::default()
                };

                let rank = Rank::new(quality, activity, entry.kind, dir.depth, name_len);
                let metadata = read_symlink_metadata(&path)
                    .inspect_err(|_| collector.extra_unreadable += 1)
                    .ok();
                collector
                    .matches
                    .insert(Match::new(rank, path, entry.kind), metadata);
            }
        }

        true
    }

    fn advance_walk(
        &mut self,
        collector: &mut Collector<'_>,
        cancelled: &mut impl FnMut() -> bool,
        report: &mut impl FnMut(SearchUpdate),
    ) -> bool {
        loop {
            if cancelled() {
                return false;
            }

            if !self.ensure_current_dir() {
                return true;
            }

            let Some(mut dir) = self.current.take() else {
                return true;
            };
            let included = collector
                .params
                .query
                .includes_parent_in(dir.path(), dir.root());
            let flags = DirFlags {
                included,
                used: included && (collector.params.used_in)(dir.path()),
            };

            while let Some(entry) = dir.next_entry() {
                match entry {
                    Ok(Some((name, kind))) => {
                        let step = WalkEntry {
                            dir: &dir,
                            name: &name,
                            kind,
                            flags,
                        };
                        self.record_and_match(step, collector, report);
                    }
                    Ok(None) => {}
                    Err(_) => self.unreadable += 1,
                }

                if cancelled() {
                    self.current = Some(dir);
                    return false;
                }
            }
        }
    }

    fn ensure_current_dir(&mut self) -> bool {
        while self.current.is_none() {
            let Some(walker) = self.walker.as_mut() else {
                return false;
            };

            let Some(step) = walker.next_dir() else {
                self.walker = None;
                return false;
            };

            match step {
                Ok(dir) => {
                    if !self.capped {
                        self.dirs.push(CachedDir {
                            path: dir.path().to_owned(),
                            depth: dir.depth(),
                            first: self.arena.len(),
                        });
                    }

                    self.current = Some(dir);
                }
                Err(_) => self.unreadable += 1,
            }
        }

        true
    }

    fn record_and_match(
        &mut self,
        step: WalkEntry<'_>,
        collector: &mut Collector<'_>,
        report: &mut impl FnMut(SearchUpdate),
    ) {
        if step.kind == EntryKind::Directory
            && let Some(walker) = self.walker.as_mut()
        {
            walker.push_child(step.dir, step.name);
        }

        let folded = fold_os_str(step.name);
        let name_letters = letters(&folded);
        let desktop_meta = if step.kind == EntryKind::File
            && desktop::is_desktop_file(step.name)
            && self.desktop_reads < self.max_desktop_reads
        {
            self.desktop_reads += 1;
            desktop::read_metadata(step.dir, step.name, &self.locale)
        } else {
            None
        };

        let matched = step
            .flags
            .included
            .then(|| {
                match_candidate(
                    collector.params.query,
                    step.kind,
                    &folded,
                    step.name,
                    name_letters,
                    desktop_meta.as_ref(),
                )
            })
            .flatten();

        if !self.capped && self.arena.len() < MAX_CACHE_ENTRIES {
            self.arena
                .push(step.name, &folded, name_letters, step.kind, desktop_meta);
        } else {
            self.capped = true;
        }

        if let Some((quality, name_len)) = matched {
            let path = step.dir.path().join(step.name);
            let activity = if step.flags.used {
                (collector.params.activity)(&path)
            } else {
                Activity::default()
            };

            let rank = Rank::new(quality, activity, step.kind, step.dir.depth(), name_len);
            collector.record_hit(
                Match::new(rank, path, step.kind),
                step.dir.metadata(step.name),
                self.unreadable,
                report,
            );
        }

        collector.note_visited(self.unreadable, report);
    }

    fn dir_range(&self, index: usize) -> Range<usize> {
        let start = self.dirs[index].first;
        let end = self
            .dirs
            .get(index + 1)
            .map_or(self.arena.len(), |next| next.first);
        start..end
    }
}
