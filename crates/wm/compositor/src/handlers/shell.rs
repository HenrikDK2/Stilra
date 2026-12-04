use super::*;
use std::sync::Mutex;
use wm_core::layout::Rect;
global!(xdg_wm_base::XdgWmBase);
requests!(xdg_wm_base::XdgWmBase, (), |_s, _obj, req, _ud, init| {
    match req {
        xdg_wm_base::Request::GetXdgSurface { id, surface } => {
            let role = init.init(id, surface.clone());
            if let Some(surf) = _s.surface_mut(&surface) {
                surf.xdg = Some(role);
            } else {
                role.post_error(0u32, "missing surface")
            }
        }
        xdg_wm_base::Request::CreatePositioner { id } => {
            init.init(id, Mutex::new(Positioner::default()));
        }
        _ => {}
    }
});
#[derive(Default, Copy, Clone)]
pub struct Positioner {
    anchor: Rect,
    w: i32,
    h: i32,
    edge: u32,
    gravity: u32,
    dx: i32,
    dy: i32,
    adjust: u32,
}
fn axis(edge: u32, horizontal: bool) -> i64 {
    if horizontal {
        match edge {
            3 | 5 | 6 => -1,
            4 | 7 | 8 => 1,
            _ => 0,
        }
    } else {
        match edge {
            1 | 5 | 7 => -1,
            2 | 6 | 8 => 1,
            _ => 0,
        }
    }
}
impl Positioner {
    fn rect(self, parent: Rect, bounds: Rect) -> Rect {
        let coordinate = |horizontal: bool| {
            let (origin, anchor, extent, size, offset, limit) = if horizontal {
                (
                    parent.x,
                    self.anchor.x,
                    self.anchor.w,
                    self.w,
                    self.dx,
                    bounds.w,
                )
            } else {
                (
                    parent.y,
                    self.anchor.y,
                    self.anchor.h,
                    self.h,
                    self.dy,
                    bounds.h,
                )
            };
            let base = i64::from(origin) + i64::from(anchor) + i64::from(offset);
            let mut size = i64::from(size);
            let limit = i64::from(limit);
            let at = |sign| {
                base + (1 + sign * axis(self.edge, horizontal)) * i64::from(extent) / 2
                    - (1 - sign * axis(self.gravity, horizontal)) * size / 2
            };
            let mut x = at(1);
            let bit = if horizontal { 1 } else { 2 };
            if x < 0 || x + size > limit {
                let flipped = at(-1);
                if self.adjust & (bit << 2) != 0 && flipped >= 0 && flipped + size <= limit {
                    x = flipped
                }
                if self.adjust & bit != 0 {
                    x = x.clamp(0, (limit - size).max(0))
                }
                if self.adjust & (bit << 4) != 0 {
                    let right = (x + size).min(limit);
                    x = x.max(0);
                    size = (right - x).max(1);
                }
            }
            (
                x.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                size as i32,
            )
        };
        let (x, w) = coordinate(true);
        let (y, h) = coordinate(false);
        Rect::new(x, y, w, h)
    }
}
requests!(
    xdg_positioner::XdgPositioner,
    Mutex<Positioner>,
    |_s, obj, req, data, _init| {
        let mut p = data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        use xdg_positioner::Request::*;
        match req {
            SetSize { width, height } if width > 0 && height > 0 => {
                p.w = width;
                p.h = height
            }
            SetAnchorRect {
                x,
                y,
                width,
                height,
            } if width >= 0 && height >= 0 => p.anchor = Rect::new(x, y, width, height),
            SetSize { .. } | SetAnchorRect { .. } => {
                obj.post_error(0u32, "invalid positioner dimensions")
            }
            SetAnchor {
                anchor: WEnum::Value(v),
            } => p.edge = v as u32,
            SetGravity {
                gravity: WEnum::Value(v),
            } => p.gravity = v as u32,
            SetOffset { x, y } => {
                p.dx = x;
                p.dy = y
            }
            SetConstraintAdjustment {
                constraint_adjustment: WEnum::Value(v),
            } => p.adjust = v.bits(),
            _ => {}
        }
    }
);
pub struct Popup {
    pub role: xdg_popup::XdgPopup,
    pub parent: wl_surface::WlSurface,
    placement: Positioner,
    pub grabbed: bool,
    pub dismissed: bool,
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
            .find(|s| s.obj == popup.parent && s.rect.is_some())?
            .content();
        Some((parent, popup.placement.rect(parent, self.bounds())))
    }
    pub fn position_popups(&mut self) {
        for i in 0..self.surfaces.len() {
            let Some(s) = self.surfaces.get(i) else {
                continue;
            };
            if s.popup.is_none() {
                continue;
            }
            let rect = self.popup_rect(s.id).filter(|_| s.mapped).map(|(_, r)| r);
            if s.rect != rect {
                if let Some(old) = s.rect {
                    self.dirty.add(old)
                }
                if let Some(new) = rect {
                    self.dirty.add(new)
                }
                if let Some(s) = self.surfaces.get_mut(i) {
                    s.rect = rect
                }
            }
        }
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
    |s, _obj, req, surface, init| {
        match req {
            xdg_surface::Request::AckConfigure { serial } => {
                if let Some(top) = s.surface_mut(surface)
                    && top.resize_serial == Some(serial)
                {
                    top.resize_serial = None;
                }
            }
            xdg_surface::Request::GetToplevel { id } => {
                let top = init.init(id, surface.clone());
                if let Some(surf) = s.prepare(surface) {
                    surf.app_id = None;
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
                let role = init.init(id, surface.clone());
                let Some(parent) = parent.and_then(|p| p.data::<wl_surface::WlSurface>().cloned())
                else {
                    role.popup_done();
                    return;
                };
                let Some(data) = positioner.data::<Mutex<Positioner>>() else {
                    return;
                };
                let placement = *data
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if placement.w <= 0 || placement.h <= 0 {
                    role.post_error(0u32, "incomplete positioner");
                    return;
                }
                if let Some(w) = s.prepare(surface) {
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
    wl_surface::WlSurface,
    |s, role, req, surface, _init| {
        match req {
            xdg_popup::Request::Grab { serial, .. } => {
                let allowed = s
                    .focused
                    .as_ref()
                    .is_some_and(|f| f.id().same_client_as(&surface.id()))
                    && s.grab_serial == Some(serial);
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
                    if let Some((parent, r)) = s.popup_rect(id) {
                        role.repositioned(token);
                        role.configure(
                            r.x.saturating_sub(parent.x),
                            r.y.saturating_sub(parent.y),
                            r.w,
                            r.h,
                        );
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
requests!(
    xdg_toplevel::XdgToplevel,
    wl_surface::WlSurface,
    |s, _obj, req, surface, _init| {
        let Some(top) = s
            .surfaces
            .iter_mut()
            .find(|w| w.obj == *surface && w.top.as_ref() == Some(_obj))
        else {
            return;
        };
        match req {
            xdg_toplevel::Request::SetAppId { app_id } => {
                top.pass_combos.clear();
                top.pass_combos.extend(
                    s.keys
                        .pass
                        .iter()
                        .filter(|r| r.matches(&app_id))
                        .map(|r| r.combo),
                );
                top.pass_combos.sort_unstable();
                top.pass_combos.dedup();
                top.app_id = Some(app_id);
            }
            xdg_toplevel::Request::SetParent { parent } => {
                let id = top.id;
                let parent = parent.and_then(|p| {
                    s.surfaces
                        .iter()
                        .find(|w| w.top.as_ref() == Some(&p))
                        .map(|w| w.id)
                });
                s.surface_mut(surface).unwrap().parent_id = parent;
                if parent.is_some() {
                    s.set_floating(id, true, None);
                }
            }
            xdg_toplevel::Request::SetMinSize { width, height } => {
                top.pending_limits.min = (width, height)
            }
            xdg_toplevel::Request::SetMaxSize { width, height } => {
                top.pending_limits.max = (width, height)
            }
            xdg_toplevel::Request::SetMaximized => {
                top.initial_float = Some(false);
                let id = top.id;
                s.set_floating(id, false, None);
            }
            xdg_toplevel::Request::UnsetMaximized => {
                top.initial_float = Some(true);
                let id = top.id;
                s.set_floating(id, true, None);
            }
            xdg_toplevel::Request::Move { serial, .. }
            | xdg_toplevel::Request::Resize { serial, .. } => {
                let id = top.id;
                if let Some((owner, button, press)) = s.pressed_button
                    && owner == id
                    && press == serial
                {
                    s.start_interactive(
                        id,
                        button,
                        matches!(req, xdg_toplevel::Request::Resize { .. }),
                        false,
                    );
                }
            }
            xdg_toplevel::Request::SetTitle { title } => top.title = title,
            _ => {}
        }
    }
);
