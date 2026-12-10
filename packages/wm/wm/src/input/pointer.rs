mod follow;
mod space;

pub(crate) use follow::PointerFocus;

use crate::handlers::input_lock::Motion;
use crate::state::{State, Surface};
use stilra_trace::profile::Span;
use wayland_server::{Resource, protocol::wl_pointer as server_pointer};
use wm_core::layout::Rect;
impl State {
    /// A layer surface mapped. An exclusive one breaks window move/resize grabs
    /// and takes the pointer even while a button is held elsewhere.
    pub(crate) fn layer_pointer_mapped(&mut self, exclusive: bool) {
        if exclusive && let Some(drag) = self.drag {
            self.cancel_window_drag(drag.id);
        }

        let idle = self.seat.pointer_focus.buttons_held == 0
            && self.drag.is_none()
            && self.drag_drop.is_none();

        if idle || exclusive && self.drag_drop.is_none() {
            self.route_pointer(0, false);
        }
    }

    pub fn pointer_button(&mut self, time: u32, button: u32, value: server_pointer::ButtonState) {
        let down = value == server_pointer::ButtonState::Pressed;
        let dispatch = stilra_trace::profile::span!(
            "pointer-button-dispatch",
            [u64::from(time), u64::from(button), u64::from(down), 0]
        );
        self.note_input();

        if !down {
            self.release_xbutton(time, button);
        }

        // A button owned by a portal GlobalShortcuts trigger is swallowed on press and
        // release, as a bound key is; it never counts as a held pointer button.
        if !down && self.portal_shortcut_release(time, button) {
            return;
        }

        if down && self.portal_shortcut_button(time, button) {
            return;
        }

        if down {
            self.seat.pointer_focus.buttons_held += 1;
        } else {
            self.seat.pointer_focus.buttons_held =
                self.seat.pointer_focus.buttons_held.saturating_sub(1);
        }

        if self.dnd_button(button, down) {
            return;
        }

        if self.overview_button(button, down) {
            return;
        }

        if down && self.drag.is_none() {
            self.route_pointer(time, false);
        }

        self.serial = self.serial.wrapping_add(1);

        if self.drag_button(button, down) {
            self.overview_resume_pointer();
            return;
        }

        if value == server_pointer::ButtonState::Pressed {
            if self.focused != self.hover.over
                && !self.inside_popup_grab(self.hover.over.as_ref())
                && self.dismiss_popup()
            {
                return;
            }

            self.focus_clicked_layer();
        }

        if down && let Some(surface) = self.hover.over.clone() {
            self.record_grab(surface, crate::handlers::dnd_grab::Grab::Pointer(button));
        }

        if down {
            self.pass_xbutton(time, button);
        }

        for p in self.pointer_targets() {
            p.button(self.serial, time, button, value);
            stilra_trace::profile::instant!(
                "pointer-button-delivery",
                [
                    u64::from(time),
                    u64::from(button),
                    u64::from(self.serial),
                    dispatch.as_ref().map_or(0, Span::timestamp_ns),
                ]
            );
            self.profile_pointer_delivery(button, dispatch.as_ref());

            if p.version() >= 5 {
                p.frame()
            }
        }

        if !down && self.drag.is_none() {
            self.overview_resume_pointer();
            self.route_pointer(time, false);
        }
    }

    pub fn pointer_targets(&self) -> impl Iterator<Item = &server_pointer::WlPointer> {
        self.seat.pointers.iter().filter(|p| {
            self.hover
                .over
                .as_ref()
                .is_some_and(|s| p.id().same_client_as(&s.id()))
        })
    }

    pub(crate) fn pointer_leave(&mut self) {
        if let Some(old) = &self.hover.over
            && old.is_alive()
        {
            for p in self.pointer_targets() {
                p.leave(self.serial, old);

                if p.version() >= 5 {
                    p.frame()
                }
            }
        }

        self.hover.over = None;
        self.input_lock_pointer_left();
        self.set_cursor_shape(crate::handlers::cursor_shape::DEFAULT);
    }

    /// Real pointer motion: delivers it, then lets keyboard focus follow.
    pub fn motion(&mut self, time: u32, x: f64, y: f64) {
        let delta = self.logical_delta(self.hover.position, (x, y));
        self.motion_with_delta(time, (x, y), delta, delta);
    }

    pub(crate) fn motion_with_delta(
        &mut self,
        time: u32,
        position: (f64, f64),
        delta: (f64, f64),
        unaccelerated: (f64, f64),
    ) {
        // Every pointer source (evdev, virtual pointer, fixtures) lands here; the report keys
        // pointer-motion intervals off it.
        stilra_trace::profile::instant!(
            "pointer-motion",
            [stilra_sys::time::monotonic_ns(), 0, 0, 0]
        );
        let _cpu = crate::profile::motion::MotionCpu::start();
        self.note_input();

        let Motion::To(x, y) = self.constrain_motion(time, position, delta, unaccelerated) else {
            return;
        };

        self.hover.position = (x, y);

        if self.update_pointer_dnd(time) {
            return;
        }

        if self.drag_motion(x as i32, y as i32) || self.overview_pointer() {
            return;
        }

        self.follow_output((x, y));
        let hovered = self.route_pointer(time, true);
        self.focus_hovered(hovered);
    }

