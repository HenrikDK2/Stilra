//! `zwp_input_method_manager_v2`: the one input method of the seat. It gets the active text
//! field's state and answers with preedit, commit and delete requests that apply on `commit`.

use super::*;
use crate::handlers::user_data::Data;

/// What the input method asked for since its last `commit`.
#[derive(Default)]
pub(super) struct Pending {
    commit: String,
    preedit: String,
    preedit_cursor: (i32, i32),
    /// Bytes to delete before and after the cursor.
    delete: (u32, u32),
}

impl Pending {
    pub(super) fn clear(&mut self) {
        self.commit.clear();
        self.preedit.clear();
        self.preedit_cursor = (0, 0);
        self.delete = (0, 0);
    }
}

pub(super) struct Method {
    pub(super) object: method_object::ZwpInputMethodV2,
    /// `done` events sent: the serial the input method echoes in `commit`.
    pub(super) done: u32,
    pending: Pending,
}

impl Method {
    fn new(object: method_object::ZwpInputMethodV2) -> Self {
        Self {
            object,
            done: 0,
            pending: Pending::default(),
        }
    }

    pub(super) fn send_done(&mut self) {
        self.done = self.done.wrapping_add(1);
        self.object.done();
    }

    /// The text field changed or lost the input method: start the next round clean.
    pub(super) fn reset(&mut self) {
        self.pending.clear();
    }
}

impl InputMethod {
    /// Sends the pending preedit, commit and delete to the active text field.
    ///
    /// The protocol order is fixed: preedit replaces the old one, delete and commit edit the
    /// text, `done` makes the text field apply all of it at once. Absent parts are sent
    /// empty so a vanished preedit is cleared.
    pub(super) fn method_commit(&mut self) {
        let Some(method) = self.method.as_mut() else {
            return;
        };

        let pending = &mut method.pending;
        let input = self.active.as_ref().and_then(|active| {
            self.text_inputs
                .iter()
                .find(|input| input.object == *active)
        });

        if let Some(input) = input.filter(|input| input.object.is_alive()) {
            let object = &input.object;
            let (begin, end) = clamp_preedit_cursor(
                &pending.preedit,
                pending.preedit_cursor.0,
                pending.preedit_cursor.1,
            );
            let preedit = (!pending.preedit.is_empty()).then(|| pending.preedit.clone());
            let commit = (!pending.commit.is_empty()).then(|| pending.commit.clone());
            object.preedit_string(preedit, begin, end);
            object.commit_string(commit);
            object.delete_surrounding_text(pending.delete.0, pending.delete.1);
            object.done(input.commits);
        }

        pending.clear();
    }

    pub(super) fn is_method(&self, object: &method_object::ZwpInputMethodV2) -> bool {
        self.method
            .as_ref()
            .is_some_and(|method| method.object == *object)
    }

    /// Whether this resource belongs to the input method's client (its virtual keyboard).
    pub(super) fn is_method_client(&self, id: &wayland_server::backend::ObjectId) -> bool {
        self.method
            .as_ref()
            .is_some_and(|method| method.object.id().same_client_as(id))
    }
}

impl State {
    /// Release a stale registration before offering the slot to another client.
    pub(crate) fn recheck_input_method(&mut self) {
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
                    init.init(keyboard, Data(()));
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
