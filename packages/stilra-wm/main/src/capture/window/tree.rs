//! A captured toplevel's surface tree: membership and placement in window coordinates.
//!
//! Window coordinates put the toplevel's own buffer at the origin. Subsurfaces and
//! popups land where they appear on screen relative to it; hidden windows place
//! subsurfaces at their offsets and leave popups out.

use crate::state::{Surface, SurfaceIndex};
use std::hash::{DefaultHasher, Hash, Hasher};
use wm_core::layout::Rect;

/// Most surfaces composited per window: the toplevel, its subsurfaces and popups.
pub(super) const MAX_MEMBERS: usize = 32;

/// One tree surface and where its image lies in window coordinates.
#[derive(Clone, Copy, Default)]
pub(super) struct Member {
    pub(super) index: usize,
    pub(super) image: Rect,
}

/// Tree surfaces in stacking order, bottom first. Fixed capacity, so listing never allocates.
pub(super) struct Members {
    entries: [Member; MAX_MEMBERS],
    len: usize,
}

impl Members {
    /// Every placed surface of the tree rooted at `root`, in `State.surfaces` order.
    pub(super) fn list(surfaces: &[Surface], root: usize) -> Self {
        let mut members = Self {
            entries: [Member::default(); MAX_MEMBERS],
            len: 0,
        };

        let mut parents = None;

        for index in 0..surfaces.len() {
            if members.len == MAX_MEMBERS {
                break;
            }

            if root_in(surfaces, index, &mut parents) != Some(root) {
                continue;
            }

            let Some((x, y)) = position_in(surfaces, index, root, &mut parents) else {
                continue;
            };

            let surface = &surfaces[index];
            members.entries[members.len] = Member {
                index,
                image: Rect::new(x, y, surface.image.w, surface.image.h),
            };
            members.len += 1;
        }

        members
    }

    pub(super) fn as_slice(&self) -> &[Member] {
        &self.entries[..self.len]
    }

    /// Fingerprint of placement, size and blending; a change repaints the whole window.
    pub(super) fn layout(&self, surfaces: &[Surface]) -> u64 {
        let mut hasher = DefaultHasher::new();

        for member in self.as_slice() {
            let surface = &surfaces[member.index];
            surface.id.hash(&mut hasher);
            surface.image.alpha.hash(&mut hasher);
            surface.held.is_some().hash(&mut hasher);
            (member.image.x, member.image.y).hash(&mut hasher);
            (member.image.w, member.image.h).hash(&mut hasher);
        }

        hasher.finish()
    }
}

/// `root_of` for loops over many surfaces: `parents` is built on the first child surface met,
/// so a loop over toplevels alone builds nothing.
pub(super) fn root_in(
    surfaces: &[Surface],
    index: usize,
    parents: &mut Option<SurfaceIndex>,
) -> Option<usize> {
    let surface = &surfaces[index];

    if surface.sub.is_none() && surface.popups.xdg.is_none() {
        return Some(index);
    }

    parents
        .get_or_insert_with(|| SurfaceIndex::build(surfaces))
        .tracked_root(surfaces, index)
}

/// Index of the toplevel at the root of surface `index`'s subsurface and popup tree.
// perf-ok: one walk for one surface; loops use `root_in`.
pub(super) fn root_of(surfaces: &[Surface], index: usize) -> Option<usize> {
    let mut current = index;

    // Bounded walk, so a parent cycle cannot hang the compositor.
    for _ in 0..surfaces.len() {
        let surface = &surfaces[current];

        let parent = match (&surface.sub, &surface.popups.xdg) {
            (Some(sub), _) => &sub.parent,
            (None, Some(popup)) => &popup.parent,
            (None, None) => return Some(current),
        };

        // perf-ok: small bounded `surfaces`; linear scan beats building an index
        current = surfaces.iter().position(|other| other.obj == *parent)?;
    }

    None
}

/// Origin of surface `index`'s image in window coordinates; `None` when it shows nowhere.
///
/// Call only for surfaces whose `root_of` is `root`, so the parent walk terminates.
// perf-ok: one surface, a chain only for a hidden window; `Members::list` uses `position_in`.
pub(super) fn position(surfaces: &[Surface], index: usize, root: usize) -> Option<(i32, i32)> {
    position_in(surfaces, index, root, &mut None)
}

/// `position` for loops over many surfaces: the hidden-window parent walk shares `parents`,
/// built on first use.
fn position_in(
    surfaces: &[Surface],
    index: usize,
    root: usize,
    parents: &mut Option<SurfaceIndex>,
) -> Option<(i32, i32)> {
    let surface = &surfaces[index];

    if !surface.mapped || surface.image.w <= 0 || surface.image.h <= 0 {
        return None;
    }

    if index == root {
        return Some((0, 0));
    }

    let toplevel = &surfaces[root];

    if toplevel.rect.is_some() {
        surface.rect?;
        let origin = toplevel.buffer_rect();
        let image = surface.buffer_rect();

        return Some((image.x - origin.x, image.y - origin.y));
    }

    // Hidden window: subsurfaces keep their offsets; popups need an on-screen parent.
    let sub = surface.sub.as_ref()?;
    let parent = parents
        .get_or_insert_with(|| SurfaceIndex::build(surfaces))
        .parent(surface)?;
    let (x, y) = position_in(surfaces, parent, root, parents)?;
    let (dx, dy) = sub.offset();

    Some((x.saturating_add(dx), y.saturating_add(dy)))
}
