//! Readiness of deferred surface commits, and applying those whose turn has come.

use crate::capture::WindowIntake as _;
use crate::commit::dmabuf::commit::{CopyState, swap_commit};
use crate::commit::dmabuf::fence::gate_passed;
use crate::commit::shm_copy::ShmCopyStateOps as _;
use crate::commit::syncobj::ShownAcquire;
use crate::commit::syncobj::SyncobjSurfaceOps as _;
use crate::state::State;
use crate::{
    commit::{
        apply::ApplyStateOps as _,
        cursor_surface::CursorSurfaceSurfaceOps as _,
        dmabuf::lease::{DmabufLeaseStateOps as _, recovery::DmabufLeaseRecoveryStateOps as _},
        subsurfaces::layout::SubsurfacesLayoutStateOps as _,
    },
    state::place::PlaceState as _,
};
use std::os::fd::AsFd;
use stilra_sys_dmabuf::dmabuf::sync_file_ready;
use wayland_server::Resource;
use wm_buffer::dmabuf::Image;
use wm_commit_model::readback::Readback;

/// `State` operations of this module.
pub(crate) trait DrainStateOps {
    fn ready_dma(&mut self);
}

impl DrainStateOps for State {
    fn ready_dma(&mut self) {
        self.sync.readback.drain();
        self.sync
            .release
            .reap_copies(&self.sync.poll, &mut self.sync.readback);
        self.shm.copies.collect(self.render.canvas());

        for surface in &mut self.surfaces {
            // A later fence may wake epoll before the head of the queue.
            for commit in &mut surface.dma.queue {
                if let Some(fd) = &commit.fence {
                    if commit
                        .fence_timeout
                        .as_ref()
                        .is_some_and(|timer| sync_file_ready(timer.as_fd()).unwrap_or(true))
                    {
                        // A never-signaling fence must not hold the surface back.
                        commit.fence = None;
                        commit.fence_timeout = None;
                        commit.acquire.dropped = true;
                        continue;
                    }

                    match sync_file_ready(fd.as_fd()) {
                        Ok(true) => {
                            stilra_trace::profile::instant!(
                                "buffer-ready",
                                [u64::from(surface.id), commit.profile_received_ns, 0, 0]
                            );
                            commit.fence = None;
                            commit.fence_timeout = None;
                        }
                        Ok(false) => {}
                        Err(_) => {
                            surface.obj.post_error(0u32, "invalid dma-buf fence");
                            surface.dma.queue.clear();
                            break;
                        }
                    }
                }
            }
        }

        loop {
            let mut progress = false;

            for index in 0..self.surfaces.len() {
                progress |= self.drain_commits(index);
            }

            // A surface visited earlier may now have every member at its head.
            if !progress || !self.sync.scheduler.queued {
                break;
            }
        }

        self.trace_shm_copies();
    }
}

trait DrainStateLocal {
    fn drain_commits(&mut self, index: usize) -> bool;

    fn apply_ready_tree(&mut self, tree: &std::rc::Rc<crate::commit::subsurfaces::Tree>) -> bool;

    fn apply_ready_tree_with(
        &mut self,
        tree: &std::rc::Rc<crate::commit::subsurfaces::Tree>,
        recover: impl FnMut(&mut Self, usize) -> bool,
    ) -> bool;

    fn prepare_tree(&mut self, tree: &std::rc::Rc<crate::commit::subsurfaces::Tree>) -> bool;

    fn prepare_commit(&mut self, index: usize) -> bool;

    fn apply_queued_commit(&mut self, index: usize);
}

impl DrainStateLocal for State {
    fn drain_commits(&mut self, index: usize) -> bool {
        if self.finish_lease_import(index, Self::capture_commit) {
            return false;
        }

        let mut progress = false;

        while self.prepare_commit(index) {
            let head = self.surfaces[index].dma.queue.front().unwrap();

            if let Some(tree) = head.tree.clone() {
                return self.apply_ready_tree(&tree) || progress;
            }

            self.apply_queued_commit(index);
            self.recover_dma(index);
            progress = true;
        }

        progress
    }

    fn apply_ready_tree(&mut self, tree: &std::rc::Rc<crate::commit::subsurfaces::Tree>) -> bool {
        self.apply_ready_tree_with(tree, Self::recover_dma)
    }

    fn apply_ready_tree_with(
        &mut self,
        tree: &std::rc::Rc<crate::commit::subsurfaces::Tree>,
        mut recover: impl FnMut(&mut Self, usize) -> bool,
    ) -> bool {
        if !self.prepare_tree(tree) {
            return false;
        }

        // perf-ok: tree members are the few surfaces of one subsurface tree; commits reorder `surfaces`.
        for member in tree.members() {
            if let Some(index) = self
                .surfaces
                .iter()
                .position(|surface| surface.obj == *member)
            {
                self.apply_queued_commit(index);
            }
        }

        self.apply_tree_layout(tree);

        // Recovery can import or resample the current attachment. Begin only
        // after every sibling and the tree's final layout have been applied.
        // perf-ok: tree members are the few surfaces of one subsurface tree; commits reorder `surfaces`.
        for member in tree.members() {
            if let Some(index) = self
                .surfaces
                .iter()
                .position(|surface| surface.obj == *member)
            {
                recover(self, index);
            }
        }

        true
    }

