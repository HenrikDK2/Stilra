//! A parent and its synchronized descendants share one commit boundary.

use crate::handlers::{State, wl_surface::WlSurface};
use std::rc::Rc;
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

struct Layout {
    child: WlSurface,
    offset: Option<(i32, i32)>,
    place: Option<(WlSurface, bool)>,
}

pub(crate) struct Tree {
    pub(super) members: Vec<WlSurface>,
    layout: Vec<Layout>,
}

impl State {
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
        let mut pending = std::mem::take(&mut self.child_queue);
        pending.push((root.clone(), false));
        let mut members = Vec::new();
        let mut layout = Vec::new();

        while let Some((parent, inherited)) = pending.pop() {
            for surface in &mut self.surfaces {
                let Some(sub) = surface.sub.as_mut().filter(|sub| sub.parent == parent) else {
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
    }

    pub(super) fn apply_tree_layout(&mut self, tree: &Tree) {
        for layout in &tree.layout {
            let Some(index) = self
                .surfaces
                .iter()
                .position(|surface| surface.obj == layout.child)
            else {
                continue;
            };
            let surface = &mut self.surfaces[index];
            let Some(sub) = &mut surface.sub else {
                continue;
            };

            if let Some(offset) = layout.offset {
                sub.offset = offset;
            }

            if let Some((other, above)) = &layout.place
                && let Some(sibling) = self
                    .surfaces
                    .iter()
                    .position(|surface| surface.obj == *other)
                && index != sibling
            {
                let target = sibling + usize::from(*above) - usize::from(index < sibling);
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
