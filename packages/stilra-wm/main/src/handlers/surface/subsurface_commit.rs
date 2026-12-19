//! A parent and its synchronized descendants share one commit boundary.

use crate::handlers::{Resource, State, wl_surface::WlSurface};
use crate::state::Surface;
use std::{collections::HashMap, rc::Rc};
use wayland_server::backend::ObjectId;
use wm_core::layout::Rect;

impl super::subcompositor::Subsurface {
    pub(crate) fn placed(
        &self,
        parent: Rect,
        scale: crate::scale::Scale,
        size: (i32, i32),
    ) -> Rect {
        let (x, y) = self.offset();
        Rect::new(
            parent.x.saturating_add(scale.to_physical(x)),
            parent.y.saturating_add(scale.to_physical(y)),
            size.0,
            size.1,
        )
    }
}

/// Indices into `State::surfaces` of every subsurface, by parent: one pass over the surfaces
/// instead of one per tree level. Valid until the surfaces are reordered.
struct Children(HashMap<ObjectId, Vec<usize>>);

impl Children {
    fn build(surfaces: &[Surface]) -> Self {
        let mut children = HashMap::<ObjectId, Vec<usize>>::new();

        for (index, surface) in surfaces.iter().enumerate() {
            if let Some(sub) = &surface.sub {
                children.entry(sub.parent.id()).or_default().push(index);
            }
        }

        Self(children)
    }

    fn of(&self, parent: &WlSurface) -> &[usize] {
        self.0.get(&parent.id()).map_or(&[], Vec::as_slice)
    }
}

struct Layout {
    child: WlSurface,
    offset: Option<(i32, i32)>,
    place: Option<(WlSurface, bool, u64)>,
}

pub(crate) struct Tree {
    pub(super) members: Vec<WlSurface>,
    layout: Vec<Layout>,
}

impl State {
    /// wl_surface.commit: a commit carrying only frame callbacks skips the apply path
    /// (`state/commit_fast.rs`); any other caches or applies the pending state.
    pub fn commit(&mut self, obj: &WlSurface) {
        let Some(index) = self.surfaces.iter().position(|s| s.obj == *obj) else {
            return;
        };

        let s = &mut self.surfaces[index];
        let commit = stilra_trace::profile::span!(
            "client-commit",
            [
                u64::from(s.id),
                s.obj
                    .client()
                    .and_then(|client| {
                        client
                            .get_data::<crate::capture::policy::Origin>()
                            .and_then(|origin| origin.pid)
                    })
                    .map_or(0, u64::from),
                s.commit_generation,
                u64::from(s.output.unwrap_or(0)),
            ]
        );

        if let Some(span) = &commit {
            let cached = s.sub.as_ref().is_some_and(|sub| sub.cached);
            crate::profile::surfaces::received(s, span.timestamp_ns(), cached);
        }

        // Main-thread CPU of the commit, apart from preemption (`commit-cpu`, arg1 ns).
        let cpu = commit
            .as_ref()
            .map(|_| stilra_sys::scheduling::thread_cpu_ns());
        let callbacks_only = self.callbacks_only(index);
        self.surfaces[index].pending_dirty = false;

        if !callbacks_only {
            self.commit_staged(obj);
        } else if crate::state::commit_fast::verify() {
            self.verify_callbacks_only(obj, |state| state.commit_staged(obj));
        } else {
            self.commit_callbacks(index);
        }

        if let Some(start) = cpu {
            let spent = stilra_sys::scheduling::thread_cpu_ns().saturating_sub(start);
            stilra_trace::profile::instant!("commit-cpu", [0, spent, 0, 0]);
        }
    }

    pub(crate) fn commit_now(
        &mut self,
        obj: &WlSurface,
        callbacks: Option<usize>,
        tree: Option<&Rc<Tree>>,
    ) -> bool {
        let Some(i) = self.surfaces.iter().position(|s| s.obj == *obj) else {
            return false;
        };

        self.log_first_commit(i);

        if self.defer_dma(i, callbacks, tree) {
            return false;
        }

        self.apply_commit(i);

        true
    }

