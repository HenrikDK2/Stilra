//! Keyboard focus: which surface holds it.
use crate::key_delivery::KeyDeliveryState as _;
use wm_links::contracts::SeatInputLockState as _;
use wm_ops_base::profile::surfaces::ProfileSurfacesState as _;
use wm_proto_base::handlers::seat::input_method::SeatInputMethodState as _;
use wm_selection::data_control::focus::ClipboardFocusState as _;
use wm_selection::primary_selection::PrimaryControlState as _;
use wm_shell_proto::xdg_dialog::DialogState as _;
use wm_state::State;
use wm_trace_model::Event;

pub trait FocusStateApi {
    fn change_focus(&mut self, id: Option<u32>);
}

impl FocusStateApi for State {
    fn change_focus(&mut self, id: Option<u32>) {
        // A window with a modal dialog hands its keyboard to the dialog.
        let id = id.map(|id| self.modal_child(id).unwrap_or(id));
        let target = id.and_then(|id| self.surfaces.iter().find(|s| s.id == id));

        if target.map(|s| &s.obj) == self.focused.as_ref() {
            return;
        }

        let next = target.map(|s| s.obj.clone());

        self.consent.share.shortcuts.leaving_focus(next.as_ref());
        self.seat.handlers.recorder.leave();
        self.profile_focus_change(id);
        self.shell.foreign.changed();
        self.panel.dirty = true;
        let x_window = target.and_then(|s| s.x.window);
        self.change_xfocus(x_window);
        self.serial = self.serial.wrapping_add(1);
        wm_input::keyboard::move_focus(
            &mut self.seat.keyboards,
            self.serial,
            self.seat.mods,
            self.focused.as_ref(),
            next.as_ref(),
        );
        self.x.windows_changed = true;
        self.focused = next;
        self.input_lock_focus();
        self.ime_focus();
        self.clipboard_focus();
        self.primary_focus();
        self.trace
            .push(Event::Number("focus", id.unwrap_or(0).into()));
    }
}
