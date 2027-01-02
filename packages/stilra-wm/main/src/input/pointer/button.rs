//! Pointer button dispatch.

use super::{PointerEventState as _, PointerEventStateApi as _, PointerEventStateLocal as _};
use crate::capture::share::shortcuts::{PortalShortcuts as _, ShortcutOwners as _};
use crate::drag::DragState as _;
use crate::drag::float;
use crate::drag::preview::DragPreviewState as _;
use crate::drag::tile::DragTileState as _;
use crate::handlers::selection::dnd_grab::DndGrabState as _;
use crate::handlers::shell::xdg_shell::popup::PopupState as _;
use crate::input::pointer::coalesce::CoalesceState as _;
use crate::input::pointer::grab::{PointerGrabState as _, PointerGrabStateParent as _};
use crate::input::pointer::recorder::PointerRecorderStateParent as _;
use crate::profile::surfaces::ProfileSurfacesState as _;
use crate::render::animation::indicator::AnimationIndicatorState as _;
use crate::render::animation::preview::AnimationPreviewState as _;
use crate::state::State;
use crate::state::contracts::SeatCursorShapeState as _;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::overview::OverviewControlState as _;
use crate::xwayland::buttons::XButtonState as _;
use stilra_trace::profile::Span;
use wayland_protocols::wp::cursor_shape::v1::server::wp_cursor_shape_device_v1::Shape;
use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::KeyboardInteractivity;
use wayland_server::protocol::wl_pointer as server_pointer;
use wm_idle::evaluate::IdleEvaluateState as _;
use wm_links::xwayland_keys::XKeyState as _;
pub(in crate::input) trait PointerButtonState {
    fn dispatch_pointer_button(
        &mut self,
        time: u32,
        button: u32,
        value: server_pointer::ButtonState,
        source: Option<u64>,
    );
}

trait ClickedLayerState {
    fn focus_clicked_layer(&mut self);
}

impl ClickedLayerState for State {
    fn focus_clicked_layer(&mut self) {
        let target = self
            .pointer
            .hover
            .over
            .as_ref()
            .and_then(|obj| self.surfaces.iter().find(|s| s.obj == *obj));
        let next = target
            .and_then(|surface| match &surface.popups.xdg {
                Some(popup) => self
                    .surfaces
                    .iter()
                    .find(|parent| parent.obj == popup.parent),
                None => Some(surface),
            })
            .filter(|s| {
                s.layer_shell.role.is_some()
                    && s.layer_shell.layout.keyboard == KeyboardInteractivity::OnDemand
            })
            .map(|s| s.id);

        if next != self.demand_focus {
            self.demand_focus = next;
            self.arrange();
        }
    }
}

impl PointerButtonState for State {
    fn dispatch_pointer_button(
        &mut self,
        time: u32,
        button: u32,
        value: server_pointer::ButtonState,
        source: Option<u64>,
    ) {
        self.flush_motion();
        self.cleanup_pointer_grab();
        let down = value == server_pointer::ButtonState::Pressed;
        let dispatch = stilra_trace::profile::span!(
            "pointer-button-dispatch",
            [
                u64::from(time),
                u64::from(button),
                u64::from(down),
                source.unwrap_or(0)
            ]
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

        if self.recorder_held(time, button, down) {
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
        let cancelled = self.seat.pointer_focus.grab.event(button, down);

        if self.dnd_button(button, down) {
            return;
        }

        if self.overview_button(button, down) {
            return;
        }

        if cancelled {
            self.finish_pointer_button(time, down);
            return;
        }

        if down && self.drag.is_none() {
            self.route_pointer(time, false, None);
        }

        self.serial = self.serial.wrapping_add(1);

        if down && self.press_recorder(time, button) {
            return;
        }

        let focus_before_click = self.focused.clone();
        if self.drag_button(button, down) {
            self.overview_resume_pointer();
            return;
        }

        if value == server_pointer::ButtonState::Pressed {
            if self.focused != self.pointer.hover.over
                && !self.inside_popup_grab(self.pointer.hover.over.as_ref())
                && self.dismiss_popup()
            {
                return;
            }

            self.focus_clicked_layer();
        }

        if down && let Some(surface) = self.pointer.hover.over.clone() {
            self.record_grab(
                surface,
                crate::handlers::selection::dnd_grab::Grab::Pointer(button),
            );
        }

        if down {
            if self.focused == focus_before_click {
                self.focused_shortcut_button(time, button);
                self.check_clicked_xfocus();
            }
            self.pass_xbutton(time, button);
            self.record_pointer_press(button);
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
            self.profile_pointer_delivery(button, dispatch.as_ref().map_or(0, Span::timestamp_ns));

            self.finish_pointer_frame(p);
        }

        self.finish_pointer_button(time, down);
    }
}

pub(crate) trait DragButtonState {
    fn drag_button(&mut self, button: u32, down: bool) -> bool;
}

impl DragButtonState for State {
    fn drag_button(&mut self, button: u32, down: bool) -> bool {
        let mask = match button {
            272 => 1,
            273 => 2,
            _ => 0,
        };

        if !down {
            let consumed = self.pointer.consumed_buttons & mask != 0;
            self.pointer.consumed_buttons &= !mask;

            self.seat.pressed_button.take_if(|(_, b, _)| *b == button);

            if self.drag.is_some_and(|d| d.button == button) {
                self.refresh_tile_preview();
                let d = self.take_drag().unwrap();
                self.show_tile_preview(None);

                if !d.resize && !self.finish_tile_drop(d) {
                    float::drop_on_output(self, d.id);
                }

                if d.consumed {
                    self.set_cursor_shape(Shape::Default as u32);
                    // A repoint without the window drag that just ended.
                    let (x, y) = self.pointer.hover.position;
                    if !self.update_pointer_dnd(0) && !self.drag_motion(x as i32, y as i32) {
                        self.route_pointer(0, true, None);
                    }
                }

                return d.consumed;
            }

            return consumed;
        }

        let Some(s) = self.surfaces.iter().find(|s| {
            Some(&s.obj) == self.pointer.hover.over.as_ref()
                && (s.window.toplevel.is_some() || s.x.window.is_some() && !s.x.floating)
        }) else {
            return false;
        };
        let id = s.id;

        if self.seat.mods[0] == self.seat.binding_mod && matches!(button, 272 | 273) {
            self.pointer.consumed_buttons |= mask;

            if self.drag.is_none() {
                self.start_interactive(id, button, button == 273, true);
            }

            return true;
        }

        // A click focuses any window; a floating one also rises on every click.
        if self.model.floating(id) || self.model.current() != Some(id) {
            if let Some(r) = s.rect {
                self.dirty.add(r);
            }

            self.pointer_focus(id);
            self.arrange();
        }

        self.seat.pressed_button = Some((id, button, self.serial));

        false
    }
}
