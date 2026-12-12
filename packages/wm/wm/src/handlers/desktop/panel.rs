use super::workspace;
use crate::handlers::capture::share::protocol::wm_share_session_v1;
use crate::handlers::*;
use ::wayland_server;
use wayland_protocols::xdg::activation::v1::server::xdg_activation_token_v1;
use wm_core::action::Action;
use wm_core::keymap::{LOCK_COMMAND, POWER_COMMAND};

// Rebuild the bindings when the XML changes (the scanner does not track it).
const _: &[u8] =
    include_bytes!("../../../../../../libs/protocol/panel-protocol/protocols/wm-panel-v1.xml");

mod __interfaces {
    use crate::handlers::capture::share::protocol::__interfaces::*;
    use wayland_protocols::xdg::activation::v1::server::__interfaces::*;
    wayland_scanner::generate_interfaces!(
        "../../../libs/protocol/panel-protocol/protocols/wm-panel-v1.xml"
    );
}

use __interfaces::*;
wayland_scanner::generate_server_code!(
    "../../../libs/protocol/panel-protocol/protocols/wm-panel-v1.xml"
);
use wm_panel_v1::{Mode, Origin, SessionAction, WmPanelV1};

mod icons;

pub(crate) mod capture;
mod color;
mod launch;
mod peek;

#[derive(Default)]
struct Sketch {
    floating: bool,
    windows: Vec<Window>,
}

#[derive(Default)]
struct Window {
    rect: [u32; 4],
    app_id: String,
    focused: bool,
    urgent: bool,
}

impl Sketch {
    fn send(&self, obj: &WmPanelV1, index: usize) {
        obj.workspace(
            index as u32 + 1,
            if self.floating {
                Mode::Floating
            } else {
                Mode::Tiling
            },
        );

        for w in &self.windows {
            let [x, y, width, height] = w.rect;
            obj.window(x, y, width, height, w.app_id.clone(), w.focused.into());

            if w.urgent && obj.version() >= 3 {
                obj.urgent();
            }
        }
    }
}

#[derive(Default)]
pub struct Panel {
    pub dirty: bool,
    pub(super) groups: Vec<workspace::Subscription>,
    clients: Vec<WmPanelV1>,
    icons: std::collections::BTreeMap<u32, icons::WindowIcon>,
    pub(crate) icons_dirty: bool,
    sketches: [Sketch; 10],
    live: capture::Live,
    launches: launch::Launches,
}

impl Panel {
    pub fn output_enter(&mut self, out: &wl_output::WlOutput) {
        for sub in &mut self.groups {
            sub.output_enter(out);
        }
    }
}

impl State {
    fn send_keyboard_layout(&self, obj: &WmPanelV1) {
        if obj.version() < 4 {
            return;
        }

        let (index, name) = self
            .seat
            .keyboard_layouts
            .as_ref()
            .map_or((0, None), |layout| {
                let (index, name) = layout.indicator();

                (index, Some(name.to_owned()))
            });

        if obj.version() >= 5 {
            let switchable = self
                .seat
                .keyboard_layouts
                .as_ref()
                .is_some_and(|layout| layout.switchable());
            obj.keyboard_layout_switchable(u32::from(switchable));
        }

        obj.keyboard_layout(index, name);
    }

    pub(crate) fn broadcast_keyboard_layout(&self) {
        for obj in &self.panel.clients {
            self.send_keyboard_layout(obj);
        }
    }

