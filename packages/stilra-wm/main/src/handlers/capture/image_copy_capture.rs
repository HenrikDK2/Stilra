//! `ext_image_copy_capture_manager_v1`: sessions and frames over `capture/`.
//!
//! Behavior: `docs/usage/capture.md` `# Screen sharing`. Cursor sessions report the
//! pointer position; their capture sessions deliver the cursor sprite.

use crate::capture::CaptureLifecycle as _;
use crate::capture::Content;
use crate::capture::CursorSession;
use crate::capture::CursorSessions as _;
use crate::capture::DirectWindowCapture as _;
use crate::capture::Frame;
use crate::capture::FrameData;
use crate::capture::FrameObject;
use crate::capture::MAX_SESSIONS;
use crate::capture::OUTPUT_NAME;
use crate::capture::Source;
use crate::capture::StopReason;
use crate::capture::consent::ConsentRequests as _;
use crate::capture::consent::Held;
use crate::capture::consent::Permission;
use crate::capture::consent::Subject;
use crate::capture::fail_frame;
use crate::capture::policy::CapturePolicy as _;
use crate::capture::policy::Verdict;
use crate::state::access::AccessState as _;
use crate::user_data::Data;

use crate::handlers::*;

use super::share::protocol::wm_share_v1::SourceKind;

use std::sync::atomic::AtomicBool;
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_frame_v1 as frame;
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1;
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_manager_v1::{
    self as manager,
};
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1;
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_session_v1::{
    self as session,
};

mod cursor;
mod frame_dispatch;

/// What an `ext_image_copy_capture_session_v1` captures.
pub(crate) enum SessionData {
    /// Live session (output, toplevel or cursor sprite) with its capture id.
    Capture(u32),
    /// Stopped at creation: sessions beyond the session limit.
    Stopped,
}

/// User data of an `ext_image_copy_capture_cursor_session_v1`.
#[derive(Default)]
pub(crate) struct CursorData {
    /// Id in `Capture.cursors`; `None` beyond the session limit, which gets no events.
    id: Option<u32>,
    /// `get_capture_session` was already sent.
    created: AtomicBool,
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, ExtImageCopyCaptureManagerV1, _>(1, Data(()));
}

restricted!(ExtImageCopyCaptureManagerV1);

