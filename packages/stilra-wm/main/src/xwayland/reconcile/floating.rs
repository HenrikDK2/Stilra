//! Places transients and override-redirect windows relative to their parents.

use super::x_window_index;
use crate::input::FocusStateApi as _;
use crate::{
    scale::Scale,
    state::{State, access::AccessState as _},
};
use std::collections::HashMap;
use wm_core::layout::Rect;
use wm_xwayland::Window;

pub(super) trait XFloatingState {
    fn place_x_floating(&mut self, windows: &mut HashMap<u32, Window>, xscale: Scale);
}

impl XFloatingState for State {
    fn place_x_floating(&mut self, windows: &mut HashMap<u32, Window>, xscale: Scale) {
        let mut transient_focus = None;
        let keyboard_on_toplevel = self.focused.as_ref().is_none_or(|focused| {
            self.surfaces
                .iter()
                .any(|surface| &surface.obj == focused && Some(surface.id) == self.model.current())
        });
        let mut x_index = None;

        for i in 0..self.surfaces.len() {
            if !self.surfaces[i].mapped || !self.surfaces[i].x.floating {
                continue;
            }

            let Some(w) = self.surfaces[i].x.window.and_then(|id| windows.get(&id)) else {
                continue;
            };

            let parent = w.parent.and_then(|id| {
                let x_index = x_index.get_or_insert_with(|| x_window_index(&self.surfaces));
                x_index.get(&id).map(|&p| &self.surfaces[p])
            });
            let parent_id = parent.map(|surface| surface.id);

            let base = if self.session.lock.locked() || self.surfaces[i].x.transient_minimized {
                None
            } else {
                parent.map_or_else(|| Some(self.bounds()), |p| p.rect)
            };

            // X root units: output pixels at native scale, logical units otherwise.
            let requested = w.requested;
            let (left, top, width, height) =
                xscale.rect_to_physical((requested.x, requested.y, requested.w, requested.h));
            let requested = Rect::new(left, top, width, height);

            let r = base.map(|p| {
                if w.override_redirect {
                    requested
                } else {
                    let (width, height) = w
                        .preferred_size(xscale)
                        .unwrap_or((requested.w, requested.h));
                    let width = width.clamp(1, p.w.max(1));
                    let height = height.clamp(1, p.h.max(1));
                    Rect::new(
                        p.x + (p.w - width) / 2,
                        p.y + (p.h - height) / 2,
                        width,
                        height,
                    )
                }
            });

            // A metadata/geometry update is not a new activation request. In
            // particular, a transient must not take the keyboard from a layer or lock.
            let parent_focused = parent.is_some_and(|p| Some(&p.obj) == self.focused.as_ref());
            let independent = w.parent.is_none() && keyboard_on_toplevel;

            if !w.override_redirect
                && !self.session.lock.locked()
                && self.surfaces[i].rect.is_none()
                && r.is_some()
                && (parent_focused || independent)
            {
                transient_focus = Some(self.surfaces[i].id);
            }

            let surf = &mut self.surfaces[i];
            surf.window.parent_id = parent_id;

            if r != surf.rect {
                if let Some(old) = surf.rect {
                    self.dirty.add(old);
                }

                if let Some(new) = r {
                    self.dirty.add(new);
                }

                surf.rect = r;
                surf.decoration.border = false;
                self.pointer.motion.invalidate_hit_cache();
            }
        }

        if transient_focus.is_some() {
            self.change_focus(transient_focus);
        }
    }
}
