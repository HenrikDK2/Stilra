//! `zwp_input_method_manager_v2`: the one input method of the seat. It gets the active text
//! field's state and answers with preedit, commit and delete requests that apply on `commit`.

use super::*;
use crate::handlers::seat::input_method::popup::ImePopupRoleState as _;
use crate::user_data::Data;
use wm_capture::policy::access::can_use_method;
use wm_shell_model::input_method::Method;

/// Behaviour of [`State`] for this module.
pub(crate) trait InputMethodMethodState: Sized {
    /// Release a stale registration before offering the slot to another client.
    fn recheck_input_method(&mut self);
}

impl InputMethodMethodState for State {
    /// Release a stale registration before offering the slot to another client.
    fn recheck_input_method(&mut self) {
        let Some(method) = self.ime.method.as_ref() else {
            return;
        };
        if can_use_method(&method.object) {
            return;
        }
        let object = method.object.clone();
        if object.is_alive() {
            object.unavailable();
        }
        self.ime.method_gone(&object);
        self.position_input_popups();
    }
}

restricted!(method_manager::ZwpInputMethodManagerV2);

requests!(
    method_manager::ZwpInputMethodManagerV2,
    Data<()>,
    |state, _manager, request, _data, init| {
        let method_manager::Request::GetInputMethod { input_method, .. } = request else {
            return;
        };

        let object = init.init(input_method, Data(()));

        state.recheck_input_method();
        if !can_use_method(&object)
            || state
                .ime
                .method
                .as_ref()
                .is_some_and(|method| method.object.is_alive())
        {
            object.unavailable();
            return;
        }

        state.ime.method = Some(Method::new(object));
        state.ime_method_bound();
    }
);

impl Dispatch<method_object::ZwpInputMethodV2, Data<()>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &method_object::ZwpInputMethodV2,
        request: method_object::Request,
        _: &Data<()>,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        use method_object::Request::*;

        // The refused second input method never acts; objects it creates must still be
        // initialised, and stay inert: no popup role, no key events.
        state.recheck_input_method();
        if !state.ime.is_method(object) {
            match request {
                GetInputPopupSurface { id, .. } => {
                    init.init(id, Data(()));
                }
                GrabKeyboard { keyboard } => {
                    init.init(keyboard, wm_proto_base::user_data::Data(()));
                }
                _ => {}
            }

            return;
        }

        let Some(method) = state.ime.method.as_mut() else {
            return;
        };

        match request {
            CommitString { text } => method.pending.commit = text,
            SetPreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => {
                method.pending.preedit = text;
                method.pending.preedit_cursor = (cursor_begin, cursor_end);
            }
            DeleteSurroundingText {
                before_length,
                after_length,
            } => method.pending.delete = (before_length, after_length),
            Commit { .. } => state.ime.method_commit(),
            GetInputPopupSurface { id, surface } => state.ime_popup(init, object, id, surface),
            GrabKeyboard { keyboard } => state.ime_grab(init, keyboard),
            _ => {}
        }
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        object: &method_object::ZwpInputMethodV2,
        _: &Data<()>,
    ) {
        state.ime.method_gone(object);
        state.position_input_popups();
    }
}
