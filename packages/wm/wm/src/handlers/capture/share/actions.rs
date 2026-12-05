//! Share keybind actions, private mode and app scope requests.

use super::protocol::wm_share_v1::PickerKind;
use crate::{
    capture::{Purpose, StopReason},
    state::State,
};

use wayland_server::Resource;
use wm_core::action::Action;

/// Scope requests held while the portal starts; autostart bursts stay far below.
const MAX_PENDING_SCOPES: usize = 64;

impl State {
    /// Apply `share switch|private|stop` and `screenshot`.
    pub(crate) fn share_action(&mut self, action: Action) {
        match action {
            Action::ShareSwitch => self.request_switch(),
            Action::SharePrivate => self.set_private(!self.capture.private),
            Action::ShareStop => self.stop_all_captures(),
            Action::Screenshot => {
                if let Some(bind) = self.ready_bind() {
                    bind.picker_request(PickerKind::Screenshot, None);
                }
            }
            _ => {}
        }
    }

    /// Picker in switch mode for the newest switchable session of the portal.
    fn request_switch(&mut self) {
        let Some(bind) = self.ready_bind() else {
            return;
        };

        let client = bind.client().map(|client| client.id());

        let newest = self
            .capture
            .streams
            .iter()
            .rev()
            .find(|stream| {
                Some(&stream.owner) == client.as_ref()
                    && stream.purpose == Purpose::Stream
                    && matches!(
                        stream.source,
                        crate::capture::source::ShareSource::Switchable(_)
                    )
            })
            .map(|stream| &stream.object);

        bind.picker_request(PickerKind::Switch, newest);
    }

    /// Turn private mode on or off for every stream; every portal hears the result.
    pub(crate) fn set_private(&mut self, on: bool) {
        self.capture.private = on;

        for bind in &self.share.binds {
            bind.private(on.into());
        }

        self.sync_stream_states();
    }

    /// `share stop`: end every portal stream and direct capture session.
    pub(crate) fn stop_all_captures(&mut self) {
        while let Some(id) = self.capture.streams.first().map(|stream| stream.id) {
            self.stop_stream(id, StopReason::User);
        }

        self.stop_direct_captures();
    }

    pub(crate) fn stop_direct_captures(&mut self) {
        while let Some(session) = self.capture.sessions.first() {
            let id = session.id;

            if let Some(object) = &session.object {
                object.stopped();
            }

            self.end_capture(id, StopReason::User);
        }
    }

    /// Ask the portal to move a just-started `start` command into an app scope.
    ///
    /// `label` is the `app` label, escaped per systemd unit-name rules. While a
    /// started portal has not sent `ready` yet (startup), requests wait for it;
    /// with no portal running they are dropped.
    pub(crate) fn share_scope_request(&mut self, pid: u32, label: &str) {
        if let Some(bind) = self.ready_bind() {
            bind.scope_request(pid, unit_escape(label));
            return;
        }

        let queue = &mut self.share.pending_scopes;

        if self.programs.portal_running() && queue.len() < MAX_PENDING_SCOPES {
            queue.push((pid, unit_escape(label)));
        }
    }

    /// The portal owns its bus name: send the scope requests that waited for it.
    pub(crate) fn flush_scope_requests(&mut self) {
        let Some(bind) = self.ready_bind().cloned() else {
            return;
        };

        for (pid, desktop_id) in std::mem::take(&mut self.share.pending_scopes) {
            bind.scope_request(pid, desktop_id);
        }
    }
}

/// Escape `text` like `systemd-escape`: keep ASCII letters, digits, `:`, `_` and
/// non-leading `.`; `/` becomes `-`; every other byte becomes `\xNN`.
fn unit_escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());

    for (index, byte) in text.bytes().enumerate() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b':' | b'_' => escaped.push(byte as char),
            b'.' if index > 0 => escaped.push('.'),
            b'/' => escaped.push('-'),
            _ => escaped.push_str(&format!("\\x{byte:02x}")),
        }
    }

    escaped
}
