//! Whether a commit to a surface would change nothing its subsurfaces are waiting on.
use std::collections::HashMap;
use wayland_server::Resource;
use wayland_server::backend::ObjectId;
use wayland_server::protocol::wl_surface::WlSurface;
use wm_commit_model::subsurface::Subsurface;
use wm_state::{State, Surface};

/// Reads of the subsurface tree.
pub trait SettledState {
    fn synchronized(&self, obj: &WlSurface) -> bool;

    /// Whether a commit of `obj` (subsurface role `own`) applies no subsurface state:
    /// `obj` is neither synchronized to its parent nor holding a cached commit, and no
    /// descendant `commit_tree` would visit has a cached commit or a new position or
    /// stacking order waiting for this commit.
    fn subsurfaces_settled(&self, obj: &WlSurface, own: Option<&Subsurface>) -> bool;
}

impl SettledState for State {
    #[inline]
    fn synchronized(&self, obj: &WlSurface) -> bool {
        let mut current = obj;

        // perf-ok: one ancestor walk for one surface, per commit.
        while let Some(sub) = self
            .surfaces
            .iter()
            .find(|s| &s.obj == current)
            .and_then(|s| s.sub.as_ref())
        {
            if sub.sync {
                return true;
            }

            current = &sub.parent;
        }

        false
    }

    #[inline]
    fn subsurfaces_settled(&self, obj: &WlSurface, own: Option<&Subsurface>) -> bool {
        if own.is_some_and(|sub| sub.cached) || own.is_some() && self.synchronized(obj) {
            return false;
        }

        // Runs on every callback-only commit: `obj`'s own children come from one scan, and
        // the child map is built only when a synchronized descendant needs walking
        // (`Vec::new` holds no heap memory).
        let mut pending = Vec::new();

        for surface in self
            .surfaces
            .iter()
            .filter(|surface| surface.sub.as_ref().is_some_and(|sub| sub.parent == *obj))
        {
            if !child_settled(surface, false, &mut pending) {
                return false;
            }
        }

        if pending.is_empty() {
            return true;
        }

        let children = Children::build(&self.surfaces);

        while let Some(parent) = pending.pop() {
            for surface in children
                .of(parent)
                .iter()
                .map(|&index| &self.surfaces[index])
            {
                if !child_settled(surface, true, &mut pending) {
                    return false;
                }
            }
        }

        true
    }
}

/// Whether subsurface `surface` leaves its parent's commit settled; a synchronized one (or
/// any below a synchronized one, `inherited`) joins `pending` so its own children are checked.
fn child_settled<'a>(
    surface: &'a Surface,
    inherited: bool,
    pending: &mut Vec<&'a WlSurface>,
) -> bool {
    let Some(sub) = surface.sub.as_ref() else {
        return true;
    };

    if sub.next_offset.is_some() || sub.place_dirty {
        return false;
    }

    if inherited || sub.sync {
        if sub.cached {
            return false;
        }

        pending.push(&surface.obj);
    }

    true
}

/// Indices into `State::surfaces` of every subsurface, by parent: one pass over the surfaces
/// instead of one per tree level. Valid until the surfaces are reordered.
struct Children(HashMap<ObjectId, Vec<usize>>);

impl Children {
    #[inline]
    fn build(surfaces: &[Surface]) -> Self {
        let mut children = HashMap::<ObjectId, Vec<usize>>::new();

        for (index, surface) in surfaces.iter().enumerate() {
            if let Some(sub) = &surface.sub {
                children.entry(sub.parent.id()).or_default().push(index);
            }
        }

        Self(children)
    }

    #[inline]
    fn of(&self, parent: &WlSurface) -> &[usize] {
        self.0.get(&parent.id()).map_or(&[], Vec::as_slice)
    }
}
