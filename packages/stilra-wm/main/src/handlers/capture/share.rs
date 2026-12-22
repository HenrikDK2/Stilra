//! `wm_share_v1`: the private screen sharing protocol of the wm-spawned portal.
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`. Only the portal's private
//! connection sees the global. Sources and sessions map onto `capture/`
//! streams; `session.rs` owns sessions and pools, `picker.rs` the picker feed,
//! `actions.rs` the share keybinds and scope requests.

use crate::capture::source::ShareSource;
use crate::handlers::*;
use std::sync::atomic::{AtomicBool, Ordering};
use wm_core::config::{Remember, ResizeMode, ShareSettings, StreamSize};

mod actions;
pub(crate) mod consent;
mod picker;
mod pool;
pub(crate) mod preview;
mod session;
mod shortcuts;

pub(crate) use session::negotiate;
mod sources;

/// `wm_share_v1` server bindings (generated in `stilra-protocols`).
pub(crate) use stilra_protocols::server::share as protocol;

use protocol::{
    wm_share_source_v1::WmShareSourceV1,
    wm_share_v1::{self as manager, WmShareV1},
};

/// Cursor modes wm produces: no cursor, drawn into the pixels, or sent as metadata.
const CURSOR_MODES: u32 = manager::CursorMode::Hidden as u32
    | manager::CursorMode::Embedded as u32
    | manager::CursorMode::Metadata as u32;

/// Buffer memory wm allocates: memfd always, udmabuf dma-bufs over it while `/dev/udmabuf` opens.
pub(crate) fn memory() -> u32 {
    let memfd = manager::Memory::Memfd as u32;

    if crate::capture::ring::udmabuf_usable() {
        memfd | manager::Memory::Dmabuf as u32
    } else {
        memfd
    }
}

/// Portal-facing share state.
#[derive(Default)]
pub(crate) struct Share {
    pub(crate) binds: Vec<WmShareV1>,
    pub(crate) picker: picker::Pickers,
    /// Scope requests of start commands spawned before the portal sent `ready`.
    pending_scopes: Vec<(u32, String)>,
    /// Output refresh in mHz, for picker output events.
    pub(crate) refresh_mhz: u32,
    /// `screenshare` stream settings; sent to the portal at bind and on change.
    pub(crate) settings: wm_core::config::ShareSettings,
    /// GlobalShortcuts triggers of the portal (`shortcuts.rs`).
    pub(crate) shortcuts: shortcuts::Shortcuts,
}

/// Per-bind state: whether the portal owns its D-Bus name.
#[derive(Default)]
pub(crate) struct Bind {
    pub(crate) ready: AtomicBool,
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, WmShareV1, _>(6, ());
}

impl GlobalDispatch<WmShareV1, ()> for State {
    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WmShareV1>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        let bind = init.init(new, Bind::default());
        bind.capabilities(CURSOR_MODES, memory());
        send_config(&bind, &state.consent.share.settings);
        bind.private(state.capture.private.into());
        state.consent.share.binds.push(bind);
    }

    fn can_view(client: Client, _: &()) -> bool {
        client.get_data::<crate::spawn::PortalPeer>().is_some()
    }
}

/// The screenshare settings the portal needs.
fn send_config(bind: &WmShareV1, settings: &ShareSettings) {
    bind.config(
        settings.max_fps,
        match settings.stream_size {
            StreamSize::Auto => manager::StreamSize::Auto,
            StreamSize::Native => manager::StreamSize::Native,
            StreamSize::Half => manager::StreamSize::Half,
            StreamSize::Fhd => manager::StreamSize::Fhd,
        },
        match settings.resize {
            ResizeMode::Fit => manager::SizeMode::Fit,
            ResizeMode::Resize => manager::SizeMode::Resize,
        },
        match settings.remember {
            Remember::Ask => manager::Remember::Ask,
            Remember::Never => manager::Remember::Never,
        },
        settings.keepalive_ms,
        settings.hide_notifications.into(),
        settings.border.into(),
    );
}

impl State {
    /// Applies the config's stream settings; a change reaches every bound portal.
    pub(crate) fn configure_share(&mut self, settings: ShareSettings) {
        if settings == self.consent.share.settings {
            return;
        }

        let held = self.notification_hold();
        self.consent.share.settings = settings;

        if held != self.notification_hold() {
            self.panel_capture_changed();
        }

        for bind in &self.consent.share.binds {
            send_config(bind, &settings);
        }
    }
}

impl Dispatch<WmShareV1, Bind> for State {
    fn request(
        state: &mut Self,
        client: &Client,
        bind: &WmShareV1,
        request: manager::Request,
        data: &Bind,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let Some(request) = state.create_source(bind, request, init) else {
            return;
        };

        match request {
            manager::Request::CreateSession {
                id,
                source,
                cursor_mode,
                size_mode,
                stream_width,
                stream_height,
                app_id,
                label,
            } => {
                let request = session::Create {
                    app: if label.is_empty() { &app_id } else { &label },
                    source: &source,
                    cursor_mode,
                    size_mode,
                    requested: (stream_width, stream_height),
                    app_id: &app_id,
                };

                state.create_stream(client, bind, id, &request, init);
            }
            manager::Request::GetPicker { id } => {
                let picker = init.init(id, ());
                state.open_picker(picker);
            }
            manager::Request::SetPrivate { on } => state.set_private(on != 0),
            manager::Request::Ready => {
                data.ready.store(true, Ordering::Relaxed);
                state.session.programs.portal_ready();
                state.flush_scope_requests();
            }
            manager::Request::Grant {
                id,
                app_key,
                source_label,
                persist_mode,
            } => state.panel_grant(id, app_key, source_label, persist_mode),
            manager::Request::GrantRemoved { id } => state.panel_grant_removed(&id),
            manager::Request::BindShortcut {
                session,
                id,
                trigger,
            } => state.bind_shortcut(bind, session, id, &trigger, shortcuts::Scope::Global),
            manager::Request::CheckShortcut {
                session,
                id,
                trigger,
            } => state.bind_shortcut(bind, session, id, &trigger, shortcuts::Scope::Check),
            manager::Request::BindFocusedShortcut {
                session,
                id,
                trigger,
            } => state.bind_shortcut(bind, session, id, &trigger, shortcuts::Scope::Focused),
            manager::Request::IdentifyShortcutOwner { session, process } => {
                state.identify_shortcut_owner(bind, session, process)
            }
            manager::Request::UnbindShortcuts { session } => state.unbind_shortcuts(bind, &session),
            manager::Request::SetIdleInhibit { handle, enabled } => {
                set_portal_inhibit(
                    &mut state.session.idle.portal_inhibits,
                    (bind.id(), handle),
                    enabled != 0,
                );
            }
            _ => {}
        }
    }

    fn destroyed(
        state: &mut Self,
        client: wayland_server::backend::ClientId,
        bind: &WmShareV1,
        _: &Bind,
    ) {
        state.consent.share.binds.retain(|held| held != bind);
        state.consent.share.shortcuts.drop_bind(bind);
        state
            .session
            .idle
            .portal_inhibits
            .retain(|(owner, _)| *owner != bind.id());

        if state.consent.share.binds.is_empty() {
            state.panel_grants_clear();
        }

        state.consent.share.pending_scopes.clear();
        state.stop_client_streams(&client, |_| true);
    }
}

impl Dispatch<WmShareSourceV1, ShareSource> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WmShareSourceV1,
        _: protocol::wm_share_source_v1::Request,
        _: &ShareSource,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl State {
    /// The bind of a portal that sent `ready`, if any.
    pub(crate) fn ready_bind(&self) -> Option<&WmShareV1> {
        self.consent.share.binds.iter().find(|bind| {
            bind.data::<Bind>()
                .is_some_and(|data| data.ready.load(Ordering::Relaxed))
        })
    }
}

const MAX_PORTAL_INHIBITS: usize = 128;

fn set_portal_inhibit<K: Eq + std::hash::Hash>(
    inhibits: &mut std::collections::HashSet<K>,
    key: K,
    enabled: bool,
) -> bool {
    if enabled {
        inhibits.len() < MAX_PORTAL_INHIBITS && inhibits.insert(key)
    } else {
        inhibits.remove(&key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_portal_inhibits_enforces_cap_and_allows_release() {
        let mut inhibits = std::collections::HashSet::new();
        for i in 0..MAX_PORTAL_INHIBITS {
            assert!(set_portal_inhibit(
                &mut inhibits,
                (1u32, format!("h{i}")),
                true
            ));
        }
        assert_eq!(inhibits.len(), MAX_PORTAL_INHIBITS);
        // Cap + 1 is rejected; table size stays bounded.
        assert!(!set_portal_inhibit(
            &mut inhibits,
            (1u32, "overflow".into()),
            true
        ));
        assert_eq!(inhibits.len(), MAX_PORTAL_INHIBITS);

        // Removing an entry frees a slot for a new inhibit.
        assert!(set_portal_inhibit(
            &mut inhibits,
            (1u32, "h0".into()),
            false
        ));
        assert!(set_portal_inhibit(
            &mut inhibits,
            (1u32, "overflow".into()),
            true
        ));
        assert_eq!(inhibits.len(), MAX_PORTAL_INHIBITS);
    }
}