    pub fn show_panel(&mut self, action: Action) {
        let origin = if action == Action::PanelClock {
            Origin::Clock
        } else {
            Origin::Status
        };

        let target = self.surfaces.iter().find(|surface| {
            surface.mapped
                && surface.layer.is_some()
                && self
                    .panel
                    .clients
                    .iter()
                    .any(|obj| obj.id().same_client_as(&surface.obj.id()))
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

fn normalized(pixel: i32, extent: i32) -> u32 {
    (i64::from(pixel.clamp(0, extent)) * 65535 / i64::from(extent.max(1))) as u32
}

impl State {
    fn refresh_sketch(&mut self, workspace: usize) -> bool {
        let sketch = &mut self.panel.sketches[workspace];
        let floating = self.model.floating_mode(workspace);
        let mut changed = sketch.floating != floating;
        sketch.floating = floating;

        let mut count = 0;

        for (id, model_rect) in self.model.workspace_windows(workspace) {
            let Some(surface) = self.surfaces.iter().find(|surface| surface.id == id) else {
                continue;
            };

            let rect = surface.rect.unwrap_or(model_rect);
            let x = normalized(rect.x, self.w);
            let y = normalized(rect.y, self.h);
            let right = normalized(rect.x.saturating_add(rect.w), self.w);
            let bottom = normalized(rect.y.saturating_add(rect.h), self.h);
            let coordinates = [x, y, right - x, bottom - y];
            let focused = self.focused.as_ref() == Some(&surface.obj);
            let app_id = surface.app_id.as_deref().unwrap_or_default();

            if count == sketch.windows.len() {
                sketch.windows.push(Window::default());
                changed = true;
            }

            let window = &mut sketch.windows[count];
            let urgent = self.activation.is_urgent(id);
            changed |=
                coordinates != window.rect || focused != window.focused || urgent != window.urgent;
            window.urgent = urgent;
            window.rect = coordinates;
            window.focused = focused;

            if app_id != window.app_id {
                app_id.clone_into(&mut window.app_id);
                changed = true;
            }

            count += 1;
        }

        changed |= count != sketch.windows.len();
        sketch.windows.truncate(count);

        changed
    }

    pub fn flush_panel(&mut self) {
        if !std::mem::take(&mut self.panel.dirty) {
            return;
        }

        self.flush_panel_capture();

        if self.panel.clients.is_empty() {
            return;
        }

        let mut changed = false;

        for i in 0..10 {
            if self.refresh_sketch(i) {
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
    display.create_global::<State, WmPanelV1, _>(WmPanelV1::interface().version, ());
}

fn is_trusted_panel(state: &State, client: &Client) -> bool {
    client
        .get_data::<crate::capture::policy::Origin>()
        .is_some_and(|origin| {
            state
                .policy
                .panel_allowed(origin, state.programs.panel_pid())
        })
}

impl wayland_server::GlobalDispatch<WmPanelV1, ()> for State {
    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        client: &Client,
        new: wayland_server::New<WmPanelV1>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        let obj = init.init(new, ());

        if !is_trusted_panel(state, client) {
            return;
        }

        state.flush_panel();

        for i in 0..10 {
            state.refresh_sketch(i);
            state.panel.sketches[i].send(&obj, i);
        }

        obj.done();
        state.send_capture_state(&obj);
        state.send_color_to(&obj);
        state.send_keyboard_layout(&obj);

        if obj.version() >= 6 {
            obj.session_actions(
                state.programs.has_spawn(LOCK_COMMAND).into(),
                state.programs.has_spawn(POWER_COMMAND).into(),
            );
        }

        state.send_panel_icons(&obj);
        state.panel.clients.push(obj);
        state.panel.icons_dirty = true;
    }

    fn can_view(client: Client, _: &()) -> bool {
        crate::handlers::security_context::unrestricted(&client)
    }
}

impl Dispatch<WmPanelV1, ()> for State {
    fn request(
        state: &mut State,
        client: &Client,
        _: &WmPanelV1,
        req: wm_panel_v1::Request,
        _: &(),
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
                state.panel_peek(client, display, toplevel);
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
            wm_panel_v1::Request::SetBrightness { percent } => state.set_brightness(percent),
            wm_panel_v1::Request::SetNightLight { on, kelvin } => {
                state.set_night_light(on != 0, kelvin);
            }
            wm_panel_v1::Request::NextKeyboardLayout => state.next_keyboard_layout(),
            wm_panel_v1::Request::RunSessionAction {
                action: WEnum::Value(action),
            } if !state.session_lock.locked() => {
                let command = match action {
                    SessionAction::Lock => LOCK_COMMAND,
                    SessionAction::Power => POWER_COMMAND,
                };

                let _ = state.programs.spawn(command);
            }
            _ => {}
        }
    }

    fn destroyed(state: &mut State, _: wayland_server::backend::ClientId, obj: &WmPanelV1, _: &()) {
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
