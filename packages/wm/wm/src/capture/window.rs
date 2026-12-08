//! Toplevel capture source: one window's surface tree, live while covered or hidden.
//!
//! Damage comes from the tree's commits, not from composed output damage, and the
//! frame is composited from surface pixels after the display frame was handed to
//! the backend. The display indicator is independent of the window copy.
//! Behavior: `docs/behavior/behavior-capture.md` `# Screen sharing`
//! and `docs/behavior/behavior-display.md` `# Presentation feedback`.

#[path = "window_composite.rs"]
mod composite;
#[path = "window_hidden.rs"]
mod hidden;
#[path = "window_damage.rs"]
mod intake;
#[path = "window_tree.rs"]
mod tree;

#[path = "window_direct.rs"]
mod direct;

use super::{FrameObject, damage::FrameDamage, exclude::Layout};
use crate::state::PixelStorage;

pub(super) use composite::Image;
pub(super) use composite::frame_span;
use composite::{Canvas, FrameSpan, single_image};
use tree::Members;
use wm_core::layout::Rect;

const BYTES_PER_PIXEL: usize = 4;

/// Toplevel source state of one capture session.
pub(crate) struct Window {
    pub(super) surface: u32,
    pub(super) generation: u64,
    /// Window size at the origin, as last advertised by `buffer_size`.
    bounds: Rect,
    /// Placement fingerprint of the last composite (`Members::layout`).
    layout: u64,
    /// Tree damage not yet composited into `staging`.
    fresh: FrameDamage,
    /// Composited window image; allocated only when the tree is more than one opaque surface.
    staging: PixelStorage,
    /// `staging` holds the window everywhere outside `fresh`.
    staged: bool,
    /// Armed frame whose hidden-surface frame callbacks already fired without a delivery.
    fired: Option<FrameObject>,
    /// The whole image covered while an exclude rule matches the toplevel.
    exclusion: Layout,
}

pub(in crate::capture) fn find(
    surfaces: &[crate::state::Surface],
    (surface, generation): (u32, u64),
) -> Option<usize> {
    surfaces
        .iter()
        .position(|s| s.id == surface && s.map_generation == generation && s.mapped)
}

pub(in crate::capture) fn buffer_bounds(surface: &crate::state::Surface) -> Rect {
    Rect::new(0, 0, surface.image_w.max(1), surface.image_h.max(1))
}

pub(super) struct Tree {
    members: Members,
    pub(super) changed: bool,
}

impl Tree {
    /// Only wait for a live member with an in-flight copy of GPU-only content.
    pub(super) fn readback_pending(&self, surfaces: &[crate::state::Surface]) -> bool {
        self.members
            .as_slice()
            .iter()
            .any(|member| surfaces[member.index].dma.restoring())
    }
}

impl Window {
    pub(in crate::capture) fn new((surface, generation): (u32, u64), bounds: Rect) -> Self {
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

    pub(super) fn key(&self) -> (u32, u64) {
        (self.surface, self.generation)
    }

    pub(super) fn resize(&mut self, bounds: Rect) -> PixelStorage {
        self.bounds = bounds;
        self.fresh = FrameDamage::full(bounds);

        self.take_staging()
    }

    pub(super) fn take_staging(&mut self) -> PixelStorage {
        self.staged = false;
        std::mem::take(&mut self.staging)
    }

    pub(super) fn members(&mut self, surfaces: &[crate::state::Surface], root: usize) -> Tree {
        let members = Members::list(surfaces, root);
        let layout = members.layout(surfaces);
        let changed = layout != self.layout;

        if changed {
            self.layout = layout;
            self.fresh.add(self.bounds);
        }

        Tree { members, changed }
    }

    pub(super) fn prepare(
        &mut self,
        surfaces: &[crate::state::Surface],
        tree: &Tree,
        root: usize,
        span: Option<FrameSpan<'_>>,
        masked: bool,
    ) -> Image {
        let image = single_image(&surfaces[root], tree.members.as_slice().len(), span);

        if !matches!(image, Image::Staging) {
            self.staged = false;
        } else if !masked && (!self.staged || !self.fresh.is_empty()) {
            self.composite(surfaces, &tree.members, span);
        }

        image
    }

    pub(super) fn staging(&self) -> &PixelStorage {
        &self.staging
    }

    /// The window at the origin: frame crop and client damage bounds of its session.
    pub(crate) fn bounds(&self) -> Rect {
        self.bounds
    }

    fn shows(&self, toplevel: &crate::state::Surface) -> bool {
        toplevel.id == self.surface && toplevel.map_generation == self.generation
    }

    /// Bring `staging` up to date over `fresh`; the first pass paints the whole window.
    fn composite(
        &mut self,
        surfaces: &[crate::state::Surface],
        members: &Members,
        span: Option<FrameSpan<'_>>,
    ) {
        let bytes = self.bounds.w as usize * self.bounds.h as usize * BYTES_PER_PIXEL;

        // Sized once per window size; steady-state frames reuse it.
        if self.staging.len() != bytes {
            self.staging = PixelStorage::new(bytes);
            self.staged = false;
        }

        if !self.staged {
            self.fresh = FrameDamage::full(self.bounds);
            self.staged = true;
        }

        let mut canvas = Canvas {
            pixels: &mut self.staging,
            width: self.bounds.w,
        };

        composite::composite(
            &mut canvas,
            self.fresh.rects(),
            surfaces,
            members.as_slice(),
            span,
        );
        self.fresh.clear();
    }
}
