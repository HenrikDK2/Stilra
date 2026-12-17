use crate::handlers::*;
use crate::{render::Damage, state::Surface};
use std::collections::HashMap;
use wl_surface::WlSurface;

/// Deepest subsurface chain a client may build; every commit walks the tree.
pub(crate) const MAX_SUBSURFACE_DEPTH: usize = 64;
#[cfg(feature = "unit-tests")]
mod caching;

pub struct Subsurface {
    pub role: wl_subsurface::WlSubsurface,
    pub parent: WlSurface,
    pub(crate) sync: bool,
    pub(super) offset: (i32, i32),
    pub(super) next_offset: Option<(i32, i32)>,
    pub(super) place: Option<(WlSurface, bool)>,
    pub(super) cached: bool,
    scale: crate::scale::surface::Geometry,
    opaque: Option<crate::effects::Region>,
    input_region: crate::state::InputRegionUpdate,
    pub(super) buffer: staged::Update<wl_buffer::WlBuffer>,
    lease: Option<crate::render::direct::DirectPresent>,
    damage: Damage,
    callbacks: usize,
}

impl Subsurface {
    /// Position relative to the parent surface, as last applied by a parent commit.
    pub(crate) fn offset(&self) -> (i32, i32) {
        self.offset
    }

    /// The buffer the cached commit attaches (a commit moves it here before it applies).
    pub(crate) fn cached_buffer(&self) -> Option<&wl_buffer::WlBuffer> {
        self.buffer.as_set()
    }

    /// Whether a cached commit waiting for the parent attaches `buffer`.
    pub(crate) fn caches(&self, buffer: &wl_buffer::WlBuffer) -> bool {
        self.buffer.as_set() == Some(buffer)
    }

    fn replace_buffer(&mut self, next: staged::Update<wl_buffer::WlBuffer>) {
        if next.is_preserved() || self.buffer == next {
            return;
        }

        self.lease = next
            .as_set()
            .and_then(crate::render::direct::DirectPresent::from_resource);
        if let staged::Update::Set(old) = std::mem::replace(&mut self.buffer, next)
            && old.data::<linux_dmabuf::Image>().is_some()
            && old.is_alive()
        {
            old.release();
        }
    }
}

