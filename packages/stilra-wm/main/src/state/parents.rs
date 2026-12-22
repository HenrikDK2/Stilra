//! Parent chains of subsurfaces and popups, resolved through one index.

use super::Surface;
use std::collections::{HashMap, HashSet};
use wayland_server::Resource;
use wayland_server::backend::ObjectId;
use wm_core::focus::ArrangedWindow;
use wm_core::layout::Rect;

/// Index into `surfaces` of each surface object: built once so walking a parent chain costs
/// one hash lookup per hop instead of a scan of every surface. Valid until `surfaces` changes.
#[derive(Default)]
pub(crate) struct SurfaceIndex(HashMap<ObjectId, usize>);

impl SurfaceIndex {
    pub(crate) fn build(surfaces: &[Surface]) -> Self {
        let mut index = Self::default();
        index.rebuild(surfaces);
        index
    }

    pub(crate) fn rebuild(&mut self, surfaces: &[Surface]) {
        self.0.clear();
        self.0.reserve(surfaces.len());

        for (i, surface) in surfaces.iter().enumerate() {
            // The first surface with an object wins, as a front-to-back scan would find it.
            self.0.entry(surface.obj.id()).or_insert(i);
        }
    }

    /// Index of the parent (subsurface parent, else popup parent) of `surface`, if tracked.
    pub(crate) fn parent(&self, surface: &Surface) -> Option<usize> {
        let parent = surface
            .sub
            .as_ref()
            .map(|sub| &sub.parent)
            .or_else(|| surface.popups.xdg.as_ref().map(|popup| &popup.parent))?;

        self.0.get(&parent.id()).copied()
    }

    /// Root of surface `index` when its whole parent chain is tracked: `None` for an orphan
    /// (a parent no longer in `surfaces`) or a chain longer than `surfaces`.
    pub(crate) fn tracked_root(&self, surfaces: &[Surface], index: usize) -> Option<usize> {
        let mut current = index;

        for _ in 0..surfaces.len() {
            let surface = &surfaces[current];

            if surface.sub.is_none() && surface.popups.xdg.is_none() {
                return Some(current);
            }

            current = self.parent(surface)?;
        }

        None
    }

    /// Root of surface `index`: its parent chain followed to the end, at most `len` hops so a
    /// cycle cannot loop forever.
    pub(crate) fn root(&self, surfaces: &[Surface], index: usize) -> usize {
        let mut current = index;

        for _ in 0..surfaces.len() {
            let Some(parent) = self.parent(&surfaces[current]) else {
                break;
            };
            current = parent;
        }

        current
    }
}

/// Buffers kept between frames so their work allocates nothing.
#[derive(Default)]
pub(crate) struct Scratch {
    /// Child surfaces a tree commit has yet to visit.
    pub(crate) children: Vec<(super::WlSurface, bool)>,
    pub(crate) arrange: ArrangeScratch,
}

/// Reusable per-frame scratch buffers for `arrange`, `drag_motion`, and `commit_tree`.
#[derive(Default)]
pub(crate) struct ArrangeScratch {
    pub(crate) shown: HashMap<u32, ArrangedWindow>,
    pub(crate) minimized: HashSet<u32>,
    pub(crate) full_by_monitor: Vec<Option<(u32, Rect)>>,
    pub(crate) parents: SurfaceIndex,
    pub(crate) floating: HashSet<u32>,
    pub(crate) children: HashMap<ObjectId, Vec<usize>>,
}

#[cfg(feature = "unit-tests")]
mod tests;