    pub(super) fn commit_tree(&mut self, root: &WlSurface, cached: bool) {
        let has_direct_child = self
            .surfaces
            .iter()
            .any(|surface| surface.sub.as_ref().is_some_and(|sub| sub.parent == *root));

        if !has_direct_child {
            if cached {
                self.apply_cache(root, None);
            } else {
                self.commit_now(root, None, None);
            }

            self.position_children();
            return;
        }

        let mut pending = std::mem::take(&mut self.child_queue);
        pending.push((root.clone(), false));
        let mut members = Vec::new();
        let mut layout = Vec::new();
        let mut children = std::mem::take(&mut self.arrange_scratch.children);
        for indices in children.values_mut() {
            indices.clear();
        }
        for (index, surface) in self.surfaces.iter().enumerate() {
            if let Some(sub) = &surface.sub {
                children.entry(sub.parent.id()).or_default().push(index);
            }
        }

        while let Some((parent, inherited)) = pending.pop() {
            let indices = children.get(&parent.id()).map_or(&[][..], Vec::as_slice);
            for &index in indices {
                let surface = &mut self.surfaces[index];
                let Some(sub) = surface.sub.as_mut() else {
                    continue;
                };

                let sync = inherited || sub.sync;

                if sub.next_offset.is_some() || sub.place.is_some() {
                    layout.push(Layout {
                        child: surface.obj.clone(),
                        offset: sub.next_offset.take(),
                        place: sub.place.take(),
                    });
                }

                if sync {
                    if sub.cached {
                        members.push(surface.obj.clone());
                    }

                    pending.push((surface.obj.clone(), true));
                }
            }
        }

        self.arrange_scratch.children = children;
        self.child_queue = pending;

        if members.is_empty() && layout.is_empty() {
            if cached {
                self.apply_cache(root, None);
            } else {
                self.commit_now(root, None, None);
            }

            self.position_children();
            return;
        }

        let root_commits = !cached
            || self
                .surface_mut(root)
                .is_some_and(|surface| surface.sub.as_ref().is_some_and(|sub| sub.cached));

        if root_commits {
            members.insert(0, root.clone());
        }

        let tree = Rc::new(Tree { members, layout });

        if tree.members.is_empty() {
            self.apply_tree_layout(&tree);
            return;
        }

        for member in &tree.members {
            if member == root && !cached {
                self.commit_now(member, None, Some(&tree));
            } else {
                self.apply_cache(member, Some(&tree));
            }
        }

        if Rc::strong_count(&tree) == 1 {
            self.apply_tree_layout(&tree);
        }
    }

    /// Whether a commit of `obj` (subsurface role `own`) applies no subsurface state:
    /// `obj` is neither synchronized to its parent nor holding a cached commit, and no
    /// descendant `commit_tree` would visit has a cached commit or a new position or
    /// stacking order waiting for this commit.
    pub(crate) fn subsurfaces_settled(
        &self,
        obj: &WlSurface,
        own: Option<&super::subcompositor::Subsurface>,
    ) -> bool {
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

    pub(super) fn apply_tree_layout(&mut self, tree: &Tree) {
        let mut placements: Vec<(&WlSurface, &WlSurface, bool, u64)> = Vec::new();

        for layout in &tree.layout {
            if let Some(offset) = layout.offset
                && let Some(sub) = self
                    .surfaces
                    .iter_mut()
                    .find(|surface| surface.obj == layout.child)
                    .and_then(|surface| surface.sub.as_mut())
            {
                sub.offset = offset;
            }

            if let Some((other, above, seq)) = &layout.place {
                placements.push((&layout.child, other, *above, *seq));
            }
        }

        placements.sort_by_key(|&(_, _, _, seq)| seq);

        // perf-ok: a place request reorders `surfaces`, so an index would go stale each time.
        for (child, other, above, _) in placements {
            let Some(index) = self
                .surfaces
                .iter()
                .position(|surface| surface.obj == *child)
            else {
                continue;
            };
            let Some(parent) = self.surfaces[index]
                .sub
                .as_ref()
                .map(|sub| sub.parent.clone())
            else {
                continue;
            };
            if !super::subcompositor::is_valid_sibling(&self.surfaces, &parent, other) {
                continue;
            }

            if let Some(sibling) = self
                .surfaces
                .iter()
                .position(|surface| surface.obj == *other)
                && index != sibling
            {
                let target = sibling + usize::from(above) - usize::from(index < sibling);
                let surface = self.surfaces.remove(index);

                if let Some(rect) = surface.rect {
                    self.dirty.add(rect);
                }

                self.surfaces.insert(target, surface);
            }
        }

        self.position_children();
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

    if sub.next_offset.is_some() || sub.place.is_some() {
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
