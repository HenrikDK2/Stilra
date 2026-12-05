//! Minimal wm side of `wm_share_v1`: one global on a private connection,
//! records the portal's control requests and sends wm's control events.
use super::{
    flow::{Flow, WM_TOKEN},
    wm_capture::CaptureState,
    wm_requests::share_request,
    wm_shortcuts::{ShortcutState, shortcut_request},
};

use protocol::{
    wm_share_consent_v1::{self, WmShareConsentV1},
    wm_share_v1::{self, WmShareV1},
};

use std::{os::unix::net::UnixStream, sync::Arc};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
    backend::{ClientData, ClientId, DisconnectReason},
};

pub(super) use stilra_share_protocol::server as protocol;

/// One `grant` request from the portal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantRecord {
    pub id: String,
    pub app_key: String,
    pub label: String,
    pub persist_mode: u32,
}

/// What the portal told wm so far.
#[derive(Default)]
pub struct WmState {
    share: Option<WmShareV1>,
    pub shortcuts: ShortcutState,
    pub ready: bool,
    pub grants: Vec<GrantRecord>,
    pub removed: Vec<String>,
    /// Raw `wm_share_consent_v1.answer` values.
    pub answers: Vec<u32>,
    /// Sends config `remember = never` in answer to the bind.
    pub never_remember: bool,
    /// Picker, sources, sessions and pools of the stream producer.
    pub capture: CaptureState,
}

impl WmState {
    pub(super) fn share(&self) -> &WmShareV1 {
        self.share.as_ref().expect("portal bound wm_share_v1")
    }
}

pub struct FakeWm {
    display: Display<WmState>,
    pub state: WmState,
    /// Client end until it is handed to the portal.
    portal_end: Option<UnixStream>,
}

struct PortalClient;

impl ClientData for PortalClient {
    fn initialized(&self, _: ClientId) {}

    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

impl FakeWm {
    pub(super) fn take_portal_end(&mut self) -> Option<UnixStream> {
        self.portal_end.take()
    }

    pub(super) fn dispatch(&mut self) {
        self.display.dispatch_clients(&mut self.state).unwrap();
        self.display.flush_clients().unwrap();
    }

    pub(super) fn flush(&mut self) {
        self.display.flush_clients().unwrap();
    }

    fn share(&self) -> &WmShareV1 {
        self.state.share()
    }

    pub fn scope_request(&mut self, pid: u32, desktop_id: &str) {
        self.share().scope_request(pid, desktop_id.into());
        self.display.flush_clients().unwrap();
    }

    pub fn revoke_grant(&mut self, id: &str) {
        self.share().revoke_grant(id.into());
        self.display.flush_clients().unwrap();
    }

    /// The user pressed Print: wm asks the portal for the screenshot picker.
    pub fn screenshot_request(&mut self) {
        self.share()
            .picker_request(wm_share_v1::PickerKind::Screenshot, None);
        self.display.flush_clients().unwrap();
    }

    /// Asks the portal for consent to share a window with an untrusted exe.
    pub fn consent_request(&mut self, exe: &str, app_id: &str) {
        let handle = self.display.handle();
        let share = self.share().clone();
        let client = handle.get_client(share.id()).unwrap();
        let consent = client
            .create_resource::<WmShareConsentV1, (), WmState>(&handle, 1, ())
            .unwrap();

        share.consent_request(
            &consent,
            exe.into(),
            app_id.into(),
            wm_share_v1::SourceKind::Toplevel,
            "Firefox".into(),
        );
        self.display.flush_clients().unwrap();
    }
}

impl Flow {
    /// Creates the fake wm; the next spawned portal gets its client end.
    pub fn attach_wm(&mut self) {
        self.attach_wm_version(2);
    }

    /// Like [`Flow::attach_wm`] with an older `wm_share_v1` (1: no shortcuts).
    pub fn attach_wm_version(&mut self, version: u32) {
        let mut display = Display::<WmState>::new().unwrap();
        let (server_end, portal_end) = UnixStream::pair().unwrap();
        let handle = display.handle();

        handle.create_global::<WmState, WmShareV1, ()>(version, ());
        display
            .handle()
            .insert_client(server_end, Arc::new(PortalClient))
            .unwrap();
        self.poll
            .watch(display.backend().poll_fd(), WM_TOKEN)
            .unwrap();

        self.wm = Some(FakeWm {
            display,
            state: WmState::default(),
            portal_end: Some(portal_end),
        });
    }

    pub fn wm(&mut self) -> &mut FakeWm {
        self.wm.as_mut().expect("fake wm attached")
    }

    /// Drops the fake wm and its connection to the portal.
    pub fn detach_wm(&mut self) {
        self.wm = None;
    }
}

impl GlobalDispatch<WmShareV1, ()> for WmState {
    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        resource: New<WmShareV1>,
        _: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        let share = data_init.init(resource, ());

        if state.never_remember {
            let size = wm_share_v1::StreamSize::Native;
            let mode = wm_share_v1::SizeMode::Fit;

            share.config(0, size, mode, wm_share_v1::Remember::Never, 0, 0, 1);
        }

        state.share = Some(share);
    }
}

impl Dispatch<WmShareV1, ()> for WmState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &WmShareV1,
        request: wm_share_v1::Request,
        _: &(),
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            wm_share_v1::Request::Ready => state.ready = true,
            wm_share_v1::Request::Grant {
                id,
                app_key,
                source_label,
                persist_mode,
            } => state.grants.push(GrantRecord {
                id,
                app_key,
                label: source_label,
                persist_mode,
            }),
            wm_share_v1::Request::GrantRemoved { id } => state.removed.push(id),
            request @ (wm_share_v1::Request::BindShortcut { .. }
            | wm_share_v1::Request::UnbindShortcuts { .. }) => shortcut_request(state, request),
            other => share_request(state, other, data_init),
        }
    }
}

impl Dispatch<WmShareConsentV1, ()> for WmState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &WmShareConsentV1,
        request: wm_share_consent_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let wm_share_consent_v1::Request::Answer { answer } = request else {
            return;
        };

        let raw = match answer {
            WEnum::Value(answer) => answer as u32,
            WEnum::Unknown(raw) => raw,
        };

        state.answers.push(raw);
    }
}
