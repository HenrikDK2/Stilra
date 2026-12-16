//! `xdg_wm_dialog_v1`: modal dialogs.
//!
//! A modal toplevel with a parent (`xdg_toplevel.set_parent`) floats centered on
//! the parent like any child window, and while it is mapped its parent window
//! is blocked: keyboard focus moves to the dialog and the pointer passes over
//! the parent's surfaces (no enter, motion or button reaches them).
use super::toplevel::Toplevel;
use crate::handlers::*;
use crate::state::Surface;
use std::sync::atomic::Ordering::Relaxed;
use wayland_protocols::xdg::dialog::v1::server::{
    xdg_dialog_v1 as dialog, xdg_wm_dialog_v1 as manager,
};

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::XdgWmDialogV1, _>(1, ());
}

global!(manager::XdgWmDialogV1);

requests!(
    manager::XdgWmDialogV1,
    (),
    |state, object, req, _data, init| {
        let manager::Request::GetXdgDialog { id, toplevel } = req else {
            return;
        };

        init.init(id, toplevel.clone());

        let already = toplevel
            .data::<Toplevel>()
            .is_none_or(|role| role.dialog.swap(true, Relaxed));

        if already {
            object.post_error(
                manager::Error::AlreadyUsed,
                "toplevel already has a dialog object",
            );
        } else if let Some(role) = toplevel.data::<Toplevel>()
            && let Some(s) = state.surfaces.iter_mut().find(|s| s.obj == role.surface)
            && s.float_from_hint(&mut state.model, &state.apps, &mut state.trace)
        {
            state.arrange_after_hint();
        }
    }
);

impl Surface {
    pub(crate) fn is_dialog(&self) -> bool {
        self.top
            .as_ref()
            .and_then(|top| top.data::<Toplevel>())
            .is_some_and(|role| role.dialog.load(Relaxed))
    }
}

requests!(
    dialog::XdgDialogV1,
    xdg_toplevel::XdgToplevel,
    |state, _object, req, toplevel, _init| {
        let modal = match req {
            dialog::Request::SetModal => true,
            dialog::Request::UnsetModal | dialog::Request::Destroy => false,
            _ => return,
        };

        let Some(role) = toplevel.data::<Toplevel>() else {
            return;
        };

        if matches!(req, dialog::Request::Destroy) {
            role.dialog.store(false, Relaxed);
        }

        let Some(surface) = state.surface_mut(&role.surface) else {
            return;
        };

        if std::mem::replace(&mut surface.modal, modal) != modal {
            // The blocked parent loses or regains the keyboard.
            state.arrange();
        }
    }
);

impl State {
    /// The modal dialog blocking window `id`, if any: the innermost mapped
    /// modal child, so nested dialogs block the whole chain.
    pub(crate) fn modal_child(&self, id: u32) -> Option<u32> {
        let mut blocked = id;
        let mut found = None;

        for _ in 0..self.surfaces.len() {
            // perf-ok: one hop per nested modal dialog, depth is a few.
            let child = self
                .surfaces
                .iter()
                .find(|s| s.modal && s.rect.is_some() && s.parent_id == Some(blocked));

            let Some(child) = child else {
                break;
            };

            found = Some(child.id);
            blocked = child.id;
        }

        found
    }

    /// Whether pointer input must skip `surface`: it belongs to a window with
    /// a modal child.
    pub(crate) fn modal_blocks_pointer(&self, surface: &Surface) -> bool {
        if !self.surfaces.iter().any(|s| s.modal && s.mapped) {
            return false;
        }

        self.window_of(surface)
            .is_some_and(|id| self.modal_child(id).is_some())
    }

    /// Window id owning `surface`: itself, or the toplevel its popup or
    /// subsurface chain hangs from.
    fn window_of(&self, surface: &Surface) -> Option<u32> {
        let mut owner = surface;

        for _ in 0..self.surfaces.len() {
            let parent = owner
                .sub
                .as_ref()
                .map(|sub| &sub.parent)
                .or_else(|| owner.popup.as_ref().map(|popup| &popup.parent));

            // perf-ok: one chain per candidate surface, only while a modal dialog is mapped.
            let Some(next) = parent.and_then(|obj| self.surfaces.iter().find(|s| s.obj == *obj))
            else {
                break;
            };

            owner = next;
        }

        owner.focusable_window()
    }
}
