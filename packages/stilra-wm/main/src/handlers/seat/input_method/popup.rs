//! `zwp_input_popup_surface_v2`: the candidate window of the input method. It shows next to
//! the text field's cursor rectangle while the input method is active, below it when there
//! is room, else above it, and always inside the output.

use super::*;
use crate::handlers::cleanup::LifecycleCleanupState as _;
use crate::handlers::role::RoleState as _;
use crate::window_management::lifecycle::LifecycleState as _;

use wm_shell_model::input_method::PopupRole;

/// Gives a surface the input method's popup role.
pub(super) trait ImePopupRoleState {
    fn ime_popup(
        &mut self,
        init: &mut DataInit<'_, State>,
        method: &method_object::ZwpInputMethodV2,
        id: New<popup_object::ZwpInputPopupSurfaceV2>,
        surface: wl_surface::WlSurface,
    );
}

impl ImePopupRoleState for State {
    fn ime_popup(
        &mut self,
        init: &mut DataInit<'_, State>,
        method: &method_object::ZwpInputMethodV2,
        id: New<popup_object::ZwpInputPopupSurfaceV2>,
        surface: wl_surface::WlSurface,
    ) {
        let role = init.init(id, Data(()));

        if self.role_taken(&surface) {
            role.post_error(0u32, "surface already has a role");
            return;
        }

        let Some(target) = self.reset_for_role(&surface) else {
            role.post_error(0u32, "missing surface");
            return;
        };

        // Popups draw above windows and layer surfaces.
        target.order.layer = 2;
        target.popups.input_method = Some(PopupRole {
            method: method.clone(),
            role,
            sent: None,
        });
    }
}

tracked_requests!(popup_object::ZwpInputPopupSurfaceV2);
