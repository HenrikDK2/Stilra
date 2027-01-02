//! Keeps the clipboard's owner current outside client requests: X11 text and dead owners.
use crate::handlers::selection::data_control::announce_controls;
use crate::handlers::selection::data_control::focus::ClipboardFocusState as _;
use crate::handlers::selection::primary_selection::PrimaryControlState as _;
use crate::state::State;
use wayland_server::Resource;

pub(crate) trait DataDeviceState {
    fn set_x_text(&mut self, text: Option<std::sync::Arc<[u8]>>);

    fn clipboard_cleanup(&mut self, policy_changed: bool);
}

impl DataDeviceState for State {
    fn set_x_text(&mut self, text: Option<std::sync::Arc<[u8]>>) {
        if let Some(old) = self.selection.clipboard.take_wl_source()
            && old.is_alive()
        {
            old.cancelled();
        }

        if let Some(old) = self.selection.clipboard.take_control() {
            old.cancel();
        }

        self.selection.clipboard.set_x_text(text);
        self.clipboard_focus();
        announce_controls(self);
    }

    fn clipboard_cleanup(&mut self, policy_changed: bool) {
        if self.selection.clipboard.is_unused() {
            return;
        }
        // Full executable checks belong on reload and use, never every frame.
        if policy_changed {
            self.selection
                .clipboard
                .controls
                .retain(|device| device.is_alive());
        }
        self.primary_cleanup(policy_changed);
        self.selection.clipboard.devices.retain(Resource::is_alive);

        if self
            .selection
            .clipboard
            .source()
            .is_some_and(|s| !s.is_alive())
        {
            self.selection.clipboard.native_changed = true;
            self.selection.clipboard.set_source(None);
            self.clipboard_focus();
            announce_controls(self);
        }

        if self
            .selection
            .clipboard
            .control()
            .is_some_and(|c| !c.is_alive() || (policy_changed && !c.authorized()))
        {
            self.selection.clipboard.native_changed = true;
            self.selection.clipboard.set_control(None);
            self.clipboard_focus();
            announce_controls(self);
        }
    }
}
