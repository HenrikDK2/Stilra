//! State a synchronized subsurface commits, kept until its parent commits.
use super::Resource;
use super::State;
use super::Surface;
use super::Tree;
use super::WlSurface;
use crate::commit::representation::RepresentationSurfaceOps as _;
use crate::commit::subsurfaces::SubsurfacesStateOps as _;
use crate::commit::syncobj::SyncobjSurfaceOps as _;
use crate::commit::viewport::ViewportSurfaceOps as _;
use crate::render::presentation::PresentationSurface as _;
use crate::state::access::AccessState as _;
use std::rc::Rc;
use wayland_server::protocol::wl_buffer;

/// `State` operations of this module.
pub(crate) trait SubsurfacesCacheStateOps {
    fn synchronized(&self, obj: &WlSurface) -> bool;

    /// Caches or applies the pending state of `obj`.
    fn commit_staged(&mut self, obj: &WlSurface);

    fn apply_cache(&mut self, obj: &WlSurface, tree: Option<&Rc<Tree>>);
}

impl SubsurfacesCacheStateOps for State {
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

    fn commit_staged(&mut self, obj: &WlSurface) {
        let Some(s) = self.surfaces.iter_mut().find(|s| s.obj == *obj) else {
            return;
        };

        if !s.commit_sync(&mut self.sync.release.syncobj) {
            return;
        }

        if s.hints.representation.is_some() && !s.validate_representation(s.next_buffer_is_rgb()) {
            return;
        }

        s.commit_viewport_damage();

        if let Some(sub) = s.sub.as_mut() {
            sub.replace_buffer(std::mem::take(&mut s.staged.buffer));

            for r in s.damage.iter() {
                sub.damage.add(r)
            }

            s.damage.clear();

            if s.regions.pending_opaque.is_some() {
                sub.opaque = s.regions.pending_opaque.take();
            }

            sub.input_region.cache(&mut s.regions.pending_input);

            crate::commit::color::cache(&mut s.hints.color);

            if let Some(r) = &mut s.hints.representation {
                r.cache();
            }

            if let Some(hint) = s.hints.tearing.pending.take() {
                s.hints.tearing.cached = Some(hint);
            }

            if let Some(region) = s.material.blur.pending.take() {
                s.material.blur.cached = Some(region);
            }

            if let Some(factor) = s.hints.alpha_modifier.pending.take() {
                s.hints.alpha_modifier.cached = Some(factor);
            }

            if let Some(kind) = s.hints.content_type.pending.take() {
                s.hints.content_type.cached = Some(kind);
            }

            sub.cached = true;
            sub.scale = s.scaling.pending;
            sub.callbacks = s.frames.callbacks.len() - s.frames.committed;
            let timing = std::mem::take(&mut s.frames.timing.pending);
            s.frames.timing.cached.set |= timing.set;
            s.frames.timing.cached.wait |= timing.wait;
            s.frames.timing.cached.at = s.frames.timing.cached.at.max(timing.at);
            s.cache_feedback(&mut self.trace);

            if self.synchronized(obj) {
                if let Some(surface) = self.surface_mut(obj) {
                    surface.frames.timing.cached.wait = false;
                    crate::profile::surfaces::cached(surface);
                    crate::profile::surfaces::committed(surface, true);
                }

                return;
            }
        }

        let cached = self
            .surface_mut(obj)
            .inspect(|surface| crate::profile::surfaces::committed(surface, false))
            .is_some_and(|surface| surface.sub.is_some());
        self.commit_tree(obj, cached);
    }

    fn apply_cache(&mut self, obj: &WlSurface, tree: Option<&Rc<Tree>>) {
        let Some(s) = self.surface_mut(obj) else {
            return;
        };

        let Some(sub) = s.sub.as_mut() else { return };

        if !std::mem::take(&mut sub.cached) {
            return;
        }

        let callbacks = s.frames.committed + std::mem::take(&mut sub.callbacks);
        std::mem::swap(&mut s.regions.pending_opaque, &mut sub.opaque);
        std::mem::swap(&mut s.regions.pending_input, &mut sub.input_region);
        std::mem::swap(&mut s.staged.buffer, &mut sub.buffer);
        std::mem::swap(&mut s.damage, &mut sub.damage);
        std::mem::swap(&mut s.scaling.pending, &mut sub.scale);
        let lease = sub.lease.take();
        let applied = self.commit_now(obj, Some(callbacks), tree);
        drop(lease);

        if let Some(s) = self.surface_mut(obj)
            && let Some(sub) = s.sub.as_mut()
        {
            if applied {
                s.frames.committed = callbacks;
            }

            std::mem::swap(&mut s.regions.pending_opaque, &mut sub.opaque);
            std::mem::swap(&mut s.regions.pending_input, &mut sub.input_region);
            std::mem::swap(&mut s.staged.buffer, &mut sub.buffer);
            std::mem::swap(&mut s.damage, &mut sub.damage);
            std::mem::swap(&mut s.scaling.pending, &mut sub.scale);
        }
    }
}

/// `Surface` operations of this module.
pub trait SubsurfacesCacheSurfaceOps {
    /// Drop only state cached by the old synchronized role. Pending surface
    /// updates belong to the next commit. SHM leases release on drop.
    fn detach_subsurface(&mut self) -> Option<wl_buffer::WlBuffer>;

    fn dead_sub(&self) -> bool;
}

impl SubsurfacesCacheSurfaceOps for Surface {
    fn detach_subsurface(&mut self) -> Option<wl_buffer::WlBuffer> {
        let sub = self.sub.take()?;
        self.frames.timing.cached = Default::default();
        self.hints.tearing.cached = None;
        self.material.blur.cached = None;
        self.hints.alpha_modifier.cached = None;
        self.hints.content_type.cached = None;
        if let Some(color) = &mut self.hints.color {
            color.cached = Default::default();
        }
        if let Some(sync) = &mut self.sync {
            sync.cached = Default::default();
        }
        sub.buffer
            .into_set()
            .filter(|b| b.data::<wm_buffer::dmabuf::Image>().is_some())
    }

    #[inline]
    fn dead_sub(&self) -> bool {
        self.sub
            .as_ref()
            .is_some_and(|s| !s.role.is_alive() || !s.parent.is_alive())
    }
}
