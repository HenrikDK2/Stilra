//! Thumbnail viewport queue, tile cache, and lane cancellation state.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use files_core::EntryId;
use files_ops::{lanes::Priority, thumb::TileCache};

use super::{slots, video::Video};

pub const TILE_TOKEN: u64 = u64::MAX - 12;
pub const FLUSH_TOKEN: u64 = u64::MAX - 13;
pub const MAX_MEMORY: usize = 64 * 1024 * 1024;

#[derive(PartialEq, Eq)]
pub struct View {
    pub visible: Range<usize>,
    pub ahead: Range<usize>,
}

pub struct Job {
    pub id: EntryId,
    pub generation: u64,
    /// Decoder lane of a parallel request; zero through the loader lanes.
    pub slot: usize,
}

#[derive(Default, PartialEq, Eq)]
pub enum Flush {
    #[default]
    Clean,
    Dirty,
    Queued,
    Failed,
}

/// Viewport owns the wanted set. One thumbnail request is in the lanes, or one per decoder
/// lane with `files-thumb-parallel`.
#[derive(Default)]
pub struct Thumbnails {
    pub tiles: TileCache<EntryId>,
    /// Only visible, content-identified programs.
    pub programs: HashMap<EntryId, usize>,
    /// Visible files whose content says AppImage, with or without artwork.
    pub app_images: HashSet<EntryId>,
    pub view: Option<View>,
    pub jobs: VecDeque<(EntryId, Priority)>,
    pub pending: Vec<Job>,
    pub slots: slots::Slots,
    pub video: Video,
    pub generation: Arc<AtomicU64>,
    pub size: (usize, usize),
    pub last_scroll: i32,
    pub forward: bool,
    pub excluded: bool,
    pub revision: u64,
    pub flush: Flush,
    pub close_due: Option<u64>,
    pub fill_start: Option<u64>,
}

impl Thumbnails {
    #[inline]
    pub fn retry_deadline(&self) -> Option<u64> {
        self.video.retry
    }

    #[inline]
    pub fn program(&self, id: EntryId) -> bool {
        self.programs.contains_key(&id)
    }

    #[inline]
    pub fn has_previews(&self) -> bool {
        !self.programs.is_empty() || self.tiles.has_tiles()
    }

    #[inline]
    pub fn replan(&mut self) {
        self.view = None;
    }

    pub fn invalidate(&mut self, id: EntryId) {
        self.tiles.remove(id);
        self.programs.remove(&id);
        self.app_images.remove(&id);
        self.replan();

        if self.pending.iter().any(|job| job.id == id) {
            self.cancel_pending();
        }

        if self.video.running(id) {
            self.video.cancel();
        }
    }

    pub fn reset(&mut self) {
        self.suspend();
        self.tiles = TileCache::default();
        self.programs.clear();
        self.app_images.clear();
        self.excluded = false;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn suspend(&mut self) {
        self.replan();
        self.jobs.clear();
        self.fill_start = None;
        self.video.clear();

        self.cancel_pending();
    }

    pub fn cancel_pending(&self) {
        self.slots.cancel_all();
        let current = self.generation.load(Ordering::Relaxed);

        if self.pending.iter().any(|job| job.generation == current) {
            self.generation.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn next_video(&self) -> Option<EntryId> {
        if self.flush == Flush::Queued || self.video.pending.is_some() {
            return None;
        }
        self.video.jobs.front().copied()
    }
}
