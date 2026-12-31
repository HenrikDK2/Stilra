//! `xdg_activation_v1`: a client passes focus to another window with a token.
//!
//! Tokens are valid while unlocked when the requesting client has keyboard focus
//! on the named surface, or names a current input press serial delivered to that
//! client. Processes the wm starts get a valid token in `XDG_ACTIVATION_TOKEN`.
//! Activating with a valid, fresh token while unlocked focuses the window
//! (switching workspace); anything else marks the window urgent and leaves focus
//! alone.

use crate::handlers::desktop::panel::wm_launch_metadata_v1 as metadata;
use crate::handlers::user_data::Data;
use crate::handlers::*;
use crate::trace::Event;
use crate::trace::protocol::ProtocolEvent;
use std::hash::{BuildHasher, RandomState};
use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path, sync::Mutex};
use wayland_protocols::xdg::activation::v1::server::{
    xdg_activation_token_v1 as token, xdg_activation_v1 as activation,
};
use wayland_server::backend::ClientId;

/// How long a token stays fresh, before `WM_TEST_TIME_SCALE`.
const LIFETIME_NS: u64 = 10_000_000_000;

/// Tokens the compositor issued for processes it starts; older ones are forgotten.
const KEPT_TOKENS: usize = 32;

/// Live tokens one client may hold; its older ones are forgotten.
const CLIENT_TOKENS: usize = 8;

/// What a client set on a token before `commit`.
#[derive(Default)]
pub struct TokenRequest {
    app_id: Option<String>,
    app_image: Option<Vec<u8>>,
    serial: Option<u32>,
    surface: Option<wl_surface::WlSurface>,
    committed: bool,
}

unbound!(std::sync::Mutex<TokenRequest>);

struct Issued {
    name: String,
    valid: bool,
    issued_ns: u64,
    /// The client that asked for it; `None` for tokens the compositor issued itself, which
    /// clients' tokens never push out.
    owner: Option<u64>,
}

/// Issued tokens and windows waiting for attention.
pub struct Activation {
    issued: Vec<Issued>,
    keys: RandomState,
    count: u64,
    lifetime_ns: u64,
    /// Toplevel surface ids marked urgent; cleared when focused or gone.
    urgent: Vec<u32>,
}

impl Default for Activation {
    fn default() -> Self {
        Self {
            issued: Vec::new(),
            keys: RandomState::new(),
            count: 0,
            lifetime_ns: LIFETIME_NS,
            urgent: Vec::new(),
        }
    }
}

impl Activation {
    /// Shorten the token lifetime for tests (`WM_TEST_TIME_SCALE`).
    pub fn set_time_scale(&mut self, scale: u32) {
        self.lifetime_ns = LIFETIME_NS / u64::from(scale.max(1));
    }

    /// Whether toplevel surface `id` waits for attention.
    pub fn is_urgent(&self, id: u32) -> bool {
        self.urgent.contains(&id)
    }

    /// Marks or unmarks toplevel surface `id`; true when that changed anything.
    pub fn set_urgent(&mut self, id: u32, urgent: bool) -> bool {
        let known = self.urgent.contains(&id);

        match (urgent, known) {
            (true, false) => self.urgent.push(id),
            (false, true) => self.urgent.retain(|marked| *marked != id),
            _ => return false,
        }

        true
    }

    /// A new unguessable token name for a process the compositor starts.
    pub fn issue(&mut self, valid: bool) -> String {
        self.issue_for(valid, None)
    }

    /// A token for `client`'s request, or the compositor's own when it is `None`.
    pub fn issue_for(&mut self, valid: bool, client: Option<&ClientId>) -> String {
        let owner = client.map(|client| self.keys.hash_one(client));
        self.issue_owned(valid, owner)
    }

    fn issue_owned(&mut self, valid: bool, owner: Option<u64>) -> String {
        self.count += 1;

        let now = stilra_sys::time::monotonic_ns();
        let secret = self.keys.hash_one((self.count, now));
        let name = format!("wm-{secret:016x}-{}", self.count);
        let lifetime = self.lifetime_ns;
        self.issued
            .retain(|issued| now.saturating_sub(issued.issued_ns) <= lifetime);

        let kept = if owner.is_some() {
            CLIENT_TOKENS
        } else {
            KEPT_TOKENS
        };
        let same = |issued: &Issued| issued.owner == owner;

        let held = self.issued.iter().filter(|i| same(i)).count();

        if held >= kept
            && let Some(oldest) = self.issued.iter().position(same)
        {
            self.issued.remove(oldest);
        }

        self.issued.push(Issued {
            name: name.clone(),
            valid,
            issued_ns: now,
            owner,
        });

        name
    }

    /// Use up token `name`; true when it was valid and is still fresh.
    fn redeem(&mut self, name: &str) -> bool {
        let Some(index) = self.issued.iter().position(|issued| issued.name == name) else {
            return false;
        };

        let issued = self.issued.remove(index);
        let age = stilra_sys::time::monotonic_ns().saturating_sub(issued.issued_ns);

        issued.valid && age <= self.lifetime_ns
    }
}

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
            && stilra_desktop::is_app_image(Path::new(OsStr::from_bytes(&path)))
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
                    state.launch_started(app_id, &name, request.app_image.as_deref());
                }

                object.done(name);
            }
            _ => {}
        }
    }
);

impl State {
    /// Whether the client of `object` may pass focus on with this request.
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

    /// The next process the wm starts gets a valid token.
    pub(crate) fn pass_activation_token(&mut self) {
        let token = self.shell.activation.issue(true);
        self.session.programs.set_activation_token(token);
    }

    /// Urgency ends when the window gets focus or goes away.
    pub(crate) fn activation_cleanup(&mut self) {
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

#[cfg(feature = "unit-tests")]
mod tests;