    /// Re-routes the pointer to a synthetic position: no focus decision.
    pub(crate) fn repoint(&mut self, time: u32, x: f64, y: f64) {
        self.hover.position = (x, y);

        if !self.update_pointer_dnd(time) && !self.drag_motion(x as i32, y as i32) {
            self.route_pointer(time, true);
        }
    }

    pub(crate) fn drag_hit(
        &self,
        point: (f64, f64),
        excluded_root: Option<u32>,
    ) -> Option<(
        wayland_server::protocol::wl_surface::WlSurface,
        Rect,
        crate::scale::Scale,
    )> {
        self.surface_at(point, excluded_root)
            .map(|s| (s.obj.clone(), s.buffer_rect(), s.scale))
    }

    /// Delivers enter/motion to the surface under the pointer and returns
    /// the window it belongs to, if it is a focusable one.
    fn route_pointer(&mut self, time: u32, send_motion: bool) -> Option<u32> {
        if self.overview_pointer() {
            return None;
        }

        let dispatch = stilra_trace::profile::span!(
            "pointer-dispatch",
            [u64::from(time), u64::from(send_motion), 0, 0]
        );
        let (x, y) = self.hover.position;
        let target = self.surface_at((x, y), None).map(|s| {
            (
                s.obj.clone(),
                s.buffer_rect(),
                s.focusable_window(),
                s.scale,
            )
        });
        let window = target.as_ref().and_then(|(_, _, window, _)| *window);

        if self.hover.over.as_ref() != target.as_ref().map(|(s, ..)| s) {
            self.pointer_leave();

            if let Some((obj, r, _, scale)) = target {
                self.hover.over = Some(obj.clone());

                let (local_x, local_y) = scale.local_point((x, y), (r.x, r.y));

                for p in self.pointer_targets() {
                    p.enter(self.serial, &obj, local_x, local_y);

                    if p.version() >= 5 {
                        p.frame()
                    }
                }
            }
        } else if send_motion && let Some((_, r, _, scale)) = target {
            let (local_x, local_y) = scale.local_point((x, y), (r.x, r.y));

            for p in self.pointer_targets() {
                p.motion(time, local_x, local_y);
                stilra_trace::profile::instant!(
                    "pointer-delivery",
                    [
                        u64::from(time),
                        0,
                        0,
                        dispatch.as_ref().map_or(0, Span::timestamp_ns)
                    ]
                );
                self.profile_pointer_delivery(0, dispatch.as_ref());

                if p.version() >= 5 {
                    p.frame()
                }
            }
        }

        window
    }

    fn profile_pointer_delivery(&self, button: u32, dispatch: Option<&Span>) {
        stilra_trace::profile::observe(false, || {
            let over = self.hover.over.as_ref()?;
            let surface = self.surfaces.iter().find(|surface| surface.obj == *over)?;
            Some((
                "pointer-delivery-surface",
                [
                    u64::from(surface.id),
                    u64::from(button),
                    0,
                    dispatch.map_or(0, Span::timestamp_ns),
                ],
            ))
        });
    }

    /// Topmost input surface at a global point (pointer, touch, tablet).
    pub(crate) fn input_target(&self, point: (f64, f64)) -> Option<&Surface> {
        self.surface_at(point, None)
    }

    /// Topmost input surface at `(x, y)`, skipping the window tree rooted at
    /// `excluded_root` (the window being dragged by a toplevel drag).
    fn surface_at(&self, (x, y): (f64, f64), excluded_root: Option<u32>) -> Option<&Surface> {
        let point = Rect::new(x.floor() as i32, y.floor() as i32, 1, 1);

        self.surfaces
            .iter()
            .filter(|s| s.rect.is_some_and(|r| r.clip(point) == point))
            .filter(|s| s.accepts_input_at((x, y)))
            .filter(|s| !s.drag_icon && !self.modal_blocks_pointer(s))
            .filter(|s| excluded_root.is_none_or(|id| s.id != id && s.stack_root != Some(id)))
            .max_by_key(|s| {
                (
                    s.stack,
                    self.model.stack().position(|id| Some(id) == s.stack_root),
                )
            })
    }
}

impl Surface {
    fn accepts_input_at(&self, point: (f64, f64)) -> bool {
        let Some(region) = &self.input_region else {
            return true;
        };

        if region.is_empty() {
            return false;
        }

        let rect = self.buffer_rect();
        let (x, y) = self.scale.local_point(point, (rect.x, rect.y));

        region.covers(Rect::new(x.floor() as i32, y.floor() as i32, 1, 1))
    }
}