global!(wl_subcompositor::WlSubcompositor);
requests!(
    wl_subcompositor::WlSubcompositor,
    (),
    |s, obj, req, _ud, init| {
        if let wl_subcompositor::Request::GetSubsurface {
            id,
            surface,
            parent,
        } = req
        {
            // Request-created objects use Resource::post_error on the sender.
            // DataInit::post_error only handles global binds.
            let role = init.init(id, surface.clone());
            let mut ancestor = Some(&parent);
            let mut depth = 0;

            while let Some(p) = ancestor {
                if p == &surface {
                    obj.post_error(wl_subcompositor::Error::BadParent, "cyclic subsurface");
                    return;
                }

                depth += 1;

                if depth > MAX_SUBSURFACE_DEPTH {
                    obj.post_error(
                        wl_subcompositor::Error::BadParent,
                        "subsurface chain too deep",
                    );
                    return;
                }

                // perf-ok: ancestors of one new subsurface, bounded by MAX_SUBSURFACE_DEPTH.
                ancestor = s
                    .surfaces
                    .iter()
                    .find(|w| &w.obj == p)
                    .and_then(|w| w.sub.as_ref())
                    .map(|r| &r.parent);
            }

            if s.surface_mut(&surface)
                .is_some_and(|surface| surface.has_role())
            {
                obj.post_error(
                    wl_subcompositor::Error::BadSurface,
                    "surface already has a role",
                );
                return;
            }

            let damage = Damage::new(s.w, s.h);

            if let Some(index) = s.surfaces.iter().position(|w| w.obj == surface) {
                // New subsurfaces start above their parent and siblings, even
                // when the client created the child wl_surface first.
                let mut w = s.surfaces.remove(index);
                w.inherit_roleless_pixels();
                w.sub = Some(Box::new(Subsurface {
                    role,
                    parent,
                    sync: true,
                    offset: (0, 0),
                    next_offset: None,
                    place: None,
                    cached: false,
                    scale: Default::default(),
                    opaque: None,
                    input_region: Default::default(),
                    buffer: Default::default(),
                    lease: None,
                    damage,
                    callbacks: 0,
                }));
                s.surfaces.push(w);
            }
        }
    }
);
requests!(
    wl_subsurface::WlSubsurface,
    WlSurface,
    |s, _obj, req, surface, _init| {
        let Some(sub) = s.surface_mut(surface).and_then(|w| w.sub.as_mut()) else {
            return;
        };

        match req {
            wl_subsurface::Request::SetPosition { x, y } => sub.next_offset = Some((x, y)),
            wl_subsurface::Request::SetSync => sub.sync = true,
            wl_subsurface::Request::SetDesync => {
                sub.sync = false;

                if !s.synchronized(surface) {
                    s.commit_tree(surface, true);
                }
            }
            wl_subsurface::Request::PlaceAbove { sibling } => sub.place = Some((sibling, true)),
            wl_subsurface::Request::PlaceBelow { sibling } => sub.place = Some((sibling, false)),
            _ => {}
        }
    }
);
impl State {
    pub(super) fn synchronized(&self, obj: &WlSurface) -> bool {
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

    /// Caches or applies the pending state of `obj`.
    pub(super) fn commit_staged(&mut self, obj: &WlSurface) {
        let Some(s) = self.surfaces.iter_mut().find(|s| s.obj == *obj) else {
            return;
        };

        if !s.commit_sync(&mut self.dma_release.syncobj) {
            return;
        }

        if s.representation.is_some() && !s.validate_representation(s.next_buffer_is_rgb()) {
            return;
        }

        s.commit_viewport_damage();

        if let Some(sub) = s.sub.as_mut() {
            sub.replace_buffer(std::mem::take(&mut s.pending));

            for r in s.damage.iter() {
                sub.damage.add(r)
            }

            s.damage.clear();

            if s.pending_opaque.is_some() {
                sub.opaque = s.pending_opaque.take();
            }

            sub.input_region.cache(&mut s.pending_input_region);

            super::color_management::cache(&mut s.color);

            if let Some(r) = &mut s.representation {
                r.cache();
            }

            if let Some(hint) = s.tearing.pending.take() {
                s.tearing.cached = Some(hint);
            }

            if let Some(region) = s.blur.pending.take() {
                s.blur.cached = Some(region);
            }

            if let Some(factor) = s.alpha_modifier.pending.take() {
                s.alpha_modifier.cached = Some(factor);
            }

            if let Some(kind) = s.content_type.pending.take() {
                s.content_type.cached = Some(kind);
            }

            sub.cached = true;
            sub.scale = s.scaling.pending;
            sub.callbacks = s.callbacks.len() - s.committed_callbacks;
            let timing = std::mem::take(&mut s.timing.pending);
            s.timing.cached.set |= timing.set;
            s.timing.cached.wait |= timing.wait;
            s.timing.cached.at = s.timing.cached.at.max(timing.at);
            s.cache_feedback(&mut self.trace);

            if self.synchronized(obj) {
                if let Some(surface) = self.surface_mut(obj) {
                    surface.timing.cached.wait = false;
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

    pub(super) fn apply_cache(
        &mut self,
        obj: &WlSurface,
        tree: Option<&std::rc::Rc<super::subsurface_commit::Tree>>,
    ) {
        let Some(s) = self.surface_mut(obj) else {
            return;
        };

        let Some(sub) = s.sub.as_mut() else { return };

        if !std::mem::take(&mut sub.cached) {
            return;
        }

        let callbacks = s.committed_callbacks + std::mem::take(&mut sub.callbacks);
        std::mem::swap(&mut s.pending_opaque, &mut sub.opaque);
        std::mem::swap(&mut s.pending_input_region, &mut sub.input_region);
        std::mem::swap(&mut s.pending, &mut sub.buffer);
        std::mem::swap(&mut s.damage, &mut sub.damage);
        std::mem::swap(&mut s.scaling.pending, &mut sub.scale);
        let lease = sub.lease.take();
        let applied = self.commit_now(obj, Some(callbacks), tree);
        drop(lease);

        if let Some(s) = self.surface_mut(obj)
            && let Some(sub) = s.sub.as_mut()
        {
            if applied {
                s.committed_callbacks = callbacks;
            }

            std::mem::swap(&mut s.pending_opaque, &mut sub.opaque);
            std::mem::swap(&mut s.pending_input_region, &mut sub.input_region);
            std::mem::swap(&mut s.pending, &mut sub.buffer);
            std::mem::swap(&mut s.damage, &mut sub.damage);
            std::mem::swap(&mut s.scaling.pending, &mut sub.scale);
        }
    }

    pub fn position_children(&mut self) {
        if self.surfaces.iter().all(|s| s.sub.is_none()) {
            return;
        }

        // Surfaces are not reordered below, so one index serves every pass.
        let index: HashMap<_, _> = self
            .surfaces
            .iter()
            .enumerate()
            .map(|(i, s)| (s.obj.id(), i))
            .collect();

        // Each pass settles one more level of the tree.
        for _ in 0..=MAX_SUBSURFACE_DEPTH {
            let mut changed = false;

            for i in 0..self.surfaces.len() {
                let Some(s) = self.surfaces.get(i) else {
                    continue;
                };

                let Some(sub) = &s.sub else { continue };
                let parent = index
                    .get(&sub.parent.id())
                    .and_then(|&parent| self.surfaces.get(parent));
                let stack = parent.map_or(0, |parent| parent.stack);
                let rect = parent
                    .and_then(|p| p.rect.map(|_| (p.buffer_rect(), p.scale)))
                    .filter(|_| s.mapped)
                    .map(|(p, scale)| sub.placed(p, scale, (s.image_w, s.image_h)));
                if s.rect != rect || s.stack != stack {
                    if let Some(r) = s.rect {
                        self.dirty.add(r)
                    }

                    if let Some(r) = rect {
                        self.dirty.add(r)
                    }

                    if let Some(s) = self.surfaces.get_mut(i) {
                        s.rect = rect;
                        s.stack = stack;
                    }

                    changed = true;
                }
            }

            if !changed {
                break;
            }
        }
    }
}

impl Surface {
    pub fn dead_sub(&self) -> bool {
        self.sub
            .as_ref()
            .is_some_and(|s| !s.role.is_alive() || !s.parent.is_alive())
    }
}
