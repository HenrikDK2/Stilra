use super::workspace::Announce;
use crate::capture::share::ShareActions as _;
use crate::handlers::desktop::panel::capture::PanelCaptureState as _;
use crate::handlers::desktop::panel::hold::PanelHoldState as _;
use crate::handlers::desktop::panel::keyboard::PanelKeyboardState as _;
use crate::handlers::desktop::panel::primary::PanelPrimaryState as _;
use crate::handlers::*;
use crate::input::commands::ActionState as _;
use crate::input::layouts::LayoutState as _;
use crate::render::animation::peek::AnimationPeekState as _;
use crate::render::color_control::set_brightness;
use crate::render::color_control::set_night_light;
use crate::render::panel_color::PanelColorState as _;
use crate::state::arrange::ArrangeState as _;
use crate::user_data::Data;
use ::wayland_server;
use wm_core::action::Action;
use wm_core::keymap::LOCK_COMMAND;
use wm_core::keymap::POWER_COMMAND;

pub(crate) use stilra_protocols::server::panel::*;
use wm_panel_v1::Mode;
use wm_panel_v1::Origin;
use wm_panel_v1::SessionAction;
use wm_panel_v1::WmPanelV1;

mod icons;

pub(crate) mod capture;
pub(crate) mod hold;
pub(crate) mod keyboard;
mod launch;
mod peek;
pub(crate) mod primary;
mod sketch;
pub(crate) use icons::flush_panel_icons;
use icons::send_panel_icons;
pub(crate) use launch::launch_started;
use peek::panel_peek;
use sketch::refresh_sketch;
use sketch::surface_indices;

pub(crate) use wm_shell_model::panel::Panel;

pub(crate) trait PanelOutputs {
    fn output_enter(&mut self, out: &wl_output::WlOutput);
}

impl PanelOutputs for Panel {
    fn output_enter(&mut self, out: &wl_output::WlOutput) {
        for sub in &mut self.groups {
            sub.output_enter(out);
        }
    }
}

pub(crate) trait PanelState {
    fn show_panel(&mut self, action: Action);
}

impl PanelState for State {
    fn show_panel(&mut self, action: Action) {
        let origin = if action == Action::PanelClock {
            Origin::Clock
        } else {
            Origin::Status
        };

        let outputs = &self.outputs;
        let output = |index: usize| outputs.get(index).map(|output| output.id);
        let wanted = [
            output(self.model.focused_monitor()),
            output(self.displays.monitors.primary(outputs)),
        ];
        let panels = self.surfaces.iter().filter(|surface| {
            surface.mapped
                && surface.layer_shell.role.is_some()
                && self
                    .panel
                    .clients
                    .iter()
                    .any(|obj| obj.id().same_client_as(&surface.obj.id()))
        });
        // The focused monitor's panel, else the primary one's.
        let target = panels.min_by_key(|surface| {
            wanted
                .iter()
                .position(|output| *output == Some(surface.layer_shell.output))
                .unwrap_or(wanted.len())
        });

        if let Some(target) = target
            && self.demand_focus != Some(target.id)
        {
            self.demand_focus = Some(target.id);
            self.arrange();
        }

        for obj in &self.panel.clients {
            obj.show(origin);
        }
    }
}

pub(crate) trait PanelRequestState {
    fn flush_panel(&mut self);
}

impl PanelRequestState for State {
    fn flush_panel(&mut self) {
        if !std::mem::take(&mut self.panel.dirty) {
            return;
        }

        self.flush_panel_capture();

        if self.panel.clients.is_empty() {
            return;
        }

        let mut changed = false;
        let surfaces = surface_indices(self);

        for i in 0..10 {
            if refresh_sketch(self, i, &surfaces) {
                for obj in &self.panel.clients {
                    self.panel.sketches[i].send(obj, i);
                }

                changed = true;
            }
        }

        if changed {
            for obj in &self.panel.clients {
                obj.done();
            }
        }
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, WmPanelV1, _>(WmPanelV1::interface().version, Data(()));
}

pub(crate) fn is_trusted_panel(state: &State, client: &Client) -> bool {
    client
        .get_data::<crate::capture::policy::Origin>()
        .is_some_and(|origin| {
            state
                .consent
                .policy
                .panel_allowed(origin, state.session.programs.panel_pid())
        })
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
        crate::handlers::security_context::unrestricted(&client)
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
                    (client, display),
                    toplevel,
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

                let _ = state.session.programs.spawn(command);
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
