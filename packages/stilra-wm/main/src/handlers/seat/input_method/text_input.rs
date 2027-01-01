//! `zwp_text_input_manager_v3` requests; the double-buffered state lives in `wm-shell-model`.

use super::*;
use crate::user_data::Data;
use crate::window_management::window::WindowSurface as _;
use wm_shell_model::input_method::TextInput;

global!(ti_manager::ZwpTextInputManagerV3);

requests!(
    ti_manager::ZwpTextInputManagerV3,
    Data<()>,
    |state, _manager, request, _data, init| {
        if let ti_manager::Request::GetTextInput { id, .. } = request {
            let object = init.init(id, Data(()));
            state.ime.text_inputs.push(TextInput::new(object));

            // A role can die during dispatch, before cleanup moves keyboard focus.
            if state.focused.as_ref().is_some_and(|focused| {
                state
                    .surfaces
                    .iter()
                    .any(|surface| surface.obj == *focused && !surface.gone())
            }) {
                state.ime_focus();
            }
        }
    }
);

impl Dispatch<ti::ZwpTextInputV3, Data<()>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &ti::ZwpTextInputV3,
        request: ti::Request,
        _: &Data<()>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let Some(input) = state
            .ime
            .text_inputs
            .iter_mut()
            .find(|input| input.object == *object)
        else {
            return;
        };

        if input.request(request) {
            state.ime_text_input_commit(object);
        }
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        object: &ti::ZwpTextInputV3,
        _: &Data<()>,
    ) {
        state.ime.text_input_gone(object);
        state.position_input_popups();
    }
}