impl Dispatch<ExtImageCopyCaptureManagerV1, Data<()>> for State {
    fn request(
        state: &mut Self,
        client: &Client,
        manager: &ExtImageCopyCaptureManagerV1,
        request: manager::Request,
        _: &Data<()>,
        handle: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match request {
            manager::Request::CreateSession {
                session,
                source,
                options,
            } => {
                if !matches!(options, WEnum::Value(_)) {
                    manager.post_error(manager::Error::InvalidOption, "unknown capture option");
                    return;
                }

                if state.capture.live() >= MAX_SESSIONS {
                    init.init(session, SessionData::Stopped).stopped();
                    return;
                }

                let verdict = state.admit(client);

                if verdict == Verdict::Deny {
                    state.refuse_direct();
                    init.init(session, SessionData::Stopped).stopped();
                    return;
                }

                let cursor = options
                    .into_result()
                    .is_ok_and(|options| options.contains(manager::Options::PaintCursors));
                let id = state.capture.allocate_id();
                let object = init.init(session, SessionData::Capture(id));
                let content = Content::Output { cursor };

                match source.data::<Data<Source>>() {
                    Some(Data(Source::Toplevel {
                        surface,
                        generation,
                    })) => state.start_window_capture(id, object, (*surface, *generation), content),
                    Some(Data(Source::Output(output_id))) => {
                        if let Some(output) =
                            state.outputs.iter().find(|output| output.id == *output_id)
                        {
                            let selected = Some((output.id, output.canvas));
                            state.start_capture(id, Some(object), content, selected);
                        } else {
                            object.stopped();
                        }
                    }
                    None => object.stopped(),
                }

                // A toplevel gone already stopped the session: nothing to ask about.
                if verdict == Verdict::Ask
                    && state.capture.session_mut(id).is_some()
                    && let Some(source) = source.data::<Data<Source>>().map(|d| d.0)
                {
                    let title = state.source_title(Some(&source));

                    let output_name =
                        super::image_capture_source::output_name(state, Some(&source));

                    let subject = match &title {
                        Some(title) => Subject {
                            permission: Permission::Source(source),
                            kind: SourceKind::Toplevel,
                            label: title,
                        },
                        None => Subject {
                            permission: Permission::Source(source),
                            kind: SourceKind::Output,
                            label: output_name.as_deref().unwrap_or(OUTPUT_NAME),
                        },
                    };

                    state.hold(client, handle, Held::Session(id), &subject);
                }
            }
            manager::Request::CreatePointerCursorSession {
                session, source, ..
            } => {
                let source = source.data::<Data<Source>>().map(|d| d.0);
                let admitted = admit_cursor_session(state, client, source);
                let id = admitted.then(|| state.capture.allocate_id());

                let data = CursorData {
                    id,
                    created: AtomicBool::new(false),
                };

                let object = init.init(session, data);

                if let (Some(id), Some(source)) = (id, source) {
                    let cursor = CursorSession::new(id, object, source);
                    state.capture.cursors.push(cursor);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, SessionData> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &ExtImageCopyCaptureSessionV1,
        request: session::Request,
        data: &SessionData,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let session::Request::CreateFrame { frame } = request else {
            return;
        };

        state.refresh_cursor_sprite();
        let sprite = state.capture.sprite_size;

        let bounds = state.bounds();

        let session = match data {
            SessionData::Capture(id) => state.capture.session_mut(*id),
            SessionData::Stopped => None,
        };

        let Some(session) = session else {
            let object = init.init(frame, FrameData::new(0));
            fail_frame(&object, frame::FailureReason::Stopped);
            return;
        };

        if session.frame.as_ref().is_some_and(|f| f.object.is_alive()) {
            object.post_error(session::Error::DuplicateFrame, "frame already exists");
            return;
        }

        // A window session shows its toplevel at the origin, not the output.
        let crop = session.window.as_deref().map_or(
            session
                .content
                .area(session.output.map_or(bounds, |(_, canvas)| canvas), sprite),
            |window| window.bounds(),
        );
        let object = init.init(frame, FrameData::new(session.id));
        session.frame = Some(Frame::new(FrameObject::Ext(object), crop));
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        _: &ExtImageCopyCaptureSessionV1,
        data: &SessionData,
    ) {
        if let SessionData::Capture(id) = data {
            state.end_capture(*id, StopReason::Client);
        }
    }
}

/// Most pointer cursor sessions one client may hold at once.
const MAX_CURSORS_PER_CLIENT: usize = 4;

/// Allow `ask` clients (default config) to create cursor sessions while bounding
/// per-client count so unapproved clients cannot exhaust `MAX_SESSIONS`;
/// `report_cursors` and `GetCaptureSession` still enforce consent.
fn admit_cursor_session(state: &State, client: &Client, source: Option<Source>) -> bool {
    let verdict = state.admit_for(client, crate::capture::policy::Grant::Cursor);
    let client_cursors = state
        .capture
        .cursors
        .iter()
        .filter(|c| {
            c.object.is_alive() && c.object.client().is_some_and(|cl| cl.id() == client.id())
        })
        .count();
    source.is_some()
        && state.capture.live() < MAX_SESSIONS
        && client_cursors < MAX_CURSORS_PER_CLIENT
        && verdict != Verdict::Deny
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::capture::share::Bind;
    use std::{
        os::unix::net::UnixStream,
        sync::{Arc, atomic::Ordering},
    };
    use stilra_protocols::server::share::wm_share_v1::WmShareV1;
    use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_cursor_session_v1::ExtImageCopyCaptureCursorSessionV1;

    #[stilra_unit::test]
    fn cursor_session_admits_ask_up_to_cap_and_rejects_overflow_or_deny() {
        let (harness, _peer) = crate::testing::PassHarness::new(false);
        let (display, mut state) = harness.into_parts();
        state.consent.policy.default = wm_core::config::Direct::Ask;
        let mut handle = display.handle();

        let (server, _client_peer) = UnixStream::pair().unwrap();
        let origin = crate::capture::policy::Origin::new(&server, &state.consent.policy);
        let client = handle.insert_client(server, Arc::new(origin)).unwrap();

        let (p_server, _portal_peer) = UnixStream::pair().unwrap();
        let portal = handle
            .insert_client(p_server, Arc::new(crate::spawn::PortalPeer))
            .unwrap();
        let bind_data = Bind::default();
        bind_data.ready.store(true, Ordering::Relaxed);
        let bind = portal
            .create_resource::<WmShareV1, _, State>(&handle, 5, Data(bind_data))
            .unwrap();
        state.consent.share.binds.push(bind);

        let src = Some(Source::Output(1));
        for _ in 0..MAX_CURSORS_PER_CLIENT {
            assert!(admit_cursor_session(&state, &client, src));
            let id = state.capture.allocate_id();
            let obj = client
                .create_resource::<ExtImageCopyCaptureCursorSessionV1, _, State>(
                    &handle,
                    1,
                    CursorData::default(),
                )
                .unwrap();
            state
                .capture
                .cursors
                .push(CursorSession::new(id, obj, Source::Output(1)));
        }
        assert!(
            !admit_cursor_session(&state, &client, src),
            "cap + 1 must be refused"
        );

        state.capture.cursors.clear();
        state.consent.policy.default = wm_core::config::Direct::Deny;
        assert!(
            !admit_cursor_session(&state, &client, src),
            "Verdict::Deny must be refused"
        );
    }
}
