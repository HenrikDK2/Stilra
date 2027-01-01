//! The picture that follows a drag.
use crate::handlers::State;
use crate::handlers::surface::subcompositor::place::PlaceState as _;
use crate::handlers::wl_surface::WlSurface;
use crate::state::access::AccessState as _;
use crate::state::window::WindowSurface as _;
use wayland_server::Resource;
use wm_core::layout::Rect;

pub(crate) trait DragIconState {
    fn position_drag_icon(&mut self, icon: Option<&WlSurface>, point: Option<(f64, f64)>);

    fn commit_drag_icon(&mut self, index: usize);
}

impl DragIconState for State {
    fn position_drag_icon(&mut self, icon: Option<&WlSurface>, point: Option<(f64, f64)>) {
        let locked = self.session.lock.locked();
        let Some(surface) = icon.and_then(|icon| self.surface_mut(icon)) else {
            return;
        };

        let rect = point
            .filter(|_| !locked && surface.mapped && surface.obj.is_alive())
            .map(|(x, y)| {
                let (dx, dy) = surface.drag.offset;

                Rect::new(
                    (x as i32).saturating_add(surface.scale.to_physical(dx)),
                    (y as i32).saturating_add(surface.scale.to_physical(dy)),
                    surface.image.w,
                    surface.image.h,
                )
            });

        if surface.rect != rect {
            let old = std::mem::replace(&mut surface.rect, rect);

            for area in old.into_iter().chain(rect) {
                self.dirty.add(area);
            }

            self.position_children();
        }
    }

    fn commit_drag_icon(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
        if !surface.drag.role {
            if surface.has_role() {
                surface.drag.pending_offset = None;
            }
            return;
        }

        let offset = surface.drag.pending_offset.take();

        if let Some((x, y)) = offset {
            surface.drag.offset.0 = surface.drag.offset.0.saturating_add(x);
            surface.drag.offset.1 = surface.drag.offset.1.saturating_add(y);
        }

        if self.session.lock.locked() {
            let icon = self.surfaces[index].obj.clone();
            self.position_drag_icon(Some(&icon), None);
            return;
        }

        if let Some(drag) = &self.selection.drag_drop {
            let point = drag.grab.point(self.pointer.hover.position);
            let icon = drag.icon.clone();
            self.position_drag_icon(icon.as_ref(), Some(point));
        }
    }
}
