use crate::handlers::*;
use crate::render::Damage;
use crate::state::{NestingError, Surface, check_nesting};
use wl_surface::WlSurface;
use wm_buffer::staged;

#[cfg(feature = "unit-tests")]
mod caching;
#[cfg(feature = "unit-tests")]
mod depth_tests;
mod place;
#[cfg(feature = "unit-tests")]
mod place_tests;

pub struct Subsurface {
    pub role: wl_subsurface::WlSubsurface,
    pub parent: WlSurface,
    pub(crate) sync: bool,
    pub(super) offset: (i32, i32),
    pub(super) next_offset: Option<(i32, i32)>,
    /// Pending sibling rank relative to the parent (zero), bounded by sibling count.
    pub(super) place: Option<isize>,
    pub(super) place_dirty: bool,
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
            && old.data::<wm_buffer::dmabuf::Image>().is_some()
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

            let nesting = check_nesting(
                &s.surfaces,
                &surface,
                &parent,
                |w| &w.obj,
                |w| w.sub.as_ref().map(|sub| &sub.parent),
            );

            match nesting {
                Ok(()) => {}
                Err(NestingError::Cycle) => {
                    obj.post_error(wl_subcompositor::Error::BadParent, "cyclic subsurface");
                    return;
                }
                Err(NestingError::TooDeep) => {
                    obj.post_error(
                        wl_subcompositor::Error::BadParent,
                        "subsurface chain too deep",
                    );
                    return;
                }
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
                    place_dirty: false,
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
    |s, obj, req, surface, _init| {
        let Some(parent) = s
            .surfaces
            .iter()
            .find(|w| w.obj == *surface)
            .and_then(|w| w.sub.as_ref())
            .filter(|sub| sub.role == *obj)
            .map(|sub| sub.parent.clone())
        else {
            return;
        };

        match req {
            wl_subsurface::Request::Destroy => s.destroy_subsurface(surface),
            wl_subsurface::Request::SetPosition { x, y } => {
                if let Some(sub) = s.surface_mut(surface).and_then(|w| w.sub.as_mut()) {
                    sub.next_offset = Some((x, y));
                }
            }
            wl_subsurface::Request::SetSync => {
                if let Some(sub) = s.surface_mut(surface).and_then(|w| w.sub.as_mut()) {
                    sub.sync = true;
                }
            }
            wl_subsurface::Request::SetDesync => {
                if let Some(sub) = s.surface_mut(surface).and_then(|w| w.sub.as_mut()) {
                    sub.sync = false;
                }

                if !s.synchronized(surface) {
                    s.commit_tree(surface, true);
                }
            }
            wl_subsurface::Request::PlaceAbove { sibling } => {
                place::stage_place(s, obj, surface, &parent, sibling, true);
            }
            wl_subsurface::Request::PlaceBelow { sibling } => {
                place::stage_place(s, obj, surface, &parent, sibling, false);
            }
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

            super::color_management::cache(&mut s.hints.color);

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

impl Surface {
    /// Drop only state cached by the old synchronized role. Pending surface
    /// updates belong to the next commit. SHM leases release on drop.
    pub(crate) fn detach_subsurface(&mut self) -> Option<wl_buffer::WlBuffer> {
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

    pub fn dead_sub(&self) -> bool {
        self.sub
            .as_ref()
            .is_some_and(|s| !s.role.is_alive() || !s.parent.is_alive())
    }
}
