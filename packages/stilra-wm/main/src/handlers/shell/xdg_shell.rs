use super::positioner::Positioner;
use crate::handlers::*;
use std::sync::Mutex;
use wm_core::layout::Rect;
pub struct Popup {
    pub role: xdg_popup::XdgPopup,
    pub parent: wl_surface::WlSurface,
    pub(super) placement: Positioner,
    pub grabbed: bool,
    pub dismissed: bool,
}

impl Popup {
    pub(crate) fn placed(
        &self,
        parent: Rect,
        scale: crate::scale::Scale,
        bounds: Rect,
    ) -> Option<Rect> {
        (!self.dismissed).then(|| self.placement.to_physical(scale).rect(parent, bounds))
    }
}

impl State {
    pub fn popup_rect(&self, id: u32) -> Option<(Rect, Rect)> {
        let popup = self.surfaces.iter().find(|s| s.id == id)?.popup.as_ref()?;

        if popup.dismissed {
            return None;
        }

        let parent = self
            .surfaces
            .iter()
            .find(|s| s.obj == popup.parent && s.rect.is_some())?;

        let content = parent.content();

        Some((content, popup.placed(content, parent.scale, self.bounds())?))
    }

    pub fn position_popups(&mut self) {
        for i in 0..self.surfaces.len() {
            let Some(s) = self.surfaces.get(i) else {
                continue;
            };

            if s.popup.is_none() {
                continue;
            }

            let border = s.outline_corners.rounded();
            let rect = self
                .popup_rect(s.id)
                .filter(|_| s.mapped)
                .map(|(_, placed)| {
                    if border {
                        let size = s.geometry_rect();
                        Rect::new(placed.x, placed.y, size.w, size.h).inset_by(-s.border_width())
                    } else {
                        placed
                    }
                });

            if s.rect != rect || s.border != border {
                if let Some(old) = s.rect {
                    self.dirty.add(old)
                }

                if let Some(new) = rect {
                    self.dirty.add(new)
                }

                self.surfaces[i].rect = rect;
                self.surfaces[i].border = border;
            }
        }
    }

    /// Ends every active popup grab (`popup_done`) without rearranging.
    pub(crate) fn release_popup_grabs(&mut self) {
        for popup in self
            .surfaces
            .iter_mut()
            .filter_map(|s| s.popup.as_mut())
            .filter(|p| p.grabbed && !p.dismissed)
        {
            popup.dismissed = true;
            popup.role.popup_done();
        }
    }

    /// Whether `surface` is a popup nested under the focused grabbing popup.
    /// A client may map a submenu without its own grab; pressing it stays
    /// inside the grab instead of dismissing the menu chain.
    pub(crate) fn inside_popup_grab(&self, surface: Option<&wl_surface::WlSurface>) -> bool {
        let Some(focused) = self.focused.as_ref().filter(|focused| {
            // perf-ok: one scan per pointer press.
            self.surfaces.iter().any(|s| {
                s.obj == **focused && s.popup.as_ref().is_some_and(|p| p.grabbed && !p.dismissed)
            })
        }) else {
            return false;
        };
        let mut current = surface.cloned();

        while let Some(child) = current {
            // perf-ok: popup chain of one surface, a few hops deep.
            let Some(popup) = self
                .surfaces
                .iter()
                .find(|s| s.obj == child)
                .and_then(|s| s.popup.as_ref())
            else {
                return false;
            };

            if popup.parent == *focused {
                return true;
            }

            current = Some(popup.parent.clone());
        }

        false
    }

    /// Escape closes the innermost popup first: a submenu mapped without its
    /// own grab under the grabbing popup, otherwise the grabbing popup.
    pub(crate) fn dismiss_innermost_popup(&mut self) -> bool {
        let nested = self
            .surfaces
            .iter()
            .rev()
            .filter(|s| s.rect.is_some())
            .filter(|s| s.popup.as_ref().is_some_and(|p| !p.grabbed && !p.dismissed))
            .map(|s| s.obj.clone())
            .find(|obj| self.inside_popup_grab(Some(obj)));

        let Some(popup) = nested
            .and_then(|obj| self.surface_mut(&obj))
            .and_then(|s| s.popup.as_mut())
        else {
            return self.dismiss_popup();
        };

        popup.dismissed = true;
        popup.role.popup_done();
        self.arrange();

        true
    }

    pub fn dismiss_popup(&mut self) -> bool {
        if let Some(p) = self
            .surfaces
            .iter_mut()
            .rev()
            .filter(|s| s.rect.is_some())
            .filter_map(|s| s.popup.as_mut())
            .find(|p| p.grabbed && !p.dismissed)
        {
            p.dismissed = true;
            p.role.popup_done();
            self.arrange();
            true
        } else {
            false
        }
    }
}

