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
    pub(crate) pending_configure: bool,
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
        if self.surfaces.iter().all(|s| s.popup.is_none()) {
            return;
        }

        let locked = self.session_lock.locked();

        for _ in 0..self.surfaces.len() {
            let mut changed = false;

            for i in 0..self.surfaces.len() {
                let Some(s) = self.surfaces.get(i) else {
                    continue;
                };

                if s.popup.is_none() {
                    continue;
                }

                let border = s.outline_corners.rounded();
                let placed = (!locked).then(|| self.popup_rect(s.id)).flatten();

                // A popup whose initial commit arrived while locked (parent had no rect)
                // receives its first configure once unlocked and its parent is placed.
                if !s.mapped
                    && s.configured.is_none()
                    && s.popup.as_ref().is_some_and(|p| p.pending_configure)
                    && let Some((parent, r)) = placed
                {
                    let (local_x, local_y, w, h) = s.scale.rect_to_logical((
                        r.x.saturating_sub(parent.x),
                        r.y.saturating_sub(parent.y),
                        r.w,
                        r.h,
                    ));
                    self.serial = self.serial.wrapping_add(1);
                    let serial = self.serial;
                    let surf = &mut self.surfaces[i];

                    if let (Some(p), Some(x)) = (&mut surf.popup, &surf.xdg) {
                        p.role.configure(local_x, local_y, w, h);
                        x.configure(serial);
                        p.pending_configure = false;
                        surf.configured = Some((r.w, r.h, false, false));
                    }
                }

                let s = &self.surfaces[i];
                let rect = placed.filter(|_| s.mapped).map(|(_, placed)| {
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
                    changed = true;
                }
            }

            if !changed {
                break;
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
                        pending_configure: false,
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

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::testing::{PassHarness, peer};
    use std::collections::BTreeMap;
    use stilra_wlclient::noop_core;
    use wayland_client::protocol::{wl_compositor::WlCompositor, wl_surface::WlSurface};
    use wayland_protocols::{
        ext::session_lock::v1::client::{
            ext_session_lock_manager_v1::ExtSessionLockManagerV1 as LockManager,
            ext_session_lock_v1::ExtSessionLockV1 as Lock,
        },
        xdg::shell::client::{
            xdg_popup::XdgPopup, xdg_positioner::XdgPositioner, xdg_surface::XdgSurface,
            xdg_toplevel::XdgToplevel, xdg_wm_base::XdgWmBase,
        },
    };

    #[derive(Default)]
    struct Probe {
        globals: BTreeMap<String, u32>,
        popup_configures: usize,
    }

    peer::record_globals!(Probe);
    noop_core!(
        Probe: WlCompositor, WlSurface, XdgWmBase, XdgSurface, XdgToplevel, XdgPositioner,
        LockManager, Lock
    );

    impl wayland_client::Dispatch<XdgPopup, ()> for Probe {
        fn event(
            state: &mut Self,
            _: &XdgPopup,
            event: wayland_protocols::xdg::shell::client::xdg_popup::Event,
            _: &(),
            _: &wayland_client::Connection,
            _: &wayland_client::QueueHandle<Self>,
        ) {
            if matches!(
                event,
                wayland_protocols::xdg::shell::client::xdg_popup::Event::Configure { .. }
            ) {
                state.popup_configures += 1;
            }
        }
    }

    fn make_popup(
        wm_base: &XdgWmBase,
        compositor: &WlCompositor,
        parent: &XdgSurface,
        q: &wayland_client::QueueHandle<Probe>,
    ) -> (WlSurface, XdgSurface, XdgPopup) {
        let surface = compositor.create_surface(q, ());
        let xdg = wm_base.get_xdg_surface(&surface, q, ());
        let pos = wm_base.create_positioner(q, ());
        pos.set_size(100, 80);
        pos.set_anchor_rect(0, 0, 10, 10);
        let popup = xdg.get_popup(Some(parent), &pos, q, ());
        (surface, xdg, popup)
    }

    fn rect_of(state: &State, id: u32) -> Option<Rect> {
        state.surfaces.iter().find(|s| s.id == id).unwrap().rect
    }

    #[stilra_unit::test]
    fn nested_popups_in_reverse_order_clear_on_lock_and_parent_hide() {
        let (harness, stream) = PassHarness::new(false);
        let (mut display, mut state) = harness.into_parts();
        let mut client = peer::Peer::<Probe>::new(stream);
        let mut pump = |client: &mut peer::Peer<Probe>, state: &mut State| {
            client.dispatch();
            display.dispatch_clients(state).unwrap();
            display.flush_clients().unwrap();
            client.dispatch();
        };
        pump(&mut client, &mut state);

        let q = client.queue.handle();
        let compositor: WlCompositor = client.bind_default();
        let wm_base: XdgWmBase = client.bind_default();

        let top_surf = compositor.create_surface(&q, ());
        let top_xdg = wm_base.get_xdg_surface(&top_surf, &q, ());
        let _top_role = top_xdg.get_toplevel(&q, ());
        let (_p1_surf, p1_xdg, _p1_role) = make_popup(&wm_base, &compositor, &top_xdg, &q);
        let (_p2_surf, _p2_xdg, _p2_role) = make_popup(&wm_base, &compositor, &p1_xdg, &q);
        pump(&mut client, &mut state);

        let top_id = state.surfaces.iter().find(|s| s.top.is_some()).unwrap().id;
        let popups: Vec<u32> = state
            .surfaces
            .iter()
            .filter(|s| s.popup.is_some())
            .map(|s| s.id)
            .collect();
        let [p1_id, p2_id] = popups[..] else {
            panic!("expected 2 popups");
        };

        state.model.insert_with_geometry(top_id, None, None);
        for s in &mut state.surfaces {
            s.mapped = true;
            s.image_w = 100;
            s.image_h = 80;
        }
        // Reverse order so nested child popup (p2) is visited before parent popup (p1).
        state.surfaces.reverse();
        assert!(
            state.surfaces.iter().position(|s| s.id == p2_id).unwrap()
                < state.surfaces.iter().position(|s| s.id == p1_id).unwrap()
        );

        state.arrange();
        assert!(rect_of(&state, p1_id).is_some(), "parent popup positioned");
        assert!(rect_of(&state, p2_id).is_some(), "nested popup positioned");

        // 1) Locking clears both parent and nested child popup rects and blocks popup_rect().
        let lock = client.bind_default::<LockManager>().lock(&q, ());
        pump(&mut client, &mut state);
        assert!(state.session_lock.locked());
        assert!(rect_of(&state, p1_id).is_none(), "parent cleared on lock");
        assert!(rect_of(&state, p2_id).is_none(), "child cleared on lock");
        assert!(state.popup_rect(p2_id).is_none());

        // 2) Unlock restores both; hiding the toplevel while unlocked clears nested child
        //    in a single position_popups() call (proves fixed-point convergence).
        state.prepare_present();
        state.seq += 1;
        let seq = state.seq;
        state.lock_frame_shown(seq);
        pump(&mut client, &mut state);
        lock.unlock_and_destroy();
        pump(&mut client, &mut state);
        assert!(!state.session_lock.locked());
        assert!(rect_of(&state, p2_id).is_some());

        state
            .surfaces
            .iter_mut()
            .find(|s| s.id == top_id)
            .unwrap()
            .rect = None;
        state.position_popups();
        assert!(rect_of(&state, p1_id).is_none(), "parent cleared on hide");
        assert!(rect_of(&state, p2_id).is_none(), "child cleared on hide");
    }

    #[stilra_unit::test]
    fn popup_created_while_locked_receives_configure_on_unlock() {
        let (harness, stream) = PassHarness::new(false);
        let (mut display, mut state) = harness.into_parts();
        let mut client = peer::Peer::<Probe>::new(stream);
        let mut pump = |client: &mut peer::Peer<Probe>, state: &mut State| {
            client.dispatch();
            display.dispatch_clients(state).unwrap();
            display.flush_clients().unwrap();
            client.dispatch();
        };
        pump(&mut client, &mut state);

        let q = client.queue.handle();
        let compositor: WlCompositor = client.bind_default();
        let wm_base: XdgWmBase = client.bind_default();

        let top_surf = compositor.create_surface(&q, ());
        let top_xdg = wm_base.get_xdg_surface(&top_surf, &q, ());
        let _top_role = top_xdg.get_toplevel(&q, ());
        pump(&mut client, &mut state);

        let top_id = state.surfaces.iter().find(|s| s.top.is_some()).unwrap().id;
        state.model.insert_with_geometry(top_id, None, None);
        state.surfaces[0].mapped = true;
        state.surfaces[0].image_w = 200;
        state.surfaces[0].image_h = 200;
        state.arrange();

        // An uncommitted popup while unlocked must not receive configure on arrange().
        let (_uncommitted_surf, _uncommitted_xdg, _uncommitted_role) =
            make_popup(&wm_base, &compositor, &top_xdg, &q);
        pump(&mut client, &mut state);
        state.arrange();
        pump(&mut client, &mut state);
        assert_eq!(
            client.probe.popup_configures, 0,
            "uncommitted popup must not receive configure before initial wl_surface.commit()"
        );

        // Lock session, then create and commit a second popup while locked.
        let lock = client.bind_default::<LockManager>().lock(&q, ());
        pump(&mut client, &mut state);
        assert!(state.session_lock.locked());

        let (p_surf, _p_xdg, _p_role) = make_popup(&wm_base, &compositor, &top_xdg, &q);
        p_surf.commit();
        pump(&mut client, &mut state);
        let popups: Vec<u32> = state
            .surfaces
            .iter()
            .filter(|s| s.popup.is_some())
            .map(|s| s.id)
            .collect();
        let [uncommitted_id, committed_id] = popups[..] else {
            panic!("expected 2 popups");
        };
        assert!(rect_of(&state, committed_id).is_none());

        // Unlock: only the committed popup receives its deferred initial configure.
        state.prepare_present();
        state.seq += 1;
        let seq = state.seq;
        state.lock_frame_shown(seq);
        pump(&mut client, &mut state);
        lock.unlock_and_destroy();
        pump(&mut client, &mut state);
        assert!(!state.session_lock.locked());
        assert_eq!(
            client.probe.popup_configures, 1,
            "only the committed popup must receive its configure after unlock"
        );
        assert!(
            state
                .surfaces
                .iter()
                .find(|s| s.id == uncommitted_id)
                .unwrap()
                .configured
                .is_none(),
            "uncommitted popup must remain unconfigured across unlock"
        );
    }
}
