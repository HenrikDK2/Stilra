//! `xdg_activation_v1`: a client passes focus to another window with a token.
//!
//! Tokens are valid while unlocked when the requesting client has keyboard focus
//! on the named surface, or names a current input press serial delivered to that
//! client. Processes the wm starts get a valid token in `XDG_ACTIVATION_TOKEN`.
//! Activating with a valid, fresh token while unlocked focuses the window
//! (switching workspace); anything else marks the window urgent and leaves focus
//! alone.

use crate::handlers::desktop::panel::wm_launch_metadata_v1 as metadata;
use crate::handlers::panel::launch_started;
use crate::handlers::selection::dnd_grab::DndGrabState as _;
use crate::handlers::shell::foreign_toplevel::requests::ForeignRequestState as _;
use crate::handlers::*;
use crate::state::layers::LayersState as _;
use crate::trace::Event;
use crate::trace::protocol::ProtocolEvent;
use crate::user_data::Data;
use std::sync::Mutex;
use wayland_protocols::xdg::activation::v1::server::xdg_activation_token_v1 as token;
use wayland_protocols::xdg::activation::v1::server::xdg_activation_v1 as activation;
use wm_shell_model::activation::TokenRequest;

unbound!(std::sync::Mutex<TokenRequest>);

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, activation::XdgActivationV1, _>(1, Data(()));
    display.create_global::<State, metadata::WmLaunchMetadataV1, _>(1, Data(()));
}

global!(activation::XdgActivationV1);
restricted!(metadata::WmLaunchMetadataV1);

requests!(
    metadata::WmLaunchMetadataV1,
    Data<()>,
    |_state, object, req, _data, _init| {
        if let metadata::Request::SetAppImage { token, path } = req
            && path.len() <= 4096
            && path.first() == Some(&b'/')
            && !path.contains(&0)
            && object.id().same_client_as(&token.id())
            && let Some(data) = token.data::<Data<Mutex<TokenRequest>>>()
            && let Ok(mut request) = data.lock()
            && !request.committed
        {
            request.app_image = Some(path);
        }
    }
);

requests!(
    activation::XdgActivationV1,
    Data<()>,
    |state, _object, req, _data, init| {
        match req {
            activation::Request::GetActivationToken { id } => {
                init.init(id, Data(Mutex::new(TokenRequest::default())));
            }
            activation::Request::Activate { token, surface } => {
                state.activate_with(&token, &surface);
            }
            _ => {}
        }
    }
);

requests!(
    token::XdgActivationTokenV1,
    Data<Mutex<TokenRequest>>,
    |state, object, req, data, _init| {
        let Ok(mut request) = data.lock() else {
            return;
        };

        if request.committed && !matches!(req, token::Request::Destroy) {
            object.post_error(token::Error::AlreadyUsed, "token already committed");
            return;
        }

        match req {
            token::Request::SetSerial { serial, .. } => request.serial = Some(serial),
            token::Request::SetSurface { surface } => request.surface = Some(surface),
            token::Request::SetAppId { app_id } => request.app_id = Some(app_id),
            token::Request::Commit => {
                request.committed = true;
                let valid = state.token_valid(object, &request);
                let client = object.client().map(|client| client.id());
                let name = state.shell.activation.issue_for(valid, client.as_ref());

                if valid && let Some(app_id) = &request.app_id {
                    launch_started(state, app_id, &name, request.app_image.as_deref());
                }

                object.done(name);
            }
            _ => {}
        }
    }
);

pub(crate) trait ActivationState {
    /// The next process the wm starts gets a valid token.
    fn pass_activation_token(&mut self);

    /// Urgency ends when the window gets focus or goes away.
    fn activation_cleanup(&mut self);
}

impl ActivationState for State {
    fn pass_activation_token(&mut self) {
        let token = self.shell.activation.issue(true);
        self.session.programs.set_activation_token(token);
    }

    fn activation_cleanup(&mut self) {
        if self.shell.activation.urgent.is_empty() {
            return;
        }

        let focused = self.focused.as_ref();
        let surfaces = &self.surfaces;
        let before = self.shell.activation.urgent.len();

        // perf-ok: `urgent` holds the few windows demanding attention; an index would cost more.
        self.shell.activation.urgent.retain(|id| {
            surfaces
                .iter()
                .find(|s| s.id == *id)
                .is_some_and(|s| s.obj.is_alive() && Some(&s.obj) != focused)
        });

        self.panel.dirty |= self.shell.activation.urgent.len() != before;
    }
}

trait ActivationStateLocal {
    /// Whether the client of `object` may pass focus on with this request.
    fn token_valid(&self, object: &token::XdgActivationTokenV1, request: &TokenRequest) -> bool;

    fn activate_with(&mut self, name: &str, surface: &wl_surface::WlSurface);
}

impl ActivationStateLocal for State {
    fn token_valid(&self, object: &token::XdgActivationTokenV1, request: &TokenRequest) -> bool {
        if self.session.lock.locked() {
            return false;
        }

        let owns = |surface: Option<&wl_surface::WlSurface>| {
            surface.is_some_and(|surface| surface.id().same_client_as(&object.id()))
        };

        let has_keyboard = owns(self.focused.as_ref());

        if has_keyboard && request.surface.is_some() && request.surface == self.focused {
            return true;
        }

        let Some(serial) = request.serial else {
            return false;
        };

        if !(has_keyboard || owns(self.pointer.hover.over.as_ref())) {
            return false;
        }

        if let Some(surface) = request.surface.as_ref()
            && !owns(Some(surface))
        {
            return false;
        }

        let client_surface = request
            .surface
            .as_ref()
            .or_else(|| self.focused.as_ref().filter(|s| owns(Some(s))))
            .or_else(|| self.pointer.hover.over.as_ref().filter(|s| owns(Some(s))))
            .or_else(|| {
                self.surfaces
                    .iter()
                    .find(|s| owns(Some(&s.obj)))
                    .map(|s| &s.obj)
            });

        client_surface.is_some_and(|surface| self.popup_grab_allowed(surface, serial))
    }

    fn activate_with(&mut self, name: &str, surface: &wl_surface::WlSurface) {
        if self.session.lock.locked() {
            return;
        }

        let Some((id, mapped, app_id)) = self
            .surfaces
            .iter()
            .find(|s| s.obj == *surface && s.window.toplevel.is_some())
            .map(|s| (s.id, s.mapped, s.window.app_id.as_deref()))
        else {
            return;
        };

        // The screenshot overlay keeps focus; a redeemed token still marks urgency.
        let redeemed = self.shell.activation.redeem(name);
        let focus = redeemed && !self.screenshot_overlay_active();

        if focus {
            self.panel.launch_token_used(name, id, mapped, app_id);
            self.shell.activation.set_urgent(id, false);
            self.activate_toplevel(id);
        } else {
            self.shell.activation.set_urgent(id, true);
        }

        self.panel.dirty = true;

        let event = ProtocolEvent::Activation { surface: id, focus };
        self.trace.push(Event::Protocol(event));
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
