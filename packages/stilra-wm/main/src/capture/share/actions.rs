//! Share keybind actions, private mode and app scope requests.

use crate::capture::CaptureLifecycle as _;
use crate::capture::StreamPacing as _;
use crate::capture::share::ShareConfig as _;
use crate::handlers::ShareSessions as _;
use crate::{capture::StopReason, state::State};

use wm_core::action::Action;

/// Scope requests held while the portal starts; autostart bursts stay far below.
const MAX_PENDING_SCOPES: usize = 64;

pub(crate) trait ShareActions {
    /// Apply `share private|stop`.
    fn share_action(&mut self, action: Action);

    /// Turn private mode on or off for every stream; every portal hears the result.
    fn set_private(&mut self, on: bool);

    /// `share stop`: end every portal stream and direct capture session.
    fn stop_all_captures(&mut self);

    fn stop_direct_captures(&mut self);

    /// Ask the portal to move a just-started command into an app scope.
    ///
    /// Escape `label` per systemd unit-name rules before sending. While a
    /// started portal has not sent `ready` yet (startup), requests wait for it;
    /// with no portal running they are dropped.
    fn share_scope_request(&mut self, pid: u32, label: &str);

    /// The portal owns its bus name: send the scope requests that waited for it.
    fn flush_scope_requests(&mut self);
}

impl ShareActions for State {
    fn share_action(&mut self, action: Action) {
        match action {
            Action::SharePrivate => self.set_private(!self.capture.private),
            Action::ShareStop => self.stop_all_captures(),
            _ => {}
        }
    }

    fn set_private(&mut self, on: bool) {
        self.capture.private = on;

        for bind in &self.consent.share.binds {
            bind.private(on.into());
        }

        self.sync_stream_states();
    }

    fn stop_all_captures(&mut self) {
        while let Some(id) = self
            .capture
            .streams
            .iter()
            .find(|stream| stream.purpose != crate::capture::Purpose::Preview)
            .map(|stream| stream.id)
        {
            self.stop_stream(id, StopReason::User);
        }

        self.stop_direct_captures();
    }

    fn stop_direct_captures(&mut self) {
        while let Some(session) = self.capture.sessions.first() {
            let id = session.id;

            if let Some(object) = &session.object {
                object.stopped();
            }

            self.end_capture(id, StopReason::User);
        }

        for mut cursor in self.capture.cursors.drain(..) {
            cursor.report(None);
        }
    }

    fn share_scope_request(&mut self, pid: u32, label: &str) {
        if let Some(bind) = self.ready_bind() {
            bind.scope_request(pid, stilra_desktop::scope::escape(label));
            return;
        }

        let queue = &mut self.consent.share.pending_scopes;

        if self.session.programs.portal_running() && queue.len() < MAX_PENDING_SCOPES {
            queue.push((pid, stilra_desktop::scope::escape(label)));
        }
    }

    fn flush_scope_requests(&mut self) {
        let Some(bind) = self.ready_bind().cloned() else {
            return;
        };

        for (pid, desktop_id) in std::mem::take(&mut self.consent.share.pending_scopes) {
            bind.scope_request(pid, desktop_id);
        }
    }
}
