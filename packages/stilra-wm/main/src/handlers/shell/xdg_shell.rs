use crate::handlers::selection::dnd_grab::DndGrabState as _;
use crate::handlers::shell::xdg_shell::popup::PopupState as _;
use crate::render::popup_place::PopupPlaceState as _;
use crate::state::access::AccessState as _;
use crate::state::lifecycle::LifecycleState as _;
use crate::state::lifecycle::cleanup::LifecycleCleanupState as _;
use crate::state::place::PlaceState as _;
#[cfg(feature = "unit-tests")]
mod nesting_tests;
pub(crate) mod popup;
#[cfg(feature = "unit-tests")]
mod role_tests;
#[cfg(feature = "unit-tests")]
mod tests;

use super::positioner::Positioner;
use crate::handlers::*;
use crate::state::NestingError;
use std::sync::Mutex;
use wm_core::layout::Rect;

pub use wm_shell_model::popup::Popup;

requests!(
    xdg_surface::XdgSurface,
    Data<wl_surface::WlSurface>,
    |s, obj, req, surface, init| {
        let surface = &surface.0;

        match req {
            xdg_surface::Request::Destroy => {
                if let Some(surf) = s.surface_mut(surface)
                    && surf.xdg.as_ref() == Some(obj)
                {
                    surf.xdg = None;
                }
            }
            xdg_surface::Request::AckConfigure { serial } => {
                if let Some(top) = s.surface_mut(surface) {
                    top.size.acked(serial);

                    if top.window.resize_serial == Some(serial) {
                        top.window.resize_serial = None;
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
                    top.content.pending = Some(Rect::new(x, y, width, height));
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
                    use xdg_toplevel::WmCapabilities::Fullscreen;
                    use xdg_toplevel::WmCapabilities::Maximize;
                    use xdg_toplevel::WmCapabilities::Minimize;
                    top.wm_capabilities(
                        [Maximize, Fullscreen, Minimize]
                            .into_iter()
                            .flat_map(|capability| (capability as u32).to_ne_bytes())
                            .collect(),
                    );
                }

                if let Some(surf) = s.reset_for_role(surface) {
                    crate::profile::remember_app_id(surf.id, surf.window.app_id.as_deref());
                    surf.window.app_id = None;
                    surf.window.tag = None;
                    surf.window.title.clear();
                    surf.window.pass_combos.clear();
                    surf.window.opening = Default::default();
                    surf.window.toplevel = Some(top)
                } else {
                    top.post_error(0u32, "missing surface")
                }
            }
            xdg_surface::Request::GetPopup {
                id,
                parent,
                positioner,
            } => {
                let data = positioner.data::<Data<Mutex<Positioner>>>().unwrap();
                let placement = *data
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let role = init.init(id, Data((surface.clone(), placement)));

                if !placement.is_complete() {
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

                if let Some(parent) = parent {
                    let Some(parent) = parent
                        .data::<Data<wl_surface::WlSurface>>()
                        .map(|d| d.0.clone())
                    else {
                        role.post_error(0u32, "missing popup parent");
                        return;
                    };

                    match s.check_popup_parent(surface, &parent) {
                        Ok(()) => {}
                        Err(NestingError::Cycle) => {
                            role.post_error(0u32, "cyclic popup parent");
                            return;
                        }
                        Err(NestingError::TooDeep) => {
                            role.post_error(0u32, "popup chain too deep");
                            return;
                        }
                    }

                    if let Some(w) = s.reset_for_role(surface) {
                        w.popups.pending = None;
                        w.decoration.border = false;
                        w.decoration.tiled_outline = false;
                        w.popups.xdg = Some(Popup {
                            role,
                            parent,
                            placement,
                            grabbed: false,
                            dismissed: false,
                            pending_configure: false,
                        });
                    }
                } else if let Some(w) = s.surface_mut(surface) {
                    w.popups.pending = Some(role);
                }
            }
            _ => {}
        }
    }
);
tracked_requests!(
    xdg_popup::XdgPopup,
    Data<(wl_surface::WlSurface, Positioner)>,
    |s, role, req, data, _init| {
        let surface = &data.0.0;

        match req {
            xdg_popup::Request::Destroy => {
                if let Some(w) = s.surface_mut(surface)
                    && w.popups.pending.as_ref() == Some(role)
                {
                    w.popups.pending = None;
                }
            }
            xdg_popup::Request::Grab { serial, .. } => {
                let allowed = s.popup_grab_allowed(surface, serial);

                if let Some(p) = s.surface_mut(surface).and_then(|w| w.popups.xdg.as_mut()) {
                    p.grabbed = allowed;

                    if !allowed {
                        p.dismissed = true;
                        role.popup_done()
                    }
                }
            }
            xdg_popup::Request::Reposition { positioner, token } => {
                if let Some(data) = positioner.data::<Data<Mutex<Positioner>>>()
                    && let Some(w) = s.surface_mut(surface)
                    && let Some(p) = &mut w.popups.xdg
                {
                    p.placement = *data
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let id = w.id;
                    let scale = w.scale;

                    // The client waits for the answer even while nothing shows the parent.
                    if let Some((parent, r)) =
                        s.popup_rect(id).or_else(|| s.hidden_popup_rect(surface))
                    {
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
