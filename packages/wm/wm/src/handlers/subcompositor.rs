use super::*;
use crate::{render::Damage, state::Surface};
use wl_surface::WlSurface;
use wm_core::layout::Rect;
pub struct Subsurface {
    pub role: wl_subsurface::WlSubsurface,
    pub parent: WlSurface,
    sync: bool,
    offset: (i32, i32),
    next_offset: (i32, i32),
    place: Option<(WlSurface, bool)>,
    cached: bool,
    opaque: Option<crate::effects::Region>,
    pub(super) buffer: Option<Option<wl_buffer::WlBuffer>>,
    lease: Option<crate::render::direct::DirectPresent>,
    damage: Damage,
    callbacks: usize,
}

impl Subsurface {
    /// Position relative to the parent surface, as last applied by a parent commit.
    pub(crate) fn offset(&self) -> (i32, i32) {
        self.offset
    }

    /// Whether a cached commit waiting for the parent attaches `buffer`.
    pub(crate) fn caches(&self, buffer: &wl_buffer::WlBuffer) -> bool {
        self.buffer.as_ref().and_then(Option::as_ref) == Some(buffer)
    }

    fn replace_buffer(&mut self, next: Option<wl_buffer::WlBuffer>) {
        if self.buffer.as_ref() == Some(&next) {
            return;
        }

        self.lease = next
            .as_ref()
            .and_then(crate::render::direct::DirectPresent::from_resource);
        if let Some(Some(old)) = self.buffer.replace(next)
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
    |s, _obj, req, _ud, init| {
        if let wl_subcompositor::Request::GetSubsurface {
            id,
            surface,
            parent,
        } = req
        {
            let mut ancestor = Some(&parent);

            while let Some(p) = ancestor {
                if p == &surface {
                    init.post_error(id, 0u32, "cyclic subsurface");
                    return;
                }

                ancestor = s
                    .surfaces
                    .iter()
                    .find(|w| &w.obj == p)
                    .and_then(|w| w.sub.as_ref())
                    .map(|r| &r.parent);
            }

            let role = init.init(id, surface.clone());
            let damage = Damage::new(s.w, s.h);

            if let Some(w) = s.surface_mut(&surface) {
                w.sub = Some(Box::new(Subsurface {
                    role,
                    parent,
                    sync: true,
                    offset: (0, 0),
                    next_offset: (0, 0),
                    place: None,
                    cached: false,
                    opaque: None,
                    buffer: None,
                    lease: None,
                    damage,
                    callbacks: 0,
                }));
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
            wl_subsurface::Request::SetPosition { x, y } => sub.next_offset = (x, y),
            wl_subsurface::Request::SetSync => sub.sync = true,
            wl_subsurface::Request::SetDesync => {
                sub.sync = false;

                if !s.synchronized(surface) {
                    s.apply_cache(surface);
                    s.children(surface);
                }
            }
            wl_subsurface::Request::PlaceAbove { sibling } => sub.place = Some((sibling, true)),
            wl_subsurface::Request::PlaceBelow { sibling } => sub.place = Some((sibling, false)),
            _ => {}
        }
    }
);
impl State {
    fn synchronized(&self, obj: &WlSurface) -> bool {
        let mut current = obj;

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

    pub fn commit(&mut self, obj: &WlSurface) {
        let Some(s) = self.surfaces.iter_mut().find(|s| s.obj == *obj) else {
            return;
        };

        if !s.commit_sync(&mut self.dma_release.syncobj) {
            return;
        }

        if s.representation.is_some() && !s.validate_representation(s.next_buffer_is_rgb()) {
            return;
        }

        if let Some(sub) = s.sub.as_mut() {
            if let Some(buffer) = s.pending.take() {
                sub.replace_buffer(buffer);
            }

            for r in s.damage.iter() {
                sub.damage.add(r)
            }

            s.damage.clear();

            if s.pending_opaque.is_some() {
                sub.opaque = s.pending_opaque.take();
            }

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
            sub.callbacks = s.callbacks.len() - s.committed_callbacks;
            s.timing.cached = std::mem::take(&mut s.timing.pending);
            s.cache_feedback(&mut self.trace);

            if self.synchronized(obj) {
                if let Some(surface) = self.surface_mut(obj) {
                    surface.timing.cached.wait = false;
                }

                return;
            }

            self.apply_cache(obj);
        } else {
            self.commit_now(obj, None);
        }

        self.children(obj);
    }

    fn apply_cache(&mut self, obj: &WlSurface) {
        let Some(s) = self.surface_mut(obj) else {
            return;
        };

        let Some(sub) = s.sub.as_mut() else { return };

        if !std::mem::take(&mut sub.cached) {
            return;
        }

        let callbacks = s.committed_callbacks + std::mem::take(&mut sub.callbacks);
        std::mem::swap(&mut s.pending_opaque, &mut sub.opaque);
        std::mem::swap(&mut s.pending, &mut sub.buffer);
        std::mem::swap(&mut s.damage, &mut sub.damage);
        let lease = sub.lease.take();
        let applied = self.commit_now(obj, Some(callbacks));
        drop(lease);

        if let Some(s) = self.surface_mut(obj)
            && let Some(sub) = s.sub.as_mut()
        {
            if applied {
                s.committed_callbacks = callbacks;
            }

            std::mem::swap(&mut s.pending_opaque, &mut sub.opaque);
            std::mem::swap(&mut s.pending, &mut sub.buffer);
            std::mem::swap(&mut s.damage, &mut sub.damage);
        }
    }

    fn children(&mut self, parent: &WlSurface) {
        let mut pending = std::mem::take(&mut self.child_queue);
        pending.push((parent.clone(), false));

        while let Some((parent, force)) = pending.pop() {
            for i in 0..self.surfaces.len() {
                let Some(s) = self.surfaces.get_mut(i) else {
                    continue;
                };

                let Some(sub) = s.sub.as_mut().filter(|sub| sub.parent == parent) else {
                    continue;
                };

                sub.offset = sub.next_offset;
                let sync = force || sub.sync;
                let child = s.obj.clone();

                if sync {
                    self.apply_cache(&child);
                    pending.push((child, true))
                }
            }
        }

        self.child_queue = pending;

        // Apply sibling order after traversal so indices used above stay stable.
        for i in 0..self.surfaces.len() {
            let Some((other, above)) = self
                .surfaces
                .get_mut(i)
                .and_then(|w| w.sub.as_mut())
                .filter(|sub| sub.parent == *parent)
                .and_then(|sub| sub.place.take())
            else {
                continue;
            };

            if let Some(j) = self.surfaces.iter().position(|w| w.obj == other)
                && j != i
            {
                let target = j + usize::from(above) - usize::from(i < j);

                if let Some(r) = self.surfaces.get(i).and_then(|w| w.rect) {
                    self.dirty.add(r)
                }

                let w = self.surfaces.remove(i);
                self.surfaces.insert(target, w);
            }
        }

        self.position_children();
    }

    pub fn position_children(&mut self) {
        for _ in 0..self.surfaces.len() {
            let mut changed = false;

            for i in 0..self.surfaces.len() {
                let Some(s) = self.surfaces.get(i) else {
                    continue;
                };

                let Some(sub) = &s.sub else { continue };
                let rect = self
                    .surfaces
                    .iter()
                    .find(|w| w.obj == sub.parent)
                    .and_then(|p| p.rect.map(|_| (p.buffer_rect(), p.scale)))
                    .filter(|_| s.mapped)
                    .map(|(p, scale)| {
                        Rect::new(
                            p.x.saturating_add(scale.to_physical(sub.offset.0)),
                            p.y.saturating_add(scale.to_physical(sub.offset.1)),
                            s.image_w,
                            s.image_h,
                        )
                    });
                if s.rect != rect {
                    if let Some(r) = s.rect {
                        self.dirty.add(r)
                    }

                    if let Some(r) = rect {
                        self.dirty.add(r)
                    }

                    if let Some(s) = self.surfaces.get_mut(i) {
                        s.rect = rect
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
