//! Foreground and idle lookahead folder size scan tracking and in-place row update helpers.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::{Entries, EntryId, Kind};

/// Maximum foreground folder scans kept in flight concurrently for the active listing.
pub const MAX_INFLIGHT: usize = 8;

/// Maximum background lookahead scans kept in flight when foreground work is idle.
pub const MAX_LOOKAHEAD_INFLIGHT: usize = 2;

/// Visible row move `(from, to)` produced by a final size measurement in `Column::Size` sort.
pub type Movement = Option<(usize, usize)>;

/// One in-flight folder size scan tracked by generation, request id, entry id, and cancel flag.
pub struct Scan {
    pub generation: u64,
    pub request_id: u32,
    pub id: EntryId,
    pub stop: Arc<AtomicBool>,
}

/// Pure tracking state for foreground folder measurements and cancellable idle lookahead scans.
pub struct FolderSizes {
    pub active: Vec<Scan>,
    pub lookahead: Vec<Scan>,
    pub lookahead_done: HashSet<EntryId>,
    pub last_scroll: i32,
    next_request_id: u32,
    pub next: Option<usize>,
    pub unavailable: bool,
    pub settling_estimates: bool,
}

impl Default for FolderSizes {
    fn default() -> Self {
        Self {
            active: Vec::new(),
            lookahead: Vec::new(),
            lookahead_done: HashSet::new(),
            last_scroll: 0,
            next_request_id: 1,
            next: Some(0),
            unavailable: false,
            settling_estimates: false,
        }
    }
}

impl FolderSizes {
    #[inline]
    pub fn cancel(&self) {
        for scan in &self.active {
            scan.stop.store(true, Ordering::Relaxed);
        }

        for scan in &self.lookahead {
            scan.stop.store(true, Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn cancel_lookahead(&mut self) {
        for scan in self.lookahead.drain(..) {
            scan.stop.store(true, Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn rewind(&mut self) {
        self.next = Some(0);
        self.cancel_lookahead();
    }

    pub fn invalidate(&mut self, id: Option<EntryId>) {
        self.rewind();

        if let Some(target) = id {
            self.lookahead_done.remove(&target);

            for scan in &self.active {
                if scan.id == target {
                    scan.stop.store(true, Ordering::Relaxed);
                }
            }

            self.active.retain(|scan| scan.id != target);
        } else {
            self.cancel();
            self.active.clear();
            self.lookahead.clear();
            self.lookahead_done.clear();
        }
    }

    #[inline]
    pub fn is_active(&self, id: EntryId) -> bool {
        self.active.iter().any(|scan| scan.id == id)
    }

    #[inline]
    pub fn is_lookahead_active(&self, id: EntryId) -> bool {
        self.lookahead.iter().any(|scan| scan.id == id)
    }

    #[inline]
    pub fn next_id(&mut self) -> u32 {
        let id = self.next_request_id;
        self.next_request_id = self.next_request_id.wrapping_add(1).max(1);
        id
    }

    /// Cancels offscreen scans and rewinds the background cursor when any scan is evicted
    /// so `Column::Size` mode re-measures evicted folders instead of settling prematurely.
    pub fn evict_offscreen(&mut self, visible: &[EntryId]) -> Vec<EntryId> {
        let visible_set: HashSet<EntryId> = visible.iter().copied().collect();
        let mut evicted = Vec::new();

        self.active.retain(|scan| {
            let keep = visible_set.contains(&scan.id);
            if !keep {
                scan.stop.store(true, Ordering::Relaxed);
                evicted.push(scan.id);
            }
            keep
        });

        if !evicted.is_empty() {
            self.rewind();
        }

        evicted
    }

    #[inline]
    pub fn find_active(&self, generation: u64, request_id: u32) -> Option<&Scan> {
        self.active
            .iter()
            .find(|scan| scan.generation == generation && scan.request_id == request_id)
    }

    #[inline]
    pub fn take_active(&mut self, generation: u64, request_id: u32) -> Option<Scan> {
        let pos = self
            .active
            .iter()
            .position(|scan| scan.generation == generation && scan.request_id == request_id)?;

        Some(self.active.remove(pos))
    }

    #[inline]
    pub fn take_lookahead(&mut self, generation: u64, request_id: u32) -> Option<Scan> {
        let pos = self
            .lookahead
            .iter()
            .position(|scan| scan.generation == generation && scan.request_id == request_id)?;

        Some(self.lookahead.remove(pos))
    }

    /// Picks the next visible uncached subfolder eligible for idle lookahead pre-warming.
    pub fn next_lookahead_candidate(
        &self,
        entries: &Entries,
        visible: &[EntryId],
        current: &Path,
        is_cached: impl Fn(&Path) -> bool,
    ) -> Option<(EntryId, PathBuf)> {
        if self.lookahead.len() >= MAX_LOOKAHEAD_INFLIGHT {
            return None;
        }

        for &id in visible {
            if !entries.kind(id).is_some_and(Kind::is_directory)
                || self.is_lookahead_active(id)
                || self.lookahead_done.contains(&id)
            {
                continue;
            }

            let Some(name) = entries.name(id) else {
                continue;
            };

            let path = current.join(name);
            if is_cached(&path) {
                continue;
            }

            return Some((id, path));
        }

        None
    }
}

impl Drop for FolderSizes {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Adjusts a row index (`cursor` or `anchor`) after moving a single row from `from` to `to`.
#[inline]
pub fn moved_row(row: usize, from: usize, to: usize) -> usize {
    if row == from {
        to
    } else if from < row && row <= to {
        row - 1
    } else if to <= row && row < from {
        row + 1
    } else {
        row
    }
}

/// Applies an interim running byte total in place without moving rows in `Column::Size` sort.
#[inline]
pub fn record_progress(
    entries: &mut Entries,
    id: EntryId,
    bytes: u64,
    invalidate: impl FnOnce(),
) -> Option<bool> {
    let blank = entries.size(id).is_none();
    if !entries.set_directory_size_progress(id, bytes) {
        return None;
    }

    invalidate();
    Some(blank)
}

/// Records a final folder measurement and returns `(was_blank, movement)`.
#[inline]
pub fn record_measurement(
    entries: &mut Entries,
    id: EntryId,
    bytes: Option<u64>,
    settled: bool,
    invalidate: impl FnOnce(),
) -> Option<(bool, Movement)> {
    let blank = entries.size(id).is_none();
    let movement = if settled {
        entries.set_directory_size_in_place(id, bytes);
        None
    } else {
        entries.set_directory_size(id, bytes)
    };

    if blank && bytes.is_none() {
        return None;
    }

    invalidate();
    Some((blank, movement))
}
