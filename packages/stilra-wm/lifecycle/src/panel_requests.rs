//! The `wm_panel_v1` global and the requests it dispatches.

use crate::Data;
use stilra_protocols::server::panel::wm_panel_v1::{self, Mode, SessionAction, WmPanelV1};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource, WEnum};
use wm_anim::peek::AnimationPeekState as _;
use wm_capture_model::trace::StopReason;
use wm_capture_ops::lifecycle::CaptureLifecycle as _;
use wm_capture_ops::share::ShareConfig as _;
use wm_capture_ops::share::actions::ShareActions as _;
use wm_capture_ops::share::streams::ShareStreams as _;
use wm_capture_proto::share::preview::SharePreviews as _;
use wm_color_ops::color_control::set_brightness;
use wm_color_ops::color_control::set_night_light;
use wm_color_ops::panel_color::PanelColorState as _;
use wm_core_api::action::Action;
use wm_core_api::keymap::{LOCK_COMMAND, POWER_COMMAND};
use wm_input_ops::commands::ActionState as _;
use wm_input_ops::layouts::LayoutState as _;
use wm_links::panel_batch::PanelCaptureState as _;
use wm_links::panel_hold::PanelHoldState as _;
use wm_proto_base::handlers::desktop::panel::flush::PanelRequestState as _;
use wm_proto_base::handlers::desktop::panel::icons::send_panel_icons;
use wm_proto_base::handlers::desktop::panel::keyboard::PanelKeyboardState as _;
use wm_proto_base::handlers::desktop::panel::primary::PanelPrimaryState as _;
use wm_proto_base::handlers::desktop::panel::sketch::{refresh_sketch, surface_indices};
use wm_proto_base::handlers::desktop::trust::is_trusted_panel;
use wm_shell_proto::peek::{panel_peek, toplevel_key};
use wm_state::State;

/// What the panel's capture rows and saved permissions ask of the capture side.
trait PanelStops {
    /// Panel Stop on one session row.
    fn panel_stop_capture(&mut self, session: u32);

    /// Panel Stop on an Other viewer row: the portal unlinks it.
    fn panel_stop_viewer(&mut self, session: u32, viewer: u32);

    /// Panel Revoke on a saved permission: the portal deletes it.
    fn panel_revoke_grant(&mut self, id: String);
}

impl PanelStops for State {
    fn panel_stop_capture(&mut self, session: u32) {
        if self
            .capture
            .streams
            .iter()
            .any(|stream| stream.id == session)
        {
            self.stop_stream(session, StopReason::User);
        } else if let Some(found) = self.capture.sessions.iter().find(|s| s.id == session) {
            if let Some(object) = &found.object {
                object.stopped();
            }

            self.end_capture(session, StopReason::User);
        }
    }

    fn panel_stop_viewer(&mut self, session: u32, viewer: u32) {
        if let Some(stream) = self.capture.stream_mut(session) {
            stream.object.stop_viewer(viewer);
        }
    }

    fn panel_revoke_grant(&mut self, id: String) {
        if let Some(bind) = self.ready_bind() {
            bind.revoke_grant(id);
        }
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, WmPanelV1, _>(WmPanelV1::interface().version, Data(()));
}

impl wayland_server::GlobalDispatch<WmPanelV1, Data<()>> for State {
    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        client: &Client,
        new: wayland_server::New<WmPanelV1>,
        _: &Data<()>,
        init: &mut DataInit<'_, Self>,
    ) {
        let obj = init.init(new, Data(()));

        if !is_trusted_panel(state, client) {
            state.bind_holder(client, obj);

            return;
        }

        state.flush_panel();

        let surfaces = surface_indices(state);

        for i in 0..10 {
            refresh_sketch(state, i, &surfaces);
            state.panel.sketches[i].send(&obj, i);
        }

        obj.done();
        state.send_capture_state(&obj);
        state.send_color_to(&obj);
        state.send_keyboard_layout(&obj);

        if obj.version() >= 6 {
            obj.session_actions(
                state.session.programs.has_spawn(LOCK_COMMAND).into(),
                state.session.programs.has_spawn(POWER_COMMAND).into(),
            );
        }

        state.send_primary_output(&obj);
        state.send_focused_output(&obj);
        send_panel_icons(state, &obj);
        state.panel.clients.push(obj);
        state.panel.icons_dirty = true;
    }

    fn can_view(client: Client, _: &Data<()>) -> bool {
        wm_dispatch_base::security_context::unrestricted(&client)
    }
}

impl Dispatch<WmPanelV1, Data<()>> for State {
    fn request(
        state: &mut State,
        client: &Client,
        _: &WmPanelV1,
        req: wm_panel_v1::Request,
        _: &Data<()>,
        display: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        // The global is bound by any unsandboxed client; only the launched panel may act.
        let trusted = is_trusted_panel(state, client);

        // Preview creates a session object that must be initialised even when refused, so it
        // always reaches `preview_window`: that admits only the launched panel and stops every
        // other session at once.
        if !trusted && !matches!(req, wm_panel_v1::Request::Preview { .. }) {
            return;
        }

        match req {
            wm_panel_v1::Request::Preview {
                toplevel,
                max_width,
                max_height,
                session,
            } => {
                state.preview_window(
                    client,
                    toplevel_key(client, display, toplevel),
                    (max_width, max_height),
                    session,
                    init,
                );
            }
            wm_panel_v1::Request::Peek { toplevel } => {
                panel_peek(state, client, display, toplevel);
            }
            wm_panel_v1::Request::SetMode {
                workspace: n,
                mode: WEnum::Value(mode),
            } if (1..=10).contains(&n) => {
                state.execute(Action::WorkspaceMode {
                    workspace: (n - 1) as usize,
                    floating: mode == Mode::Floating,
                });
            }
            wm_panel_v1::Request::StopCapture { session } => state.panel_stop_capture(session),
            wm_panel_v1::Request::StopAllCaptures => state.stop_all_captures(),
            wm_panel_v1::Request::StopViewer { session, viewer } => {
                state.panel_stop_viewer(session, viewer);
            }
            wm_panel_v1::Request::RevokeGrant { id } => state.panel_revoke_grant(id),
            wm_panel_v1::Request::SetBrightness { percent } => set_brightness(state, percent),
            wm_panel_v1::Request::SetNightLight { on, kelvin } => {
                set_night_light(state, on != 0, kelvin);
            }
            wm_panel_v1::Request::NextKeyboardLayout => state.next_keyboard_layout(),
            wm_panel_v1::Request::RunSessionAction {
                action: WEnum::Value(action),
            } if !state.session.lock.locked() => {
                let command = match action {
                    SessionAction::Lock => LOCK_COMMAND,
                    SessionAction::Power => POWER_COMMAND,
                    _ => return,
                };

                state.session.programs.spawn(command).ok();
            }
            _ => {}
        }
    }

    fn destroyed(
        state: &mut State,
        _: wayland_server::backend::ClientId,
        obj: &WmPanelV1,
        _: &Data<()>,
    ) {
        state.panel.forget_holder(obj);
        let was_registered = state.panel.clients.iter().any(|client| client == obj);
        state.panel.clients.retain(|client| client != obj);

        if was_registered {
            state.peek_window(None);

            if state.panel.clients.is_empty() {
                state.panel.sketches = Default::default();
                state.panel.icons.clear();
            }
        }
    }
}
