//! `xdg_wm_dialog_v1`: modal dialogs.
//!
//! A modal toplevel with a parent (`xdg_toplevel.set_parent`) floats centered on
//! the parent like any child window, and while it is mapped its parent window
//! is blocked: keyboard focus moves to the dialog and the pointer passes over
//! the parent's surfaces (no enter, motion or button reaches them).
use super::toplevel::Toplevel;
use crate::handlers::*;
use crate::input::pointer::follow::PointerFollowSurface as _;
use crate::input::pointer::hit::PointerHitState as _;
use crate::state::access::AccessState as _;
use crate::state::{Surface, SurfaceIndex, check_nesting};
use crate::user_data::Data;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::window::WindowSurface as _;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering::Relaxed;
use wayland_protocols::xdg::dialog::v1::server::{
    xdg_dialog_v1 as dialog, xdg_wm_dialog_v1 as manager,
};
use wm_surface_model::roles::Dialog;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::XdgWmDialogV1, _>(1, Data(()));
}

global!(manager::XdgWmDialogV1);

requests!(
    manager::XdgWmDialogV1,
    Data<()>,
    |state, object, req, _data, init| {
        let manager::Request::GetXdgDialog { id, toplevel } = req else {
            return;
        };

        init.init(id, Data(toplevel.clone()));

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
        {
            s.window.dialog = Dialog::Plain;
            if s.float_from_hint(&mut state.model, &state.style.apps, &mut state.trace) {
                state.arrange_after_hint();
            }
        }
    }
);

requests!(
    dialog::XdgDialogV1,
    Data<xdg_toplevel::XdgToplevel>,
    |state, _object, req, toplevel, _init| {
        let dialog = match req {
            dialog::Request::SetModal => Dialog::Modal,
            dialog::Request::UnsetModal => Dialog::Plain,
            dialog::Request::Destroy => Dialog::None,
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

        // A dialog object outliving its toplevel must not touch the surface's next one.
        if surface.window.toplevel.as_ref() != Some(toplevel) {
            return;
        }

        let old = std::mem::replace(&mut surface.window.dialog, dialog);
        if (old == Dialog::Modal) != (dialog == Dialog::Modal) {
            state.invalidate_hit_cache();
            // The blocked parent loses or regains the keyboard.
            state.arrange();
        }
    }
);

pub(crate) trait DialogState {
    /// Whether `parent` may become window `child`'s parent: no cycle, and no chain of
    /// child windows too deep to walk.
    fn parent_allowed(&self, child: u32, parent: u32) -> bool;

    /// The modal dialog blocking window `id`, if any: the innermost mapped
    /// modal child, so nested dialogs block the whole chain.
    fn modal_child(&self, id: u32) -> Option<u32>;

    /// What a pointer must pass over while a modal dialog is mapped; `None` without one.
    fn modal_blocks(&self) -> Option<ModalBlocks>;
}

impl DialogState for State {
    fn parent_allowed(&self, child: u32, parent: u32) -> bool {
        check_nesting(
            &self.surfaces,
            child,
            parent,
            |s| s.id,
            |s| s.window.parent_id,
        )
        .is_ok()
    }

    fn modal_child(&self, id: u32) -> Option<u32> {
        let mut dialogs = HashMap::new();
        for (window, dialog) in self.blocking_dialogs() {
            dialogs.entry(window).or_insert(dialog);
        }

        let mut found = None;

        while let Some(&dialog) = dialogs.get(&found.unwrap_or(id)) {
            if dialog == id {
                break;
            }
            found = Some(dialog);
        }

        found
    }

    fn modal_blocks(&self) -> Option<ModalBlocks> {
        self.surfaces
            .iter()
            .any(|s| s.window.dialog == Dialog::Modal && s.mapped)
            .then(|| ModalBlocks {
                windows: self.blocking_dialogs().map(|(window, _)| window).collect(),
                parents: SurfaceIndex::build(&self.surfaces),
            })
    }
}

trait DialogStateLocal {
    /// Mapped modal dialogs with the window each one blocks.
    fn blocking_dialogs(&self) -> impl Iterator<Item = (u32, u32)>;
}

impl DialogStateLocal for State {
    fn blocking_dialogs(&self) -> impl Iterator<Item = (u32, u32)> {
        self.surfaces
            .iter()
            .filter(|s| s.window.dialog == Dialog::Modal && s.rect.is_some())
            .filter_map(|s| Some((s.window.parent_id?, s.id)))
    }
}

/// Windows blocked by a modal dialog, resolved once for a whole hit test.
pub(crate) struct ModalBlocks {
    windows: HashSet<u32>,
    parents: SurfaceIndex,
}

impl ModalBlocks {
    /// Whether pointer input must skip surface `index`: the window it, or the
    /// popup or subsurface chain it hangs from, belongs to has a modal child.
    pub(crate) fn blocks(&self, surfaces: &[Surface], index: usize) -> bool {
        surfaces[self.parents.root(surfaces, index)]
            .focusable_window()
            .is_some_and(|window| self.windows.contains(&window))
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn cyclic_parent_id_is_detected_and_modal_child_terminates() {
    let mut scene = crate::testing::scene::Scene::new(1);
    let a = scene.surface(0, 4);
    let b = scene.surface(0, 4);
    let id_a = scene.state.surfaces[a].id;
    let id_b = scene.state.surfaces[b].id;

    assert!(!scene.state.parent_allowed(id_a, id_a));
    scene.state.surfaces[b].window.parent_id = Some(id_a);
    assert!(!scene.state.parent_allowed(id_a, id_b));
    assert!(scene.state.parent_allowed(id_b, id_a));

    // Even if a cycle is injected directly, modal_child never returns self.
    scene.state.surfaces[a].window.parent_id = Some(id_b);
    scene.state.surfaces[a].window.dialog = Dialog::Modal;
    scene.state.surfaces[b].window.dialog = Dialog::Modal;
    scene.state.surfaces[a].rect = Some(wm_core::layout::Rect::new(0, 0, 10, 10));
    scene.state.surfaces[b].rect = Some(wm_core::layout::Rect::new(0, 0, 10, 10));
    assert_eq!(scene.state.modal_child(id_a), Some(id_b));
}

#[cfg(feature = "unit-tests")]
mod tests;