    fn prepare_tree(&mut self, tree: &std::rc::Rc<crate::commit::subsurfaces::Tree>) -> bool {
        // perf-ok: tree members are the few surfaces of one subsurface tree; commits reorder `surfaces`.
        for member in tree.members() {
            let Some(index) = self
                .surfaces
                .iter()
                .position(|surface| surface.obj == *member)
            else {
                continue;
            };

            if !self.surfaces[index]
                .dma
                .queue
                .front()
                .and_then(|head| head.tree.as_ref())
                .is_some_and(|head| std::rc::Rc::ptr_eq(tree, head))
                || !self.prepare_commit(index)
            {
                return false;
            }
        }

        true
    }

    fn prepare_commit(&mut self, index: usize) -> bool {
        let surface = &mut self.surfaces[index];
        let Some(head) = surface.dma.queue.front_mut() else {
            return false;
        };

        if head.fence.is_some()
            || head.shm_copy.as_ref().is_some_and(|copy| !copy.ready())
            || head
                .timing
                .deadline(&surface.frames.timing, surface.rect.is_some())
                .is_some()
            || surface.dma.restoring
        {
            return false;
        }

        if head.copy.ready() {
            return true;
        }

        if head.copy == CopyState::Start {
            head.copy = CopyState::Waiting;
            let image = head
                .buffer
                .as_set()
                .and_then(|buffer| buffer.data::<Image>())
                .expect("queued GPU image");
            surface.dma.active_copy = self.render.copier.start(
                image,
                surface.dma.spare.take(),
                &self.sync.poll,
                crate::commit::dmabuf::sampled::device(&self.render.gpu),
                !gate_passed() && !head.acquire.dropped,
            );
        }

        let mut retry = false;

        if let Some(copy) = &mut surface.dma.active_copy {
            match copy.ready(&self.sync.poll, &mut self.sync.readback) {
                Ok(false) => return false,
                Ok(true) => {
                    stilra_trace::profile::instant!(
                        "buffer-ready",
                        [u64::from(surface.id), head.profile_received_ns, 0, 0]
                    );
                }
                Err(error) => {
                    stilra_log::warn!("dmabuf", "queued readback failed: {error}");
                    retry = self.render.copier.copy_failed(copy);
                    surface.dma.active_copy = None;
                }
            }
        }

        head.copy = if retry {
            CopyState::ReadyRetry
        } else {
            CopyState::Ready
        };

        true
    }

    fn apply_queued_commit(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
        let mut commit = surface.dma.queue.pop_front().unwrap();
        let retry = (commit.copy == CopyState::ReadyRetry)
            .then(|| commit.buffer.as_set().cloned())
            .flatten();
        // A client can assign a subsurface role while the first copy is in
        // flight. Apply the original commit to its original state slots,
        // including the role-less snapshot and buffer release.
        let later_role = commit.roleless.then(|| surface.sub.take()).flatten();
        let gated = commit
            .buffer
            .as_set()
            .and_then(|buffer| buffer.data::<Image>())
            .is_some_and(|image| image.map.is_none())
            && gate_passed();
        swap_commit(&mut commit, surface);
        // Its acquire point signaled before it got here.
        surface.show_acquire(if commit.acquire.explicit {
            ShownAcquire::Signaled
        } else {
            ShownAcquire::Implicit
        });
        surface.dma.writes_dropped |= gated || commit.acquire.dropped;
        let mut pending_callbacks = surface.frames.callbacks.split_off(surface.frames.committed);
        surface.frames.callbacks.append(&mut commit.callbacks);
        let id = surface.id;
        let _apply = stilra_trace::profile::span!("queued-apply", [id.into(), 0, 0, 0]);

        if let Some(copy) = commit.shm_copy.take() {
            stilra_trace::profile::instant!(
                "buffer-ready",
                [u64::from(id), surface.trace.received_ns, 0, 0]
            );
            self.shm.applying = Some((id, copy));
        }

        self.apply_commit(index);

        if let Some((_, copy)) = self.shm.applying.take() {
            self.shm.copies.forget(&copy, self.render.canvas());
        }

        let surface = &mut self.surfaces[index];

        if surface.dma.active_copy.is_some() {
            surface.dma.spare = surface.dma.active_copy.take().and_then(Readback::recycle);
        }

        // State-only commits may still be queued. Keep this single permission
        // until they drain; a later attachment clears it in `apply_commit`.
        if retry
            .as_ref()
            .is_some_and(|buffer| surface.dma.current.as_ref() == Some(buffer))
        {
            surface.dma.request_recovery();
        }

        surface.frames.callbacks.append(&mut pending_callbacks);
        swap_commit(&mut commit, surface);

        if let Some(role) = later_role {
            surface.sub = Some(role);
            surface.inherit_roleless_pixels();
            self.position_children();
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
#[cfg(feature = "unit-tests")]
mod udmabuf_tests;
