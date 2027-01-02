//! Capture state for `wm_panel_v1`: live sessions, extra viewers, saved grants.
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`. Sessions and viewers go out
//! as one batch (reset, sessions with viewers, done) whenever they change.
//! Grants mirror the portal's `grant` and `grant_removed` requests one by one.

use crate::panel_capture::PanelCaptureLive as _;
use crate::panel_capture_hold::PanelCaptureHold as _;
use crate::panel_hold::PanelHoldState as _;
use stilra_protocols::server::panel::wm_panel_v1;
use wm_capture::trace::Label;
use wm_shell_model::panel::{Grant, Named, Panel, Viewer};
use wm_state::State;

use std::time::Instant;
use wm_panel_v1::{CaptureKind, WmPanelV1};

/// First protocol version with capture events.
const CAPTURE_VERSION: u32 = 2;

/// Source text of a portal session row.
pub fn source_text(label: &Label) -> String {
    match label {
        Label::Output(name) => name.clone(),
        Label::Toplevel(_) => "Window".to_owned(),
        Label::Region(rect) => format!("Region {}×{}", rect.w, rect.h),
    }
}

trait CaptureBatch {
    fn capture_batch(&self, obj: &WmPanelV1, state: &State);
    fn send_viewers(&self, obj: &WmPanelV1, session: u32);
    fn send_grants(&self, obj: &WmPanelV1);
}

impl CaptureBatch for Panel {
    fn capture_batch(&self, obj: &WmPanelV1, state: &State) {
        use wayland_server::Resource;

        obj.capture_reset();

        if obj.version() >= 7 {
            obj.notification_hold(state.notification_hold().into());
        }

        let now = Instant::now();
        let age_ms = |session: u32| {
            self.live
                .started
                .iter()
                .find(|(id, _)| *id == session)
                .map_or(0, |(_, start)| {
                    now.duration_since(*start).as_millis() as u32
                })
        };

        for stream in state.capture.streams.iter().filter(|s| s.traced()) {
            let named = self.live.named.iter().find(|n| n.session == stream.id);
            let (app, source) = named.map_or(("", ""), |n| (&n.app, &n.source));
            let (width, height) = stream.size;

            obj.capture_session(
                stream.id,
                CaptureKind::Portal,
                app.to_owned(),
                source.to_owned(),
                stream.paused.into(),
                width as u32,
                height as u32,
                age_ms(stream.id),
            );

            self.send_viewers(obj, stream.id);
        }

        for session in state
            .capture
            .sessions
            .iter()
            .filter(|session| session.is_sharing())
        {
            obj.capture_session(
                session.id,
                CaptureKind::Direct,
                String::new(),
                String::new(),
                0,
                0,
                0,
                age_ms(session.id),
            );
        }

        obj.capture_done();
    }

    fn send_viewers(&self, obj: &WmPanelV1, session: u32) {
        for viewer in self.live.viewers.iter().filter(|v| v.session == session) {
            obj.capture_viewer(viewer.id, viewer.name.clone());
        }
    }

    fn send_grants(&self, obj: &WmPanelV1) {
        for grant in &self.live.grants {
            obj.grant(
                grant.id.clone(),
                grant.app_key.clone(),
                grant.source_label.clone(),
                grant.persist_mode,
            );
        }
    }
}

pub trait PanelCaptureState {
    /// Sends the current capture state to a client that just bound.
    fn send_capture_state(&self, obj: &WmPanelV1);

    /// Sends the session batch to every panel when sessions or viewers changed.
    fn flush_panel_capture(&mut self);

    /// A portal stream with its app name and source row text started.
    fn panel_stream_started(&mut self, session: u32, app: String, source: String);

    /// A direct capture session began sharing.
    fn panel_session_started(&mut self, session: u32);

    /// A stream's pause state changed.
    fn panel_capture_state_changed(&mut self);

    fn panel_viewer_added(&mut self, session: u32, id: u32, name: String);

    fn panel_viewer_removed(&mut self, session: u32, id: u32);

    /// The portal added or updated a saved permission.
    fn panel_grant(&mut self, id: String, app_key: String, label: String, mode: u32);

    /// The portal removed a saved permission.
    fn panel_grant_removed(&mut self, id: &str);

    /// No portal is connected: its grants are not listed.
    fn panel_grants_clear(&mut self);
}

impl PanelCaptureState for State {
    fn send_capture_state(&self, obj: &WmPanelV1) {
        use wayland_server::Resource;

        if obj.version() < CAPTURE_VERSION {
            return;
        }

        self.panel.capture_batch(obj, self);
        self.panel.send_grants(obj);
    }

    fn flush_panel_capture(&mut self) {
        use wayland_server::Resource;

        if !std::mem::take(&mut self.panel.live.changed) {
            return;
        }

        for obj in &self.panel.clients {
            if obj.version() >= CAPTURE_VERSION {
                self.panel.capture_batch(obj, self);
            }
        }

        self.flush_holders();
    }

    fn panel_stream_started(&mut self, session: u32, app: String, source: String) {
        let was_held = self.notification_hold();
        self.panel.live.started.push((session, Instant::now()));
        self.panel.live.named.push(Named {
            session,
            app,
            source,
        });
        self.panel_capture_changed();
        self.update_notification_hold(was_held);
    }

    fn panel_session_started(&mut self, session: u32) {
        let was_held = self.notification_hold();
        self.panel.live.started.push((session, Instant::now()));
        self.panel_capture_changed();
        self.update_notification_hold(was_held);
    }

    fn panel_capture_state_changed(&mut self) {
        self.panel_capture_changed();
    }

    fn panel_viewer_added(&mut self, session: u32, id: u32, name: String) {
        self.panel.live.viewers.push(Viewer { session, id, name });
        self.panel_capture_changed();
    }

    fn panel_viewer_removed(&mut self, session: u32, id: u32) {
        self.panel
            .live
            .viewers
            .retain(|viewer| !(viewer.session == session && viewer.id == id));
        self.panel_capture_changed();
    }

    fn panel_grant(&mut self, id: String, app_key: String, label: String, mode: u32) {
        use wayland_server::Resource;

        let grants = &mut self.panel.live.grants;
        grants.retain(|grant| grant.id != id);
        grants.push(Grant {
            id,
            app_key,
            source_label: label,
            persist_mode: mode,
        });

        let grant = grants.last().expect("invariant");

        for obj in &self.panel.clients {
            if obj.version() >= CAPTURE_VERSION {
                obj.grant(
                    grant.id.clone(),
                    grant.app_key.clone(),
                    grant.source_label.clone(),
                    grant.persist_mode,
                );
            }
        }
    }

    fn panel_grant_removed(&mut self, id: &str) {
        use wayland_server::Resource;

        self.panel.live.grants.retain(|grant| grant.id != id);

        for obj in &self.panel.clients {
            if obj.version() >= CAPTURE_VERSION {
                obj.grant_removed(id.to_owned());
            }
        }
    }

    fn panel_grants_clear(&mut self) {
        let ids: Vec<String> = self
            .panel
            .live
            .grants
            .iter()
            .map(|grant| grant.id.clone())
            .collect();

        for id in ids {
            self.panel_grant_removed(&id);
        }
    }
}
