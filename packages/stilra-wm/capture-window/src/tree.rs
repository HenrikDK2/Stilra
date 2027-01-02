//! A captured toplevel's surface tree: membership and placement in window coordinates.
//!
//! Window coordinates put the toplevel's own buffer at the origin. Subsurfaces and
//! popups land where they appear on screen relative to it; hidden windows place
//! subsurfaces at their offsets and leave popups out.

use std::hash::{DefaultHasher, Hash, Hasher};
use wm_core_api::layout::Rect;
pub use wm_state::root_of;
use wm_state::{Surface, SurfaceIndex};

/// Most surfaces composited per window: the toplevel, its subsurfaces and popups.
pub const MAX_MEMBERS: usize = 32;

/// One tree surface and where its image lies in window coordinates.
#[derive(Clone, Copy, Default)]
pub struct Member {
    pub index: usize,
    pub image: Rect,
}

/// Tree surfaces in stacking order, bottom first. Fixed capacity, so listing never allocates.
pub struct Members {
    entries: [Member; MAX_MEMBERS],
    len: usize,
}

/// A kept parent index, rebuilt on the first child surface a walk meets.
pub struct Parents<'a> {
    index: &'a mut SurfaceIndex,
    built: bool,
}

impl<'a> Parents<'a> {
    #[inline]
    pub fn new(index: &'a mut SurfaceIndex) -> Self {
        Self {
            index,
            built: false,
        }
    }

    #[inline]
    fn built(&mut self, surfaces: &[Surface]) -> &SurfaceIndex {
        if !self.built {
            self.index.rebuild(surfaces);
            self.built = true;
        }

        self.index
    }
}

impl Members {
    /// Every placed surface of the tree rooted at `root`, in `State.surfaces` order.
    pub fn list(surfaces: &[Surface], root: usize, index: &mut SurfaceIndex) -> Self {
        let mut members = Self {
            entries: [Member::default(); MAX_MEMBERS],
            len: 0,
        };

        let mut parents = Parents::new(index);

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

    pub fn as_slice(&self) -> &[Member] {
        &self.entries[..self.len]
    }

    /// Fingerprint of placement, size and blending; a change repaints the whole window.
    pub fn layout(&self, surfaces: &[Surface]) -> u64 {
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
pub fn root_in(surfaces: &[Surface], index: usize, parents: &mut Parents<'_>) -> Option<usize> {
    let surface = &surfaces[index];

    if surface.sub.is_none() && surface.popups.xdg.is_none() {
        return Some(index);
    }

    parents.built(surfaces).tracked_root(surfaces, index)
}

/// Origin of surface `index`'s image in window coordinates; `None` when it shows nowhere.
///
/// Call only for surfaces whose `root_of` is `root`, so the parent walk terminates.
// perf-ok: one surface, a chain only for a hidden window; `Members::list` uses `position_in`.
pub fn position(surfaces: &[Surface], index: usize, root: usize) -> Option<(i32, i32)> {
    let mut held = SurfaceIndex::default();

    position_in(surfaces, index, root, &mut Parents::new(&mut held))
}

/// `position` for loops over many surfaces: the hidden-window parent walk shares `parents`,
/// built on first use.
fn position_in(
    surfaces: &[Surface],
    index: usize,
    root: usize,
    parents: &mut Parents<'_>,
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
    let parent = parents.built(surfaces).parent(surface)?;
    let (x, y) = position_in(surfaces, parent, root, parents)?;
    let (dx, dy) = sub.offset();

    Some((x.saturating_add(dx), y.saturating_add(dy)))
}

pub fn find(surfaces: &[Surface], (surface, generation): (u32, u64)) -> Option<usize> {
    surfaces
        .iter()
        .position(|s| s.id == surface && s.map_generation == generation && s.mapped)
}

pub fn buffer_bounds(surface: &Surface) -> Rect {
    Rect::new(0, 0, surface.image.w.max(1), surface.image.h.max(1))
}
