//! Toplevel source state of a capture. Compositing it from the surface tree is
//! `stilra-wm`'s `capture/window.rs`.

use crate::exclusions::Layout;
use wm_capture::{damage::FrameDamage, frame::FrameObject};
use wm_core_api::{layout::Rect, pixels::PixelStorage};

/// Toplevel source state of one capture session.
pub struct Window {
    pub surface: u32,
    pub generation: u64,
    /// Window size at the origin, as last advertised by `buffer_size`.
    pub bounds: Rect,
    /// Placement fingerprint of the last composite (`Members::layout`).
    pub layout: u64,
    /// Tree damage not yet composited into `staging`.
    pub fresh: FrameDamage,
    /// Composited window image; allocated only when the tree is more than one opaque surface.
    pub staging: PixelStorage,
    /// `staging` holds the window everywhere outside `fresh`.
    pub staged: bool,
    /// Armed frame whose hidden-surface frame callbacks already fired without a delivery.
    pub fired: Option<FrameObject>,
    /// The whole image covered while an exclude rule matches the toplevel.
    pub exclusion: Layout,
}

impl Window {
    pub fn new((surface, generation): (u32, u64), bounds: Rect) -> Self {
        Self {
            surface,
            generation,
            bounds,
            layout: 0,
            fresh: FrameDamage::full(bounds),
            staging: PixelStorage::default(),
            staged: false,
            fired: None,
            exclusion: Layout::default(),
        }
    }

    #[inline]
    pub fn shows(&self, surface: u32, generation: u64) -> bool {
        self.surface == surface && self.generation == generation
    }

    #[inline]
    pub fn key(&self) -> (u32, u64) {
        (self.surface, self.generation)
    }

    pub fn resize(&mut self, bounds: Rect) -> PixelStorage {
        self.bounds = bounds;
        self.fresh = FrameDamage::full(bounds);

        self.take_staging()
    }

    pub fn take_staging(&mut self) -> PixelStorage {
        self.staged = false;
        std::mem::take(&mut self.staging)
    }
    #[inline]
    pub fn staging(&self) -> &PixelStorage {
        &self.staging
    }

    /// The window at the origin: frame crop and client damage bounds of its session.
    #[inline]
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
}
