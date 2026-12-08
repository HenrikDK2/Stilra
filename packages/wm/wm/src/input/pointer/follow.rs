//! Focus follows mouse: real pointer motion moves keyboard focus to the
//! window under the pointer. The hit test is the one `route_pointer` already
//! ran for `wl_pointer.enter`; this module only decides what to do with it.

use crate::state::{State, Surface};
use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::KeyboardInteractivity;

/// Focus-follows-mouse state kept in `State`.
pub(crate) struct PointerFocus {
    /// `focus-follows-mouse` setting.
    pub(crate) follows_mouse: bool,
    /// Pointer buttons currently pressed; focus stays put while any is held.
    pub(crate) buttons_held: u32,
}

impl Default for PointerFocus {
    fn default() -> Self {
        Self {
            follows_mouse: true,
            buttons_held: 0,
        }
    }
}

impl Surface {
    /// Window id when this surface is a toplevel a hover may focus. Popups,
    /// layer surfaces and X11 override-redirect windows are not.
    pub(crate) fn focusable_window(&self) -> Option<u32> {
        let is_window = self.top.is_some() || self.xwindow.is_some() && !self.xfloating;

        is_window.then_some(self.id)
    }
}

impl State {
    /// Called on every real motion event with the window under the pointer.
    /// The common case, pointer inside the focused window, costs one compare.
    pub(super) fn focus_hovered(&mut self, hovered: Option<u32>) {
        let Some(id) = hovered else {
            return;
        };

        if !self.pointer_focus.follows_mouse || self.model.current() == Some(id) {
            return;
        }

        if self.focus_locked() {
            return;
        }

        self.focus_by_pointer();
        self.model.focus(id);
        self.arrange();
    }

    /// Moves keyboard focus to the output under the pointer once it crossed
    /// onto another one. A single output returns at once.
    pub(super) fn follow_output(&mut self, position: (f64, f64)) {
        if self.outputs.len() < 2 {
            return;
        }

        // Cursor images follow the scale of the output under the pointer.
        self.follow_cursor_scale();

        let index = self.output_at(position);

        if index == self.model.focused_monitor() || self.focus_locked() {
            return;
        }

        self.model.focus_monitor(index);
        let text = format!("output-focus {}", self.outputs[index].name);
        self.trace.push(crate::trace::Event::Text(text.into()));
        self.arrange();
    }

    /// Focus must stay put during drags and held buttons, under a popup grab
    /// and while an exclusive-keyboard layer surface (launcher, lock) is up.
    pub(crate) fn focus_locked(&self) -> bool {
        if self.pointer_focus.buttons_held > 0 || self.drag.is_some() {
            return true;
        }

        self.surfaces.iter().any(|s| {
            let exclusive_layer = s.mapped
                && s.layer.is_some()
                && s.layer_layout.keyboard == KeyboardInteractivity::Exclusive;
            let popup_grab =
                s.rect.is_some() && s.popup.as_ref().is_some_and(|p| p.grabbed && !p.dismissed);

            exclusive_layer || popup_grab
        })
    }
}
