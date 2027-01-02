//! A parent and its synchronized descendants share one commit boundary.

use crate::CommitHooks;
use crate::apply::apply_commit;
use std::cell::Cell;
use std::rc::Rc;
use wayland_server::{Resource, protocol::wl_surface::WlSurface};
use wm_commit_model::queue::Layout;
use wm_commit_model::queue::Tree;
use wm_commit_pixels::fast::FastStateOps as _;
use wm_focus::layout::SubsurfacesLayoutStateOps as _;
use wm_focus::place::PlaceState as _;
use wm_gpu_frame::direct::DirectState as _;
use wm_ops_base::diagnostics::mapping::MappingState as _;
use wm_render::subsurface_cache::SubsurfacesCacheStateOps as _;
use wm_state::State;
use wm_surface_proto::dmabuf_fence::DmabufFenceStateOps as _;

/// `State` operations of this module.
pub trait SubsurfacesStateOps {
    /// wl_surface.commit: a commit carrying only frame callbacks skips the apply path
    /// (`commit/fast.rs`); any other caches or applies the pending state.
    fn commit<H: CommitHooks>(&mut self, obj: &WlSurface);

    fn commit_now<H: CommitHooks>(
        &mut self,
        obj: &WlSurface,
        callbacks: Option<usize>,
        tree: Option<&Rc<Tree>>,
    ) -> bool;

    fn commit_tree<H: CommitHooks>(&mut self, root: &WlSurface, cached: bool);
}

impl SubsurfacesStateOps for State {
    fn commit<H: CommitHooks>(&mut self, obj: &WlSurface) {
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
                            .get_data::<wm_capture::policy::Origin>()
                            .and_then(|origin| origin.pid)
                    })
                    .map_or(0, u64::from),
                s.commit_generation,
                u64::from(s.output.unwrap_or(0)),
            ]
        );

        if let Some(span) = &commit {
            let cached = s.sub.as_ref().is_some_and(|sub| sub.cached);
            wm_ops_base::profile::surfaces::received(s, span.timestamp_ns(), cached);
        }

        // Main-thread CPU of the commit, apart from preemption (`commit-cpu`, arg1 ns).
        let cpu = commit
            .as_ref()
            .map(|_| stilra_sys::scheduling::thread_cpu_ns());
        let callbacks_only = self.callbacks_only(index);
        self.surfaces[index].staged.dirty = false;

        let apply = |state: &mut State| {
            if let Some(cached) = state.commit_staged(obj) {
                state.commit_tree::<H>(obj, cached);
            }
        };

        if !callbacks_only {
            apply(self);
        } else if wm_render::frame_callbacks::verify_fast_path() {
            self.verify_callbacks_only(obj, apply);
        } else {
            self.commit_callbacks(index);
        }

        if let Some(start) = cpu {
            let spent = stilra_sys::scheduling::thread_cpu_ns().saturating_sub(start);
            stilra_trace::profile::instant!("commit-cpu", [0, spent, 0, 0]);
        }
    }

    fn commit_now<H: CommitHooks>(
        &mut self,
        obj: &WlSurface,
        callbacks: Option<usize>,
        tree: Option<&Rc<Tree>>,
    ) -> bool {
        let Some(i) = self.surfaces.iter().position(|s| s.obj == *obj) else {
            return false;
        };

        self.log_first_commit(i);

        if self.defer_dma_with(i, callbacks, tree, State::retain_candidate) {
            return false;
        }

        apply_commit::<H>(self, i);

        true
    }

    fn commit_tree<H: CommitHooks>(&mut self, root: &WlSurface, cached: bool) {
        let has_direct_child = self
            .surfaces
            .iter()
            .any(|surface| surface.sub.as_ref().is_some_and(|sub| sub.parent == *root));

        if !has_direct_child {
            self.commit_alone::<H>(root, cached);
            return;
        }

        let mut tree = self.take_tree(root);

        if tree.members.is_empty() && tree.layout.is_empty() {
            self.commit_alone::<H>(root, cached);
            return;
        }

        let root_commits = !cached
            || self
                .surface_mut(root)
                .is_some_and(|surface| surface.sub.as_ref().is_some_and(|sub| sub.cached));

        if root_commits {
            tree.members.insert(0, (root.clone(), Cell::new(false)));
        }

        let tree = Rc::new(tree);

        if tree.members.is_empty() {
            self.apply_tree_layout(&tree);
            return;
        }

        for member in tree.members() {
            if member == root && !cached {
                self.commit_now::<H>(member, None, Some(&tree));
            } else {
                self.apply_cache(member, |state, callbacks| {
                    state.commit_now::<H>(member, Some(callbacks), Some(&tree))
                });
            }
        }

        if Rc::strong_count(&tree) == 1 {
            self.apply_tree_layout(&tree);
        }
    }
}

trait SubsurfacesStateLocal {
    /// Commits `root` without other members of its tree.
    fn commit_alone<H: CommitHooks>(&mut self, root: &WlSurface, cached: bool);

    /// The descendants of `root` whose cached commits apply with it, and the subsurface
    /// positions and ranks that become current; takes the latter from the surfaces.
    fn take_tree(&mut self, root: &WlSurface) -> Tree;
}

impl SubsurfacesStateLocal for State {
    fn commit_alone<H: CommitHooks>(&mut self, root: &WlSurface, cached: bool) {
        if cached {
            self.apply_cache(root, |state, callbacks| {
                state.commit_now::<H>(root, Some(callbacks), None)
            });
        } else {
            self.commit_now::<H>(root, None, None);
        }

        self.position_children();
    }

    fn take_tree(&mut self, root: &WlSurface) -> Tree {
        let mut pending = std::mem::take(&mut self.scratch.children);
        pending.push((root.clone(), false));
        let mut members = Vec::new();
        let mut layout = Vec::new();
        let mut children = std::mem::take(&mut self.scratch.arrange.children);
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

                if sub.next_offset.is_some() || sub.place_dirty {
                    layout.push(Layout {
                        child: surface.obj.clone(),
                        offset: sub.next_offset.take(),
                        parent: parent.id(),
                        role: sub.role.id(),
                        // A later commit can arrive before this tree reaches the screen.
                        rank: if std::mem::take(&mut sub.place_dirty) {
                            sub.place
                        } else {
                            None
                        },
                    });
                }

                if sync {
                    if sub.cached {
                        members.push((surface.obj.clone(), Cell::new(false)));
                    }

                    pending.push((surface.obj.clone(), true));
                }
            }
        }

        self.scratch.arrange.children = children;
        self.scratch.children = pending;

        Tree { members, layout }
    }
}