requests!(
    xdg_surface::XdgSurface,
    wl_surface::WlSurface,
    |s, obj, req, surface, init| {
        match req {
            xdg_surface::Request::AckConfigure { serial } => {
                if let Some(top) = s.surface_mut(surface) {
                    top.size.acked(serial);

                    if top.resize_serial == Some(serial) {
                        top.resize_serial = None;
                    }
                }
            }
            xdg_surface::Request::SetWindowGeometry {
                x,
                y,
                width,
                height,
            } => {
                if width <= 0 || height <= 0 {
                    obj.post_error(
                        xdg_surface::Error::InvalidSize,
                        "window geometry size must be positive",
                    );
                    return;
                }

                if let Some(top) = s.surface_mut(surface) {
                    top.pending_geometry = Some((x, y, width, height));
                }
            }
            xdg_surface::Request::GetToplevel { id } => {
                let top = init.init(id, super::toplevel::Toplevel::new(surface.clone()));

                if s.role_taken(surface) {
                    obj.post_error(
                        xdg_surface::Error::AlreadyConstructed,
                        "surface already has a role object",
                    );
                    return;
                }

                if top.version() >= 5 {
                    use xdg_toplevel::WmCapabilities::{Fullscreen, Maximize, Minimize};
                    top.wm_capabilities(
                        [Maximize, Fullscreen, Minimize]
                            .into_iter()
                            .flat_map(|capability| (capability as u32).to_ne_bytes())
                            .collect(),
                    );
                }

                if let Some(surf) = s.prepare(surface) {
                    crate::profile::remember_app_id(surf.id, surf.app_id.as_deref());
                    surf.app_id = None;
                    surf.tag = None;
                    surf.title.clear();
                    surf.pass_combos.clear();
                    surf.top = Some(top)
                } else {
                    top.post_error(0u32, "missing surface")
                }
            }
            xdg_surface::Request::GetPopup {
                id,
                parent,
                positioner,
            } => {
                let data = positioner.data::<Mutex<Positioner>>().unwrap();
                let placement = *data
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let role = init.init(id, (surface.clone(), placement));

                if placement.w <= 0 || placement.h <= 0 {
                    role.post_error(0u32, "incomplete positioner");
                    return;
                }

                if s.role_taken(surface) {
                    obj.post_error(
                        xdg_surface::Error::AlreadyConstructed,
                        "surface already has a role object",
                    );
                    return;
                }

                if let Some(parent) =
                    parent.and_then(|p| p.data::<wl_surface::WlSurface>().cloned())
                    && let Some(w) = s.prepare(surface)
                {
                    w.border = false;
                    w.tiled_outline = false;
                    w.popup = Some(Popup {
                        role,
                        parent,
                        placement,
                        grabbed: false,
                        dismissed: false,
                    });
                }
            }
            _ => {}
        }
    }
);
requests!(
    xdg_popup::XdgPopup,
    (wl_surface::WlSurface, Positioner),
    |s, role, req, data, _init| {
        let surface = &data.0;

        match req {
            xdg_popup::Request::Grab { serial, .. } => {
                let allowed = s.popup_grab_allowed(surface, serial);

                if let Some(p) = s.surface_mut(surface).and_then(|w| w.popup.as_mut()) {
                    p.grabbed = allowed;

                    if !allowed {
                        p.dismissed = true;
                        role.popup_done()
                    }
                }
            }
            xdg_popup::Request::Reposition { positioner, token } => {
                if let Some(data) = positioner.data::<Mutex<Positioner>>()
                    && let Some(w) = s.surface_mut(surface)
                    && let Some(p) = &mut w.popup
                {
                    p.placement = *data
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let id = w.id;
                    let scale = w.scale;

                    if let Some((parent, r)) = s.popup_rect(id) {
                        role.repositioned(token);
                        let (local_x, local_y, w, h) = scale.rect_to_logical((
                            r.x.saturating_sub(parent.x),
                            r.y.saturating_sub(parent.y),
                            r.w,
                            r.h,
                        ));
                        role.configure(local_x, local_y, w, h);
                        s.serial = s.serial.wrapping_add(1);
                        let serial = s.serial;

                        if let Some(x) = s.surface_mut(surface).and_then(|w| w.xdg.as_ref()) {
                            x.configure(serial)
                        }

                        s.position_popups();
                    }
                }
            }
            _ => {}
        }
    }
);
