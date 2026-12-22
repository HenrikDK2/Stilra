//! Parent chains of subsurfaces and popups, resolved through one index.

mod nesting;
pub(crate) use nesting::{MAX_NESTING_DEPTH, NestingError, check_nesting};

use super::Surface;
use std::collections::{HashMap, HashSet};
use wayland_server::Resource;
use wayland_server::backend::ObjectId;
use wayland_server::protocol::wl_surface::WlSurface;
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

    /// Index of the surface `object`, if tracked.
    pub(crate) fn position(&self, object: &WlSurface) -> Option<usize> {
        self.0.get(&object.id()).copied()
    }

    /// Index of the parent (subsurface parent, else popup parent) of `surface`, if tracked.
    pub(crate) fn parent(&self, surface: &Surface) -> Option<usize> {
        let parent = surface
            .sub
            .as_ref()
            .map(|sub| &sub.parent)
            .or_else(|| surface.popups.xdg.as_ref().map(|popup| &popup.parent))?;

        self.position(parent)
    }

    /// Fills `order` with every popup, each once and after the popups it hangs from.
    pub(crate) fn popups_after_parents(&self, surfaces: &[Surface], order: &mut Vec<usize>) {
        order.clear();
        let mut listed = vec![false; surfaces.len()];

        for index in 0..surfaces.len() {
            let chain = order.len();
            let mut next = Some(index);

            while let Some(popup) = next.filter(|&i| surfaces[i].popups.xdg.is_some() && !listed[i])
            {
                listed[popup] = true;
                order.push(popup);
                next = self.parent(&surfaces[popup]);
            }

            order[chain..].reverse();
        }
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

    /// Surfaces that surface `index` hangs from, the nearest first, at most `len` of them so a
    /// cycle cannot loop forever.
    pub(crate) fn ancestors<'a>(
        &'a self,
        surfaces: &'a [Surface],
        index: usize,
    ) -> impl Iterator<Item = usize> + 'a {
        let above = |&index: &usize| self.parent(&surfaces[index]);
        std::iter::successors(above(&index), above).take(surfaces.len())
    }

    /// Root of surface `index`: its parent chain followed to the end.
    pub(crate) fn root(&self, surfaces: &[Surface], index: usize) -> usize {
        self.ancestors(surfaces, index).last().unwrap_or(index)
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
    pub(crate) popups: Vec<usize>,
}

#[cfg(feature = "unit-tests")]
mod tests;
