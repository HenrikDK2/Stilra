//! `wm_share_v1`: the private screen sharing protocol of the wm-spawned portal.
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`. Only the portal's private
//! connection sees the global. Sources and sessions map onto `capture/`
//! streams; `session.rs` and `pool.rs` own sessions and pools. What wm remembers about
//! the portal is `capture/share.rs`.

use crate::capture::ShareStreams as _;
use crate::capture::share::Bind;
use crate::capture::share::ShareActions as _;
use crate::capture::share::picker::PickerFeed as _;
use crate::capture::share::send_config;
use crate::capture::share::shortcuts;
use crate::capture::share::shortcuts::PortalShortcuts as _;
use crate::capture::share::shortcuts::ShortcutOwners as _;
use crate::capture::source::ShareSource;
use crate::handlers::capture::share::sources::ShareSources as _;
use crate::handlers::desktop::panel::capture::PanelCaptureState as _;
use crate::handlers::*;
use crate::user_data::Data;
use std::sync::atomic::Ordering;

mod consent;
mod pool;
pub(crate) mod preview;
mod session;
pub(crate) use pool::SharePools;
pub(crate) use preview::SharePreviews;
pub(crate) use session::ShareSessionEnds;
pub(crate) use session::ShareSessions;

mod sources;

/// `wm_share_v1` server bindings (generated in `stilra-protocols`).
pub(crate) use stilra_protocols::server::share as protocol;
#[cfg(feature = "unit-tests")]
use wm_capture_model::share::MAX_PORTAL_INHIBITS;
use wm_capture_model::share::set_portal_inhibit;

use protocol::wm_share_picker_v1::WmSharePickerV1;
use protocol::wm_share_picker_v1::{self as picker};
use protocol::wm_share_source_v1::WmShareSourceV1;
use protocol::wm_share_v1::WmShareV1;
use protocol::wm_share_v1::{self as manager};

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

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, WmShareV1, _>(6, Data(()));
}

impl GlobalDispatch<WmShareV1, Data<()>> for State {
    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WmShareV1>,
        _: &Data<()>,
        init: &mut DataInit<'_, Self>,
    ) {
        let bind = init.init(new, Data(Bind::default()));
        bind.capabilities(CURSOR_MODES, memory());
        send_config(&bind, &state.consent.share.settings);
        bind.private(state.capture.private.into());
        state.consent.share.binds.push(bind);
    }

    fn can_view(client: Client, _: &Data<()>) -> bool {
        client.get_data::<crate::spawn::PortalPeer>().is_some()
    }
}

impl Dispatch<WmShareV1, Data<Bind>> for State {
    fn request(
        state: &mut Self,
        client: &Client,
        bind: &WmShareV1,
        request: manager::Request,
        data: &Data<Bind>,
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
                let picker = init.init(id, Data(()));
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
        _: &Data<Bind>,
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

impl Dispatch<WmShareSourceV1, Data<ShareSource>> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WmShareSourceV1,
        _: protocol::wm_share_source_v1::Request,
        _: &Data<ShareSource>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<WmSharePickerV1, Data<()>> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WmSharePickerV1,
        _: picker::Request,
        _: &Data<()>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(
        state: &mut Self,
        client: wayland_server::backend::ClientId,
        object: &WmSharePickerV1,
        _: &Data<()>,
    ) {
        state.close_picker(&client, object);
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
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
